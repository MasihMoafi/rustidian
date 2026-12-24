"""Native Desktop-root and cancellable loading checks on private fixture files."""
import hashlib
import json
from pathlib import Path
import subprocess
import time
from types import SimpleNamespace


def prepare(base, environment, fixture):
    desktop = base / "home/Desktop"
    fixture.rename(desktop)
    environment["HOME"] = str(desktop.parent)
    environment["RUSTIDIAN_DEFAULT_VAULT"] = str(desktop)
    environment.pop("RUST_NOTES_DEFAULT_VAULT", None)
    catalog = base / "data/rustidian/vaults.json"
    catalog.parent.mkdir(parents=True, exist_ok=True)
    catalog.write_text(json.dumps({"roots": [str(desktop)]}) + "\n")
    for relative, text in {
        "p/Project native.md": "# Project native\n\n[[Home]]\nPROJECT_ORIGINAL\n",
        "o/Personal native.md": "# Personal native\n\nPERSONAL_ORIGINAL\n",
        "p/node_modules/Excluded sentinel dependencies.md": "excluded\n",
        "p/build/Excluded sentinel build.md": "excluded\n",
        "o/.hidden/Excluded sentinel hidden.md": "excluded\n",
    }.items():
        path = desktop / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
    outside = base / "Outside notes"
    outside.mkdir()
    (outside / "Excluded sentinel symlink.md").write_text("outside original\n")
    (desktop / "p/Linked outside").symlink_to(outside, target_is_directory=True)
    return desktop


def run(scope):
    h = SimpleNamespace(**scope)
    desktop = h.fixture
    catalog = h.base / "data/rustidian/vaults.json"
    probe = h.base / "ui-probe.json"
    snapshots = {path: path.read_bytes() for path in [desktop / "Home.md",
                 desktop / "p/Project native.md", desktop / "o/Personal native.md",
                 h.base / "Outside notes/Excluded sentinel symlink.md"]}
    evidence = []

    def controls():
        try:
            return json.loads(probe.read_text())
        except (FileNotFoundError, json.JSONDecodeError):
            return {}

    def metric(name):
        value = controls().get(name)
        return value[0] if value is not None else None

    def wait(predicate, message, timeout=8):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            assert h.current_app().poll() is None, "The private native app exited"
            if predicate():
                return
            time.sleep(.01)
        raise AssertionError(message)

    def roots():
        return json.loads(catalog.read_text())["roots"]

    def manager():
        h.click_control("vault-profile")
        h.control_bounds("vault-manager")

    def unchanged():
        for path, original in snapshots.items():
            assert path.read_bytes() == original, f"Vault navigation changed {path.name}"

    def workers():
        tasks = Path(f"/proc/{h.current_app().pid}/task")
        found = []
        for task in tasks.iterdir():
            try:
                if (task / "comm").read_text().strip() == "rustidian-index":
                    found.append(int(task.name))
            except FileNotFoundError:
                pass
        return found

    def watches():
        # The vault's native watches; replacing or re-registering them changes this set.
        found = set()
        for info in Path(f"/proc/{h.current_app().pid}/fdinfo").iterdir():
            try:
                found |= {(info.name, *line.split()[1:3]) for line in info.read_text().splitlines()
                          if line.startswith("inotify wd:")}
            except FileNotFoundError:
                pass
        return found

    def raw_click(name):
        bounds = controls().get(name)
        assert bounds is not None, f"Missing real control: {name}"
        left, top, right, bottom = bounds
        h.xdo("mousemove", "--sync", str(round((left + right) / 2)),
              str(round((top + bottom) / 2)), "click", "1")

    def close_chooser(*, busy):
        # The worker can signal before the spinner row appears or disappears.
        # The centered dialog moves with that row. Aim at the settled header.
        previous = None
        frames = []

        def settled():
            nonlocal previous
            frame = probe.stat().st_mtime_ns
            visible = controls()
            bounds = visible.get("vault-manager-close")
            loading = "vault-loading-spinner" in visible
            if not bounds or loading != busy:
                previous = None
                return False
            if previous and frame == previous[0]:
                return False
            frames.append(bounds)
            stable = previous is not None and previous[1] == bounds
            previous = frame, bounds
            return stable

        wait(settled, "The chooser close button did not settle")
        evidence.append({"state": "chooser-close", "busy": busy, "bounds": frames})
        print("Chooser close target", busy, frames, flush=True)
        raw_click("vault-manager-close")

    def folder_picker():
        found = subprocess.run(["xdotool", "search", "--onlyvisible", "--name",
                                "^Open folder as vault$"], env=h.environment,
                               capture_output=True, text=True, timeout=3)
        return found.stdout.splitlines()[-1] if found.returncode == 0 else None

    def fill_folder_field(path):
        manager()
        h.click_control("vault-open")
        # Open deliberately starts the native picker. Cancel that real picker to
        # exercise the manual Folder field, then let the parent page settle.
        wait(folder_picker, "Open a folder did not show its real native picker")
        h.xdo("windowfocus", "--sync", folder_picker())
        h.key("Escape")
        wait(lambda: folder_picker() is None, "Cancelling the native picker did not close it")
        wait(lambda: "vault-loading-spinner" not in controls(),
             "The chooser stayed disabled after cancelling the native picker")
        h.xdo("windowfocus", "--sync", h.current_window())
        h.pause()
        h.click_control("vault-folder")
        h.key("ctrl+a")
        h.paste_text(str(path))
        h.pause()

    def rows_now():
        return [name for name in controls() if name.startswith("vault-recent:")]

    wait(lambda: metric("vault-indexing") == 0, "Desktop initial indexing did not finish")
    h.title_contains("Desktop")
    assert roots() == [str(desktop)], roots()
    for name in ("Project native", "Personal native"):
        h.open_note(name)
        h.title_contains("Desktop")
    h.key("ctrl+o")
    h.type_text("Excluded sentinel")
    assert not [name for name in controls() if name.startswith("quick-open:")], controls()
    h.key("Escape")
    unchanged()
    h.results.append("The isolated Desktop default listed only Desktop, opened p/o notes under that root and excluded dependency/build/hidden/symlink notes from Quick open without changing originals")

    for dark in (True, False):
        h.set_theme(dark)
        h.xdo("windowsize", h.current_window(), "900", "640")
        h.pause()
        manager()
        visible = controls()
        rows = [name for name in visible if name.startswith("vault-recent:")]
        assert rows == [f"vault-recent:{desktop}"], rows
        for name in ("vault-manager", "vault-manager-close", *rows):
            left, top, right, bottom = visible[name]
            assert 0 <= left < right <= 900 and 0 <= top < bottom <= 640, (name, visible[name])
        card = visible["vault-actions-card"]
        clip = visible["vault-actions-clip"]
        assert (clip[0] <= card[0] < card[2] <= clip[2]
                and clip[1] <= card[1] < card[3] <= clip[3]), (card, clip)
        assert metric("vault-body-overflow") <= 1, "A sole-Desktop chooser should fit without scrolling"
        row = visible[rows[0]]
        assert 22 <= row[3] - row[1] <= 58, ("Vault rows must retain compact readable spacing", row)
        h.capture("native-desktop-vault-" + ("dark" if dark else "light") + ".png", (900, 640))
        h.click_control("vault-manager-close")
    h.results.append("The sole Desktop chooser row and Close control stayed within a real900×640 window in both themes; exact screenshots retained for visual review")

    h.restart_desktop([desktop / "p/Project native.md"])
    h.title_contains("Project native")
    h.title_contains("Desktop")
    assert roots() == [str(desktop)], roots()
    h.restart_desktop([])
    h.title_contains("Desktop")
    wait(lambda: metric("vault-indexing") == 0, "Default Desktop restart did not finish")
    h.open_note("Home")
    unchanged()
    h.results.append("Actual restarts with a nested file and with no arguments retained Desktop as the only registered/default vault and preserved all original note bytes")

    personal = desktop / "o/Personal native.md"
    original = snapshots[personal]
    external = original.replace(b"PERSONAL_ORIGINAL", b"PERSONAL_EXTERNAL")
    assert external != original and len(external) == len(original)
    h.open_note("Personal native")
    h.command("Source editing")
    h.click_control("editor")

    def editor_bytes():
        # Copy from the already focused editor; reopening the file would hide a
        # missed watcher event by reading its new contents directly from disk.
        h.key("ctrl+a")
        h.key("ctrl+c")
        return subprocess.check_output(["xclip", "-selection", "clipboard", "-out",
                                        "-target", "UTF8_STRING"], env=h.environment,
                                       timeout=3)

    assert editor_bytes() == original, "The Source editor must show the original Personal note"
    wait(lambda: metric("vault-indexing") == 0, "Personal note opening did not settle")
    refresh_watches = watches()
    assert refresh_watches, "The active vault must be watched before external edits"
    try:
        personal.write_bytes(external)
        wait(lambda: editor_bytes() == external,
             "The already-open Source editor did not refresh a same-size external write")
        wait(lambda: metric("vault-indexing") == 0, "External text refresh did not finish")
        assert watches() == refresh_watches, "An ordinary external text refresh re-registered the vault's watches"
        evidence.append({"state": "external-text-refreshed", "watches": len(watches()),
                         "editor_sha256": hashlib.sha256(external).hexdigest()})
    finally:
        personal.write_bytes(original)
    wait(lambda: editor_bytes() == original,
         "The already-open Source editor did not refresh the restored original bytes")
    wait(lambda: metric("vault-indexing") == 0, "Restoring the external text did not finish")
    assert watches() == refresh_watches, "Restoring ordinary text re-registered the vault's watches"
    evidence.append({"state": "external-text-restored", "watches": len(watches()),
                     "editor_sha256": hashlib.sha256(original).hexdigest()})
    unchanged()
    h.open_note("Home")
    h.results.append("Same-size external edits and restoration reached the already-open Source editor through the real watcher, retaining the exact native watches through both text refreshes")

    # Enough ordinary Markdown for a real busy frame; no runtime delay hook or
    # fake index result is injected, and the fixture stays below 4096 files/64MiB.
    slow = h.base / "Loading Desktop"
    payload = ("ordinary bounded fixture text\n" * 565)[:16384]
    for group in range(96):
        directory = slow / ("p" if group % 2 == 0 else "o") / f"Group{group:03d}"
        directory.mkdir(parents=True)
        for number in range(32):
            (directory / f"Note{number:02d}.md").write_text(payload)
    wait(lambda: metric("vault-indexing") == 0, "The active Desktop indexing did not settle")
    baseline_watches = watches()
    assert baseline_watches and not workers(), "The active Desktop must be watched with no indexing worker left"
    fill_folder_field(slow)
    h.key("ctrl+a")
    h.key("ctrl+c")
    entered = subprocess.check_output(["xclip", "-selection", "clipboard", "-out",
                                       "-target", "UTF8_STRING"], env=h.environment,
                                      text=True, timeout=3)
    assert entered == str(slow), ("The Folder field must contain the exact loading fixture", entered)
    h.pause()
    # Hold the path-only listing walk so the chooser stays busy until cancelled.
    gate_file = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".list")
    gate_file.touch()
    try:
        raw_click("vault-confirm")
        wait(lambda: metric("vault-loading") == 1 and workers(),
             "Opening a bounded real vault must expose its busy state and named indexing worker")
        busy_workers = set(workers())
        evidence.append({"state": "loading", "worker_tids": sorted(busy_workers),
                         "baseline_watches": len(baseline_watches),
                         "fixture_files": 3072, "fixture_bytes": 3072 * len(payload.encode()),
                         "loading": metric("vault-loading"), "indexing": metric("vault-indexing")})
        cancel_started = time.monotonic()
        close_chooser(busy=True)
        wait(lambda: "vault-manager" not in controls() and metric("vault-loading") == 0,
             "Closing the busy chooser did not cancel the pending vault switch")
        gate_file.unlink(missing_ok=True)
        wait(lambda: not workers() and watches() == baseline_watches,
             "Cancelled vault work left a worker or changed the current vault's watches")
    finally:
        gate_file.unlink(missing_ok=True)
    cancel_ms = (time.monotonic() - cancel_started) * 1000
    h.title_contains("Desktop")
    h.title_contains("Home")
    assert str(slow) not in roots(), "A cancelled vault was added to the recent list"
    h.open_note("Personal native")
    h.open_note("Home")
    unchanged()
    evidence.append({"state": "cancelled", "cancel_ms": cancel_ms, "worker_tids": workers(),
                     "loading": metric("vault-loading"), "indexing": metric("vault-indexing"),
                     "roots": roots(), "original_sha256": {path.name: hashlib.sha256(data).hexdigest()
                                                               for path, data in snapshots.items()}})
    h.results.append("The real chooser closed during named background indexing, cancelled its worker, retained the current Desktop/Home workspace and left every original note byte unchanged")

    def reopen_folder(path, title):
        fill_folder_field(path)
        raw_click("vault-confirm")
        h.title_contains(title)
        wait(lambda: metric("vault-indexing") == 0, f"{title} indexing did not finish")

    def hidden_rows():
        assert not rows_now(), controls()

    # Pinned entries can be removed from the list and stay removed until reopened explicitly.
    second = h.base / "home/Documents/Second vault"
    nested = second / "Sub/Nested note.md"
    nested.parent.mkdir(parents=True)
    (second / "Home.md").write_text("# Second vault\n\nSECOND_ORIGINAL\n")
    nested.write_text("# Nested note\n\nNESTED_ORIGINAL\n")
    (second / "Vault link.md").write_text(
        "# Vault link\n\n[second](rustidian://open?vault=Second%20vault)\n")
    default_file = h.base / "data/rustidian/default-vault"
    h.environment.pop("RUSTIDIAN_DEFAULT_VAULT", None)

    # Open the second vault explicitly, then save it as the default through Settings.
    reopen_folder(second, "Second vault")
    h.command("Open settings")
    h.click_control("settings-page:Files and links")
    h.click_control("settings-default-vault-current")
    assert default_file.read_text().strip() == str(second), default_file.read_text()
    h.click_control("settings-close")
    h.restart_desktop([])
    h.title_contains("Second vault")
    wait(lambda: metric("vault-indexing") == 0, "Second vault indexing did not finish")
    manager()
    visible = controls()
    rows = rows_now()
    assert rows == [f"vault-recent:{desktop}", f"vault-recent:{second}"], rows
    assert visible[rows[0]][1] < visible[rows[1]][1], (
        "Desktop must stay pinned above the distinct default vault", rows)
    evidence.append({"state": "pinned-order", "rows": rows,
                     "top": [visible[rows[0]][1], visible[rows[1]][1]]})
    h.click_control(f"vault-more:{desktop}")
    h.click_control(f"vault-forget:{desktop}")
    wait(lambda: f"vault-recent:{desktop}" not in controls(), "Removed Desktop row stayed in the chooser")
    saved = json.loads(catalog.read_text())
    assert str(desktop) not in saved["roots"], saved
    assert str(desktop) in saved["dismissed"], saved
    h.click_control(f"vault-more:{second}")
    h.click_control(f"vault-forget:{second}")
    wait(lambda: not rows_now(), "Removed pinned rows stayed in the chooser")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [], saved
    assert saved["dismissed"] == [str(desktop), str(second)], saved
    evidence.append({"state": "pins-removed", "roots": saved["roots"],
                     "dismissed": saved["dismissed"]})
    h.click_control("vault-manager-close")
    h.restart_desktop([])
    h.title_contains("Second vault")
    wait(lambda: metric("vault-indexing") == 0, "Dismissed default restart did not finish")
    manager()
    hidden_rows()
    h.click_control("vault-manager-close")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [] and saved["dismissed"] == [str(desktop), str(second)], saved
    evidence.append({"state": "dismissed-default-restart", "rows": [], "roots": saved["roots"],
                     "dismissed": saved["dismissed"]})
    h.command("Open settings")
    h.click_control("settings-page:Files and links")
    h.click_control("settings-default-vault-clear")
    assert not default_file.exists(), "Clear default vault must still work when the row is hidden"
    # Saving the dismissed active vault as the default again must not restore its row.
    h.click_control("settings-default-vault-current")
    assert default_file.read_text().strip() == str(second), default_file.read_text()
    h.click_control("settings-close")
    manager()
    hidden_rows()
    h.click_control("vault-manager-close")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [] and saved["dismissed"] == [str(desktop), str(second)], saved
    evidence.append({"state": "default-set-while-dismissed", "rows": [], "roots": saved["roots"],
                     "dismissed": saved["dismissed"]})

    # Reopening the active, dismissed vault through the folder chooser restores its pin.
    reopen_folder(second, "Second vault")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [str(second)], saved
    assert saved["dismissed"] == [str(desktop)], saved
    manager()
    rows = rows_now()
    assert rows == [f"vault-recent:{second}"], rows
    h.click_control("vault-manager-close")
    evidence.append({"state": "same-root-reopened", "rows": rows, "roots": saved["roots"],
                     "dismissed": saved["dismissed"]})

    # Remove it again, then reopen it through a vault URL link in its own note.
    manager()
    h.click_control(f"vault-more:{second}")
    h.click_control(f"vault-forget:{second}")
    wait(lambda: not rows_now(), "Removed Second vault row stayed in the chooser")
    h.click_control("vault-manager-close")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [] and saved["dismissed"] == [str(desktop), str(second)], saved
    h.open_note("Vault link")
    h.click_control("editor-link:rustidian://open?vault=Second%20vault")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [str(second)], saved
    assert saved["dismissed"] == [str(desktop)], saved
    manager()
    rows = rows_now()
    assert rows == [f"vault-recent:{second}"], rows
    h.click_control("vault-manager-close")
    evidence.append({"state": "same-root-url-reopened", "rows": rows, "roots": saved["roots"],
                     "dismissed": saved["dismissed"]})

    # Remove it again; a nested file and a note URL keep the dismissal and resolve the vault root.
    manager()
    h.click_control(f"vault-more:{second}")
    h.click_control(f"vault-forget:{second}")
    wait(lambda: not rows_now(), "Removed Second vault row stayed in the chooser")
    h.click_control("vault-manager-close")
    h.restart_desktop([nested])
    h.title_contains("Nested note")
    h.title_contains("Second vault")
    wait(lambda: metric("vault-indexing") == 0, "Nested file launch did not finish")
    manager()
    hidden_rows()
    h.click_control("vault-manager-close")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [] and saved["dismissed"] == [str(desktop), str(second)], saved
    evidence.append({"state": "nested-file-preserved-dismissal", "rows": [], "roots": saved["roots"],
                     "dismissed": saved["dismissed"]})
    h.restart_desktop(["rustidian://open?vault=Second%20vault&file=Sub%2FNested%20note"])
    h.title_contains("Nested note")
    h.title_contains("Second vault")
    wait(lambda: metric("vault-indexing") == 0, "Nested note URL launch did not finish")
    manager()
    hidden_rows()
    h.click_control("vault-manager-close")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [] and saved["dismissed"] == [str(desktop), str(second)], saved
    evidence.append({"state": "note-url-preserved-dismissal", "rows": [], "roots": saved["roots"],
                     "dismissed": saved["dismissed"]})

    # A vault URL launch is an explicit reopen and restores the pin.
    h.restart_desktop(["rustidian://open?vault=Second%20vault"])
    h.title_contains("Second vault")
    wait(lambda: metric("vault-indexing") == 0, "Second vault URL launch did not finish")
    saved = json.loads(catalog.read_text())
    assert saved["roots"] == [str(second)], saved
    assert saved["dismissed"] == [str(desktop)], saved
    manager()
    rows = rows_now()
    assert rows == [f"vault-recent:{second}"], rows
    h.click_control("vault-manager-close")
    evidence.append({"state": "vault-url-restored-pin", "rows": rows, "roots": saved["roots"],
                     "dismissed": saved["dismissed"]})

    # Reopening Desktop restores configured pin order.
    reopen_folder(desktop, "Desktop")
    manager()
    visible = controls()
    rows = rows_now()
    assert rows == [f"vault-recent:{desktop}", f"vault-recent:{second}"], rows
    assert visible[rows[0]][1] < visible[rows[1]][1], (
        "Explicitly reopened pins return in configured order", rows)
    evidence.append({"state": "reopened-order", "rows": rows,
                     "top": [visible[rows[0]][1], visible[rows[1]][1]]})
    h.click_control("vault-manager-close")
    unchanged()
    assert (second / "Home.md").read_text() == "# Second vault\n\nSECOND_ORIGINAL\n"
    assert nested.read_text() == "# Nested note\n\nNESTED_ORIGINAL\n"
    saved = json.loads(catalog.read_text())
    assert saved["dismissed"] == [], saved
    evidence.append({"state": "final", "roots": saved["roots"], "dismissed": saved["dismissed"]})
    (h.reports / "native-desktop-vault-loading.json").write_text(json.dumps(evidence, indent=2) + "\n")
    h.results.append("Pinned Desktop and default vault were removed from the chooser, stayed hidden through restart, cleared and re-saved the default via Settings while hidden, and explicitly reopened (folder chooser same-root, vault URL link, vault URL launch, folder chooser) back into configured pin order with original note bytes unchanged")

    # Opening the same vault shows the vault usable (tree, active note and
    # filename search) while the content index is held, then the index finishes.
    index_gate = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".index")
    entered_index = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".entered-index")
    entered_index.unlink(missing_ok=True)
    index_gate.touch()
    try:
        fill_folder_field(slow)
        h.key("ctrl+a")
        h.key("ctrl+c")
        h.pause()
        raw_click("vault-confirm")
        h.title_contains("Loading Desktop")
        wait(lambda: any(name.startswith(("file:p/Group", "file:o/Group")) for name in controls())
             and any(name.startswith("tab:") for name in controls()),
             "The opened vault's tree and active note did not appear while the index was held")
        wait(lambda: metric("vault-indexing") == 1,
             "The content index must still be running while the vault is usable")
        wait(lambda: entered_index.exists(),
             "The content index worker never reached its gated read")
        # Open a distinct note and search by filename while the index is held.
        h.click_control("file:o/Group001/Note05.md")
        wait(lambda: "tab:o/Group001/Note05.md" in controls(),
             "Opening a fixture note failed while the content index was held")
        h.title_contains("Note05")
        h.key("ctrl+o")
        h.type_text("Group001/Note05")
        wait(lambda: "quick-open:o/Group001/Note05.md" in controls(),
             "Filename search did not find a fixture note while the content index was held")
        h.key("Escape")
        # Reopening and dismissing the chooser must not cancel the content index.
        manager()
        h.click_control("vault-manager-close")
        wait(lambda: "vault-manager" not in controls(), "The chooser did not close")
        assert metric("vault-indexing") == 1, "Dismissing the chooser cancelled the content index"
        usable_while_indexing = True
        evidence.append({"state": "path-first-open", "usable_while_indexing": usable_while_indexing,
                         "indexing": metric("vault-indexing"),
                         "index_gate_entered": entered_index.exists()})
    finally:
        index_gate.unlink(missing_ok=True)
        entered_index.unlink(missing_ok=True)
    wait(lambda: metric("vault-indexing") == 0, "Loading Desktop indexing did not finish", timeout=90)
    # Full-text search finishes after the index and a later external edit appears.
    h.key("ctrl+shift+f")
    h.key("ctrl+a")
    h.type_text("Note05")
    wait(lambda: any(name.startswith("search-title:") for name in controls()),
         "Full-text search returned no results after indexing finished")
    h.key("Escape")
    edited = slow / "p/Group000/Note06.md"
    original_note = edited.read_text()
    try:
        edited.write_text(original_note + "\nEXTERNAL_AFTER_INDEX\n")
        wait(lambda: metric("vault-indexing") == 0, "External edit refresh did not finish", timeout=30)
        h.key("ctrl+shift+f")
        h.key("ctrl+a")
        h.type_text("EXTERNAL_AFTER_INDEX")
        wait(lambda: "search-title:p/Group000/Note06.md" in controls(),
             "An external edit after indexing was not picked up by search")
        h.key("Escape")
    finally:
        edited.write_text(original_note)
        wait(lambda: metric("vault-indexing") == 0, "Restoring the external edit did not finish", timeout=30)
    h.results.append("Opening the large fixture vault showed its file tree, active note and filename search while the content index was held, the chooser reopened and closed without cancelling the index, full-text search worked after indexing, and a later external edit appeared")

    # A loose file beside the default vault lists and indexes only its own
    # folder. A cancelled or failed folder switch must resume its content index
    # with that same file scope instead of indexing the default vault and
    # sibling projects around it.
    loose = h.base / "Loose Desktop"
    (loose / "o/deep").mkdir(parents=True, exist_ok=True)
    (loose / "p/repo").mkdir(parents=True, exist_ok=True)
    (loose / "info.md").write_text("# info\n\nLOOSE_INFO\n")
    (loose / "o/deep/Vault note.md").write_text("# Vault note\n\nNESTED_VAULT_SENTINEL\n")
    (loose / "p/repo/README.md").write_text("# README\n\nSIBLING_PROJECT_SENTINEL\n")
    previous_default = default_file.read_text()
    index_gate = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".index")
    entered_index = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".entered-index")
    list_gate = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".list")
    entered_list = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".entered-list")
    resolve_gate = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".resolve")
    entered_resolve = Path(h.environment["RUSTIDIAN_TEST_IO_GATE"] + ".entered-resolve")

    def loose_listing_stays_out():
        h.key("ctrl+o")
        h.type_text("Vault note")
        assert not [name for name in controls() if name.startswith("quick-open:")], controls()
        h.key("Escape")
        files = sorted(name for name in controls() if name.startswith("file:"))
        assert files == ["file:info.md"], files

    def loose_index_stays_out():
        h.key("ctrl+shift+f")
        h.key("ctrl+a")
        h.type_text("LOOSE_INFO")
        wait(lambda: "search-title:info.md" in controls(),
             "Full-text search did not find the loose file")
        h.key("ctrl+a")
        h.type_text("NESTED_VAULT_SENTINEL")
        wait(lambda: metric("search-pending") == 0,
             "Full-text search did not finish the nested-vault query")
        assert not [name for name in controls() if name.startswith("search-title:")], controls()
        h.key("Escape")
        h.click_control("files-tab")
        wait(lambda: "file:info.md" in controls(), "The Files tree did not return")
        files = sorted(name for name in controls() if name.startswith("file:"))
        assert files == ["file:info.md"], files

    def loose_listing_held():
        h.title_contains("info")
        wait(lambda: "file:info.md" in controls() and any(name.startswith("tab:") for name in controls()),
             "The loose file listing did not appear while its content index was held")
        wait(lambda: metric("vault-indexing") == 1, "The loose file content index must be running")
        wait(lambda: entered_index.exists(), "The loose file content index never reached its gated read")

    try:
        default_file.write_text(str(loose / "o") + "\n")
        # Cancelling a folder switch before its listing lands.
        index_gate.touch()
        entered_index.unlink(missing_ok=True)
        h.restart_desktop([loose / "info.md"])
        loose_listing_held()
        loose_listing_stays_out()
        fill_folder_field(slow)
        list_gate.touch()
        entered_list.unlink(missing_ok=True)
        try:
            raw_click("vault-confirm")
            wait(lambda: entered_list.exists() and str(slow) in entered_list.read_text(),
                 "The pending folder switch never reached its gated listing")
            entered_index.unlink(missing_ok=True)
            close_chooser(busy=True)
            wait(lambda: "vault-manager" not in controls() and metric("vault-loading") == 1,
                 "Closing the chooser did not cancel the pending switch")
            wait(lambda: entered_index.exists(),
                 "The resumed loose file content index never reached its gated read")
        finally:
            list_gate.unlink(missing_ok=True)
        index_gate.unlink(missing_ok=True)
        wait(lambda: metric("vault-indexing") == 0 and metric("vault-loading") == 0 and not workers(),
             "The resumed loose file index did not finish after the cancel", timeout=30)
        h.title_contains("info")
        loose_index_stays_out()
        evidence.append({"state": "loose-file-cancel",
                         "files": sorted(name for name in controls() if name.startswith("file:"))})

        # A pending folder switch whose listing fails.
        index_gate.touch()
        entered_index.unlink(missing_ok=True)
        h.restart_desktop([loose / "info.md"])
        loose_listing_held()
        loose_listing_stays_out()
        fill_folder_field(slow)
        entered_index.unlink(missing_ok=True)
        entered_resolve.unlink(missing_ok=True)
        resolve_gate.touch()
        moved = h.base / "Loading Desktop moved"
        try:
            raw_click("vault-confirm")
            wait(lambda: entered_resolve.exists() and str(slow) in entered_resolve.read_text(),
                 "The pending switch worker never reached its gated resolve")
            slow.rename(moved)
            try:
                resolve_gate.unlink(missing_ok=True)
                wait(lambda: entered_index.exists(),
                     "The failed switch did not resume the listed vault's index", timeout=30)
            finally:
                moved.rename(slow)
        finally:
            resolve_gate.unlink(missing_ok=True)
        close_chooser(busy=False)
        wait(lambda: "vault-manager" not in controls(), "The chooser did not close after the failed switch")
        index_gate.unlink(missing_ok=True)
        wait(lambda: metric("vault-indexing") == 0 and metric("vault-loading") == 0 and not workers(),
             "The resumed loose file index did not finish after the failure", timeout=30)
        h.title_contains("info")
        loose_index_stays_out()
        evidence.append({"state": "loose-file-failure",
                         "files": sorted(name for name in controls() if name.startswith("file:"))})
        h.results.append("Cancelling or failing a folder switch while a loose file beside the default vault was listed resumed its content index with the loose file scope; the nested default vault and sibling projects stayed out of the tree, quick open and full-text search")
    finally:
        index_gate.unlink(missing_ok=True)
        list_gate.unlink(missing_ok=True)
        resolve_gate.unlink(missing_ok=True)
        entered_list.unlink(missing_ok=True)
        entered_resolve.unlink(missing_ok=True)
        default_file.write_text(previous_default)

    # The content-index fallback only runs when the listing's automatic open
    # failed and the user has not changed the tab state since.
    home_vault = h.base / "Loose Desktop Home"
    home_vault.mkdir(parents=True, exist_ok=True)
    (home_vault / "Home.md").write_text("# Home\n\nHOME_NOTE\n")
    (home_vault / "Second.md").write_text("# Second\n\nSECOND_NOTE\n")
    unreadable = h.base / "Loose Desktop Unreadable"
    unreadable.mkdir(parents=True, exist_ok=True)
    (unreadable / "Home.md").write_bytes(b"\xff\xfe# unreadable\n")
    (unreadable / "Second.md").write_text("# Second\n\nSECOND_NOTE\n")
    unreadable_closed = h.base / "Loose Desktop Unreadable Closed"
    unreadable_closed.mkdir(parents=True, exist_ok=True)
    (unreadable_closed / "Home.md").write_bytes(b"\xff\xfe# unreadable\n")
    (unreadable_closed / "Second.md").write_text("# Second\n\nSECOND_NOTE\n")
    unreadable_blank = h.base / "Loose Desktop Unreadable Blank"
    unreadable_blank.mkdir(parents=True, exist_ok=True)
    (unreadable_blank / "Home.md").write_bytes(b"\xff\xfe# unreadable\n")
    (unreadable_blank / "Second.md").write_text("# Second\n\nSECOND_NOTE\n")
    file_vault = h.base / "Loading Desktop File"
    file_vault.mkdir(parents=True, exist_ok=True)
    (file_vault / "info.md").write_text("# info\n\nFILE_NOTE\n")

    def no_tabs():
        return not any(name.startswith(("tab:", "tab-full:")) for name in controls())

    def tabs_now():
        return sorted(name for name in controls() if name.startswith(("tab:", "tab-full:")))

    def index_settled(message):
        wait(lambda: metric("vault-indexing") == 0 and metric("vault-loading") == 0 and not workers(),
             message, timeout=30)

    try:
        # Fresh vault with a readable Home.md: closing the only tab during the
        # held index leaves zero tabs when the index finishes.
        index_gate.touch()
        entered_index.unlink(missing_ok=True)
        fill_folder_field(home_vault)
        raw_click("vault-confirm")
        wait(lambda: "vault-manager" not in controls() and "tab:Home.md" in controls()
             and entered_index.exists() and str(home_vault) in entered_index.read_text(),
             "The readable Home.md did not open while its index was held")
        h.key("ctrl+w")
        wait(no_tabs, "Closing the only Home tab did not leave zero tabs")
        index_gate.unlink(missing_ok=True)
        index_settled("The Home vault index did not finish after closing its tab")
        assert no_tabs(), controls()
        evidence.append({"state": "closed-home-stays-closed", "tabs": tabs_now()})

        # An unreadable Home.md still falls back to the first readable note.
        entered_index.unlink(missing_ok=True)
        index_gate.touch()
        fill_folder_field(unreadable)
        raw_click("vault-confirm")
        wait(lambda: "vault-manager" not in controls() and "file:Second.md" in controls()
             and entered_index.exists() and str(unreadable) in entered_index.read_text(),
             "The unreadable-first-note listing did not appear while its index was held")
        assert no_tabs(), "The unreadable first note must not open a tab"
        index_gate.unlink(missing_ok=True)
        index_settled("The unreadable-first-note index did not finish")
        wait(lambda: "tab:Second.md" in controls(),
             "The unreadable first note did not fall back to a readable note")
        assert "tab:Home.md" not in controls(), controls()
        evidence.append({"state": "unreadable-first-note-fallback", "tabs": tabs_now()})

        # Opening and closing Second.md during the held index is a user-chosen
        # tab state; the fallback must not reopen it when the index finishes.
        entered_index.unlink(missing_ok=True)
        index_gate.touch()
        fill_folder_field(unreadable_closed)
        raw_click("vault-confirm")
        wait(lambda: "vault-manager" not in controls() and "file:Second.md" in controls()
             and entered_index.exists() and str(unreadable_closed) in entered_index.read_text(),
             "The unreadable-first-note listing did not appear while its index was held")
        h.click_control("file:Second.md")
        wait(lambda: "tab:Second.md" in controls(), "Opening Second.md during the held index failed")
        h.key("ctrl+w")
        wait(no_tabs, "Closing Second.md did not leave zero tabs")
        index_gate.unlink(missing_ok=True)
        index_settled("The unreadable-first-note index did not finish after closing Second.md")
        assert no_tabs(), controls()
        evidence.append({"state": "closed-user-opened-note-stays-closed", "tabs": tabs_now()})

        # A deliberately blank tab stays blank when the index finishes.
        entered_index.unlink(missing_ok=True)
        index_gate.touch()
        fill_folder_field(unreadable_blank)
        raw_click("vault-confirm")
        wait(lambda: "vault-manager" not in controls() and "file:Second.md" in controls()
             and entered_index.exists() and str(unreadable_blank) in entered_index.read_text(),
             "The unreadable-first-note listing did not appear while its index was held")
        h.key("ctrl+t")
        blank_tab = {"tab:", "tab-full:"}
        wait(lambda: set(tabs_now()) == blank_tab, "A blank tab did not open during the held index")
        index_gate.unlink(missing_ok=True)
        index_settled("The unreadable-first-note index did not finish with the blank tab open")
        assert set(tabs_now()) == blank_tab, controls()
        evidence.append({"state": "blank-tab-stays-blank", "tabs": tabs_now()})

        # Closing the provisional tab of a cold file launch while the listing
        # is held leaves zero tabs after the index finishes.
        entered_list.unlink(missing_ok=True)
        list_gate.touch()
        h.restart_desktop([file_vault / "info.md"])
        wait(lambda: entered_list.exists() and str(file_vault) in entered_list.read_text(),
             "The cold file launch never reached its gated listing")
        h.title_contains("info")
        wait(lambda: "tab:info.md" in controls(),
             "The cold file launch did not show its provisional tab while the listing was held")
        wait(lambda: "close-tab:info.md" in controls(),
             "The provisional tab close control did not appear")
        h.click_control("close-tab:info.md")
        wait(no_tabs, "Closing the provisional tab during the held listing did not leave zero tabs")
        list_gate.unlink(missing_ok=True)
        index_settled("The file-launch vault did not finish after closing its provisional tab")
        assert no_tabs(), controls()
        evidence.append({"state": "closed-provisional-tab-stays-closed", "tabs": tabs_now()})
        h.results.append("Closing Home.md or a user-opened Second.md during the held index, or a cold-launch provisional tab while the listing was held, left zero tabs after indexing; a deliberately blank tab stayed blank, and an unreadable Home.md still fell back to opening Second.md")
    finally:
        index_gate.unlink(missing_ok=True)
        list_gate.unlink(missing_ok=True)
        entered_index.unlink(missing_ok=True)
        entered_list.unlink(missing_ok=True)
    (h.reports / "native-desktop-vault-loading.json").write_text(json.dumps(evidence, indent=2) + "\n")
