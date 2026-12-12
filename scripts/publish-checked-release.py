"""Publish an explicitly requested, successful UX run from an Actions runner."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import time


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def api(endpoint, payload=None):
    args = ["gh", "api", endpoint]
    if payload is not None:
        args += ["--method", "PATCH", "--input", "-"]
    result = subprocess.run(args, input=None if payload is None else json.dumps(payload), check=True, capture_output=True, text=True)
    return json.loads(result.stdout)


def release_metadata(repo, tag):
    # Resolve the owned draft through gh, then read its exact numeric endpoint.
    # Newly created drafts can be absent from the paginated REST release list.
    for attempt in range(5):
        try:
            release = json.loads(command("gh", "release", "view", tag, "--repo", repo, "--json", "apiUrl"))
            return api(release["apiUrl"])
        except subprocess.CalledProcessError:
            if attempt == 4:
                raise
            time.sleep(min(2 ** (attempt + 1), 8))


def digest(path):
    with path.open("rb") as incoming:
        return hashlib.file_digest(incoming, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", required=True, type=int)
    args = parser.parse_args()
    assert os.environ.get("GITHUB_ACTIONS") == "true", "Use the explicitly dispatched Actions publication job"
    repo = os.environ["GITHUB_REPOSITORY"]
    assert repo == "MasihMoafi/rustidian"
    run = json.loads(command("gh", "run", "view", str(args.run), "--repo", repo, "--json", "status,conclusion,headSha,workflowName,url"))
    assert run["status"] == "completed" and run["conclusion"] == "success", run
    assert run["workflowName"] == "Rustidian UX candidate", run
    source = run["headSha"]
    assets = Path("release-assets")
    subprocess.run(["gh", "run", "download", str(args.run), "--repo", repo, "--name", "rustidian-verified-" + source, "--dir", str(assets)], check=True)
    for line in (assets / "SHA256SUMS").read_text().splitlines():
        expected, name = line.split(None, 1)
        name = name.strip()
        assert Path(name).name == name, "Unexpected checksum path"
        assert digest(assets / name) == expected, name
    info = json.loads((assets / "BUILDINFO.json").read_text())
    assert info["source_commit"] == source
    version = info["version"].removeprefix("Rustidian ")
    assert re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version), version
    checks = info["gui_checks"]
    required = {"table-resize", "undo", "palette-queued", "recovery", "graph-relationships", "font-families"}
    required.update({"drawing", "drawing-tools", "drawing-gestures", "drawing-library"})
    assert len(checks) >= 16 and required <= checks.keys(), f"Missing required GUI checks: {sorted(required - checks.keys())}"
    assert all(check["status"] == "passed" for check in checks.values())
    package = info["debian_verification"]
    assert package["status"] == "passed" and package["system_install_upgrade_remove_purge"]
    assert package["exact_binary_sha256"] == info["binary_sha256"]
    assert digest(assets / "rustidian-linux-amd64.deb") == package["package_sha256"]
    with tarfile.open(assets / "rustidian-linux-x86_64.tar.gz") as archive:
        member = archive.extractfile("rustidian")
        assert member is not None and hashlib.file_digest(member, "sha256").hexdigest() == info["binary_sha256"]
    # Runtime and portable installer sources must match the checked revision.
    subprocess.run(["git", "diff", "--exit-code", source, "HEAD", "--", "Cargo.toml", "Cargo.lock", "src", "vendor", "assets", "demo-vault", "docs/brand", "scripts/install-linux.py", "scripts/package-linux.py", "scripts/package-deb.py", "scripts/package-plugin.py", "scripts/stage-plugins.sh"], check=True)
    # Keep the checked installer byte-for-byte and test its installed launcher.
    bundle = Path("verified-bundle")
    with tarfile.open(assets / "rustidian-linux-x86_64.tar.gz") as archive:
        archive.extractall(bundle, filter="data")
    binary = bundle / "rustidian"
    assert digest(binary) == info["binary_sha256"]
    plugin_assets = []
    for name in ("agent", "drawing", "dictation", "read-aloud"):
        directory = bundle / "plugins" / name
        manifest = json.loads((directory / "plugin.json").read_text())
        assert manifest["id"] == name and manifest["executable"] == f"rustidian-{name}-plugin"
        assert digest(directory / manifest["executable"]) == info["plugin_sha256"][name]
        filename = f"rustidian-{name}-linux-x86_64.tar.gz"
        subprocess.run(["tar", "--sort=name", "--mtime=@0", "--owner=0", "--group=0",
                        "-czf", assets / filename, "-C", directory.parent, name], check=True)
        plugin_assets.append(filename)
    subprocess.run(["sudo", "apt-get", "install", "-y", "--no-install-recommends", "./" + str(assets / "rustidian-linux-amd64.deb")], check=True)
    assert digest(Path("/usr/lib/rustidian/rustidian")) == info["binary_sha256"]
    for demo in (bundle / "demo-vault", Path("/usr/share/rustidian/demo-vault")):
        subprocess.run(["diff", "-qr", "demo-vault", demo], check=True)
    subprocess.run(["python3", "tests/gui_smoke.py", "--binary", "/usr/bin/rustidian", "--section", "undo"], check=True)
    smoke = json.loads(Path("reports/gui-results.json").read_text())
    assert smoke["status"] == "passed"
    subprocess.run(["python3", "tests/gui_smoke.py", "--binary", "/usr/bin/rustidian", "--section", "palette-queued"], check=True)
    palette = json.loads(Path("reports/gui-results.json").read_text())
    assert palette["status"] == "passed"
    subprocess.run(["python3", "tests/gui_smoke.py", "--binary", "/usr/bin/rustidian", "--section", "syntax"], check=True)
    syntax = json.loads(Path("reports/gui-results.json").read_text())
    assert syntax["status"] == "passed"
    package = json.loads(command("python3", "tests/debian_package.py", "--binary", str(binary), "--package", str(assets / "rustidian-linux-amd64.deb"), "--notices", str(assets / "THIRD_PARTY_NOTICES.txt"), "--system"))
    assert package["status"] == "passed" and package["exact_binary_sha256"] == info["binary_sha256"]
    assert package["package_sha256"] == digest(assets / "rustidian-linux-amd64.deb")
    info["debian_verification"] = package
    info["installed_package_gui"] = smoke
    info["installed_package_palette"] = palette
    info["installed_package_syntax"] = syntax
    info["packaging_source_commit"] = os.environ["GITHUB_SHA"]
    info["depends"] = command("dpkg-deb", "--field", str(assets / "rustidian-linux-amd64.deb"), "Depends")
    (assets / "BUILDINFO.json").write_text(json.dumps(info, indent=2) + "\n")
    (assets / "SHA256SUMS").write_text("".join(digest(assets / name) + "  " + name + "\n" for name in ("rustidian-linux-amd64.deb", "rustidian-linux-x86_64.tar.gz", "BUILDINFO.json", *plugin_assets)))
    publication_source = os.environ["GITHUB_SHA"]
    tag = "v" + version
    base = "https://github.com/" + repo + "/releases/download/" + tag + "/"
    total = sum(len(value["checks"]) for value in checks.values())
    notes = assets / "release-notes.md"
    notes.write_text(
        "**[Download the Debian/Ubuntu installer](" + base + "rustidian-linux-amd64.deb)** · [Portable Linux archive](" + base + "rustidian-linux-x86_64.tar.gz) · [Checksums](" + base + "SHA256SUMS)\n\n"
        "Linux x86_64, Ubuntu 22.04 or newer, glibc 2.35 or newer. Download the `.deb` and `SHA256SUMS`, then run these commands.\n\n"
        "```sh\nsha256sum --check --ignore-missing SHA256SUMS\nsudo apt install ./rustidian-linux-amd64.deb\n```\n\n"
        "### Organize notes from the graph\n\n"
        "Open **Graph view → Organize** to find notes that share a title or have no links to other notes. Check the folder before you rename or move a file. Right-click a note in either graph for file actions.\n\n"
        "The demo notebook opens with a mountain sunrise, a checklist and links to try. Existing notebooks keep their own Home note. Find all seven palettes in **Settings → Appearance**. The screenshots use **Signature**.\n\n"
        "Drawboard now shares a texture budget across visible fills in large drawings. If it stops, the drawing stays out of the text editor. Restart Drawboard from the message or expand the details to see what happened.\n\n"
        "Open **Settings → Plugins** and enable **Drawboard**. If you have an older package selected, save your work, turn Drawboard off, choose **… → Use bundled version**, then turn it back on. Updating Rustidian preserves your selection.\n\n"
        "Press **Ctrl+P** and choose **Excalidraw: Create new drawing**. Press **B** to fill a region or **Ctrl+/** to search drawing commands. Select shapes and use **Ctrl+Shift+Arrow** to align edges. With at least three shapes selected, **Alt+H** and **Alt+V** distribute them horizontally and vertically.\n\n"
        "All four native plugins are included. To [download Drawboard separately](" + base + "rustidian-drawing-linux-x86_64.tar.gz), extract the archive and select its folder under **Settings → Plugins → Install from folder**. Install only packages you trust.\n\n"
        "The [verification run](" + run["url"] + ") covered " + str(total) + " native checks across " + str(len(checks)) + " groups, core tests, the Debian package lifecycle and the portable installer. `BUILDINFO.json` records the source revision and executable checksums.\n\n"
        "Rustidian supports native Rustidian plugins. Obsidian community plugins remain unsupported.\n"
    )
    existing = subprocess.run(["gh", "release", "view", tag, "--repo", repo, "--json", "isDraft,targetCommitish"], capture_output=True, text=True)
    if existing.returncode:
        subprocess.run(["gh", "release", "create", tag, "--repo", repo, "--target", publication_source, "--draft", "--title", "Rustidian " + version + " — Linux installers", "--notes-file", str(notes)], check=True)
    else:
        release = json.loads(existing.stdout)
        assert release["targetCommitish"] == publication_source, "Existing release targets another revision"
    release = release_metadata(repo, tag)
    current = {value["name"]: value for value in release["assets"]}
    names = ["rustidian-linux-amd64.deb", "rustidian-linux-x86_64.tar.gz", "BUILDINFO.json", "SHA256SUMS", "THIRD_PARTY_NOTICES.txt", *plugin_assets]
    for name in names:
        expected = "sha256:" + digest(assets / name)
        if name in current:
            assert current[name].get("digest") == expected, "Existing asset differs: " + name
        else:
            assert release["draft"], "Only an owned draft may receive new release assets"
            subprocess.run(["gh", "release", "upload", tag, str(assets / name), "--repo", repo], check=True)
    release = release_metadata(repo, tag)
    current = {value["name"]: value for value in release["assets"]}
    assert all(current[name].get("digest") == "sha256:" + digest(assets / name) for name in names)
    if release["draft"]:
        subprocess.run(["gh", "release", "edit", tag, "--repo", repo, "--draft=false", "--latest", "--notes-file", str(notes)], check=True)
    # A concurrent public-main change must never be overwritten.
    main_ref = api("repos/" + repo + "/git/ref/heads/main")["object"]["sha"]
    subprocess.run(["git", "merge-base", "--is-ancestor", main_ref, publication_source], check=True)
    api("repos/" + repo + "/git/refs/heads/main", {"sha": publication_source, "force": False})
    receipt = {"status": "published", "tag": tag, "source_commit": source, "packaging_source_commit": publication_source, "verification_run": run["url"], "url": "https://github.com/" + repo + "/releases/tag/" + tag, "assets": {name: {"sha256": digest(assets / name), "bytes": (assets / name).stat().st_size, "url": base + name} for name in names}, "native_checks": total, "native_groups": len(checks), "network": "GitHub runner uploaded directly; no local VPN transfer"}
    Path("publication.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as summary:
        summary.write("[Download Rustidian .deb](" + base + "rustidian-linux-amd64.deb) · [Release](" + receipt["url"] + ")\n")


if __name__ == "__main__":
    main()
