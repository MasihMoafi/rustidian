#!/usr/bin/env python3
"""Measure Rustidian link-open latency from `open <scheme>://...` to the target
note's tab visible in the UI probe.

Conditions: warm (app already running with the vault loaded) and cold (app not
running; fresh isolated profile per run). First run per condition is discarded
as a warm-up. Each run alternates between the target notes and between the
`rustidian://` and `obsidian://` schemes.

The probe endpoint is the `RUSTIDIAN_UI_PROBE` JSON file written by
`src/ui_probe.rs`; an open note appears under the key `tab:<relative path>`.
"""

import argparse
import json
import os
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path
from urllib.parse import quote

APP_DEFAULT = "/Applications/Rustidian.app"
POLL_S = 0.002
COLD_TIMEOUT_S = 30.0
WARM_TIMEOUT_S = 15.0
SCHEMES = ["rustidian", "obsidian"]


def app_pids(app):
    binary = str(Path(app) / "Contents/MacOS/rustidian")
    result = subprocess.run(["pgrep", "-f", binary], capture_output=True, text=True)
    return [int(pid) for pid in result.stdout.split()]


def kill_app(app):
    binary = str(Path(app) / "Contents/MacOS/rustidian")
    for pid in app_pids(app):
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    deadline = time.monotonic() + 5.0
    while time.monotonic() < deadline:
        if not app_pids(app):
            return
        time.sleep(0.02)
    for pid in app_pids(app):
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    deadline = time.monotonic() + 2.0
    while app_pids(app) and time.monotonic() < deadline:
        time.sleep(0.02)


def read_probe(path):
    try:
        with open(path, "rb") as handle:
            return json.load(handle)
    except (OSError, ValueError):
        return None


def wait_for_tab(probe_path, target, timeout):
    key = f"tab:{target}"
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        data = read_probe(probe_path)
        if data is not None and key in data:
            return True
        time.sleep(POLL_S)
    return False


def wait_any_tab(probe_path, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        data = read_probe(probe_path)
        if data is not None and any(k.startswith("tab:") for k in data):
            return data
        time.sleep(POLL_S)
    return None


def profile_env(root, probe, phase_log):
    home = root / "home"
    data = home / ".local" / "share"
    state = home / ".local" / "state"
    (data / "rustidian").mkdir(parents=True, exist_ok=True)
    state.mkdir(parents=True, exist_ok=True)
    return {
        "HOME": str(home),
        "XDG_DATA_HOME": str(data),
        "XDG_STATE_HOME": str(state),
        "RUSTIDIAN_UI_PROBE": str(probe),
        "RUSTIDIAN_PHASE_LOG": str(phase_log),
        "RUSTIDIAN_ELSEWHERE_ROOT": str(home),
    }


def write_vaults(root, vault_root):
    path = root / "home" / ".local" / "share" / "rustidian" / "vaults.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"roots": [str(vault_root)]}) + "\n")


def open_url(app, url, env=None):
    command = ["open", "-a", app]
    if env:
        for key, value in env.items():
            command += ["--env", f"{key}={value}"]
    command.append(url)
    subprocess.run(command, check=True, capture_output=True)


def url_for(scheme, vault_name, note):
    return (
        f"{scheme}://open?vault={quote(vault_name, safe='')}"
        f"&file={quote(note, safe='')}"
    )


def p95(values):
    ordered = sorted(values)
    index = max(0, min(len(ordered) - 1, int(-(-0.95 * len(ordered) // 1)) - 1))
    return ordered[index]


def stats(runs):
    values = [run["ms"] for run in runs]
    ordered = sorted(values)
    median = ordered[len(ordered) // 2] if len(ordered) % 2 else (
        ordered[len(ordered) // 2 - 1] + ordered[len(ordered) // 2]
    ) / 2
    return {
        "n": len(values),
        "median_ms": round(median, 1),
        "p95_ms": round(p95(values), 1),
        "min_ms": round(ordered[0], 1),
        "max_ms": round(ordered[-1], 1),
    }


def pick_target(probe_path, candidates):
    data = read_probe(probe_path) or {}
    for candidate in candidates:
        if f"tab:{candidate}" not in data:
            return candidate
    return None


def measure_warm(app, root, vault_name, candidates, runs, phase_log):
    kill_app(app)
    probe = root / "probe.json"
    phase_log.write_text("")
    env = profile_env(root, probe, phase_log)
    write_vaults(root, root / "vault")
    prime = candidates[0]
    open_url(app, url_for("rustidian", vault_name, prime), env)
    if not wait_for_tab(probe, prime, COLD_TIMEOUT_S):
        raise RuntimeError("warm-up launch did not show the target note")
    measured = []
    for index in range(runs + 1):
        target = pick_target(probe, candidates)
        if target is None:
            raise RuntimeError("every candidate note already has a visible tab")
        scheme = SCHEMES[index % len(SCHEMES)]
        url = url_for(scheme, vault_name, target)
        started = time.perf_counter_ns()
        open_url(app, url)
        visible = wait_for_tab(probe, target, WARM_TIMEOUT_S)
        elapsed_ms = (time.perf_counter_ns() - started) / 1_000_000
        if not visible:
            raise RuntimeError(f"warm open did not show {target} within {WARM_TIMEOUT_S}s")
        if index > 0:
            measured.append(
                {"ms": elapsed_ms, "scheme": scheme, "note": target}
            )
    kill_app(app)
    return measured


def measure_cold(app, root, vault_name, candidates, runs, phase_dir):
    measured = []
    phase_logs = []
    for index in range(runs + 1):
        kill_app(app)
        shutil.rmtree(root / "home", ignore_errors=True)
        probe = root / "probe.json"
        probe.unlink(missing_ok=True)
        phase_log = phase_dir / f"cold-{vault_name}-{index}.log"
        phase_log.write_text("")
        env = profile_env(root, probe, phase_log)
        write_vaults(root, root / "vault")
        target = candidates[index % len(candidates)]
        scheme = SCHEMES[index % len(SCHEMES)]
        url = url_for(scheme, vault_name, target)
        started = time.perf_counter_ns()
        open_url(app, url, env)
        visible = wait_for_tab(probe, target, COLD_TIMEOUT_S)
        elapsed_ms = (time.perf_counter_ns() - started) / 1_000_000
        if not visible:
            raise RuntimeError(f"cold open did not show {target} within {COLD_TIMEOUT_S}s")
        if index > 0:
            phase_logs.append(phase_log)
            measured.append(
                {"ms": elapsed_ms, "scheme": scheme, "note": target}
            )
    kill_app(app)
    return measured, phase_logs


def parse_phase_logs(paths, runs):
    buckets = {}
    for path, run in zip(paths, runs):
        events = []
        for line in path.read_text().splitlines():
            parts = line.split(" ", 1)
            if len(parts) == 2:
                try:
                    events.append((int(parts[0]), parts[1]))
                except ValueError:
                    pass
        if not events:
            continue

        def first(prefix):
            return next((t for t, rest in events if rest.split(" ", 1)[0] == prefix), None)

        t_proc = first("process_start")
        t_event = first("apple_event")
        loads = []
        pending_start = None
        for t, rest in events:
            name = rest.split(" ", 1)[0]
            if name == "vault_load_start":
                pending_start = (t, rest.split(" ", 1)[1] if " " in rest else "")
            elif name == "vault_ready" and pending_start is not None:
                loads.append((pending_start[0], t, pending_start[1]))
                pending_start = None
        opens = [t for t, rest in events if rest.split(" ", 1)[0] == "open_note"]
        restore = []
        restore_start = None
        for t, rest in events:
            name = rest.split(" ", 1)[0]
            if name == "session_restore_start":
                restore_start = t
            elif name == "session_restore_end" and restore_start is not None:
                restore.append(t - restore_start)
                restore_start = None
        target_key = f"tab:{run['note']}"
        t_visible = None
        for t, rest in events:
            if rest.startswith("probe_flush "):
                tabs = rest[len("probe_flush "):].split(",")
                if target_key in tabs:
                    t_visible = t
                    break
        if t_proc is None or t_visible is None:
            continue
        elapsed_ms = run["ms"]
        visible_ms = (t_visible - t_proc) / 1000.0
        row = {
            "launch_and_open_ms": elapsed_ms - visible_ms,
            "process_to_apple_event_ms": ((t_event - t_proc) / 1000.0) if t_event else None,
            "event_to_first_load_ms": ((loads[0][0] - t_event) / 1000.0) if t_event and loads else None,
            "first_load_ms": ((loads[0][1] - loads[0][0]) / 1000.0) if loads else None,
            "second_load_ms": ((loads[1][1] - loads[1][0]) / 1000.0) if len(loads) > 1 else 0.0,
            "vault_loads": len(loads),
            "session_restore_ms": sum(restore) / 1000.0,
            "ready_to_open_ms": ((opens[-1] - loads[-1][1]) / 1000.0) if loads and opens else None,
            "open_to_visible_ms": ((t_visible - opens[-1]) / 1000.0) if opens else None,
        }
        for key, value in row.items():
            if value is not None:
                buckets.setdefault(key, []).append(value)
    result = {}
    for key, values in buckets.items():
        ordered = sorted(values)
        result[key] = {
            "count": len(ordered),
            "median": round(ordered[len(ordered) // 2], 1)
            if len(ordered) % 2
            else round((ordered[len(ordered) // 2 - 1] + ordered[len(ordered) // 2]) / 2, 1),
        }
    return result


def make_disposable_vault(root):
    vault = root / "vault"
    vault.mkdir(parents=True, exist_ok=True)
    names = ["Alpha.md", "Beta.md", "Gamma.md"]
    for name in names:
        (vault / name).write_text(f"# {name[:-3]}\n\n## Heading\n\nBody.\n")
    return "vault", names


def private_personal_vault(root):
    vault = Path("/Users/bborbe/Documents/Obsidian/private-personal")
    if not vault.is_dir():
        raise RuntimeError(f"missing vault {vault}")
    if not (root / "vault").exists():
        (root / "vault").symlink_to(vault)
    return "private-personal", [
        "25 Tasks/Start Day - 2026-12-19.md",
        "25 Tasks/Build and Try Rustidian on macOS.md",
        "25 Tasks/Fork Rustidian and Open URL Scheme PR Upstream.md",
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", default=APP_DEFAULT)
    parser.add_argument("--runs", type=int, default=10)
    parser.add_argument("--vault", choices=["disposable", "private-personal", "both"],
                        default="both")
    parser.add_argument("--mode", choices=["warm", "cold", "both"], default="both")
    parser.add_argument("--workdir", default=None)
    parser.add_argument("--json-out", default=None)
    args = parser.parse_args()

    workdir = Path(args.workdir or f"/tmp/rustidian-latency-{os.getpid()}")
    workdir.mkdir(parents=True, exist_ok=True)
    phase_dir = workdir / "phase"
    phase_dir.mkdir(parents=True, exist_ok=True)
    vaults = ["disposable", "private-personal"] if args.vault == "both" else [args.vault]
    modes = ["warm", "cold"] if args.mode == "both" else [args.mode]

    results = {"app": args.app, "runs": args.runs, "conditions": {}}
    for vault_kind in vaults:
        root = workdir / vault_kind
        root.mkdir(parents=True, exist_ok=True)
        if vault_kind == "disposable":
            vault_name, candidates = make_disposable_vault(root)
        else:
            vault_name, candidates = private_personal_vault(root)
        for mode in modes:
            if mode == "warm":
                runs = measure_warm(args.app, root, vault_name, candidates,
                                    args.runs, phase_dir / f"warm-{vault_kind}.log")
                summary = stats(runs)
                results["conditions"][f"{vault_kind}-{mode}"] = {
                    "vault": vault_name, "mode": mode, "summary": summary,
                    "runs": runs,
                }
                print(f"{vault_kind} {mode}: {summary}")
            else:
                runs, logs = measure_cold(args.app, root, vault_name, candidates,
                                          args.runs, phase_dir)
                summary = stats(runs)
                results["conditions"][f"{vault_kind}-{mode}"] = {
                    "vault": vault_name, "mode": mode, "summary": summary,
                    "runs": runs, "phase_breakdown": parse_phase_logs(logs, runs),
                }
                print(f"{vault_kind} {mode}: {summary}")
                print(f"  phase: {results['conditions'][f'{vault_kind}-{mode}']['phase_breakdown']}")

    if args.json_out:
        Path(args.json_out).write_text(json.dumps(results, indent=2) + "\n")
    print(json.dumps(results, indent=2))
    kill_app(args.app)


if __name__ == "__main__":
    main()
