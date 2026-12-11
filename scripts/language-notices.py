"""Add license notices for every crate in the Linux build that the baseline notices lack.

The baseline is a verified THIRD_PARTY_NOTICES.txt; a crate counts as covered when a
line there reads "<name> <version> — <license>". The build's crates come from
`cargo tree --frozen --edges no-dev` for x86_64 Linux: normal and build dependencies,
since build scripts can generate shipped code. Each added crate is read from the Cargo
cache and checked against its Cargo.lock checksum: its root license files, the
name-table notices of fonts it embeds and, for two-face 0.5.2, its grammar
acknowledgements. The RaTeX crates ship no license file; assets/fonts/LICENSE-RaTeX.txt
holds upstream's MIT text and the KaTeX font license.

Offline after `cargo fetch --locked`; stdlib-only. The two-face 0.5.2 acknowledgement
dump is zlib-compressed bincode 1: two vectors of (u32 license enum, UTF-8 text, UTF-8
path), with u64 lengths. Its syntax/theme schema lives in src/acknowledgement/core_types.rs.
"""
import argparse
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tarfile
import tomllib
import zlib

ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-unknown-linux-gnu"
# The verified v0.1.0 release notices this script extends; any other baseline is refused.
BASELINE_NOTICES_SHA256 = "f63a6a19f1cca09c4b21dd8276953cd1a91ec979e1c67f3e98cab93ee1fde969"
COVERED = re.compile(r"^([\w.-]+) ([0-9][^\s]*) — ", re.M)
LICENSE_FILE = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense)", re.I)
FALLBACK = {"ratex-": ROOT / "assets/fonts/LICENSE-RaTeX.txt",
            "gl_generator": ROOT / "vendor/LICENSE-APACHE", "khronos_api": ROOT / "vendor/LICENSE-APACHE"}
# Crates whose font licence texts sit in a subfolder, not at the crate root.
LICENSE_DIRS = {"epaint_default_fonts": "fonts/"}
GRAMMARS = ("two-face", "0.5.2+bat-0.26.1")
SEPARATOR = "=" * 70


def build_crates():
    """(name, version) of every crate compiled into the Linux build, except Rustidian."""
    tree = subprocess.check_output(
        ["cargo", "tree", "--frozen", "--edges", "no-dev", "--target", TARGET,
         "--prefix", "none", "--format", "{p}"], cwd=ROOT, text=True)
    crates = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    package = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]
    return {(name, version.removeprefix("v")) for name, version in crates} - {(package["name"], package["version"])}


def crate_archive(name, version, checksum):
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    for path in sorted((cargo_home / "registry/cache").glob(f"*/{name}-{version}.crate")):
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() == checksum:
            return data
    raise ValueError(f"{name} {version} with its locked checksum is not in the Cargo cache; run cargo fetch --locked")


def local_crate_paths():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1"], cwd=ROOT, text=True)
    return {(package["name"], package["version"]): Path(package["manifest_path"]).parent
            for package in json.loads(metadata)["packages"]}


class Acknowledgements:
    def __init__(self, data):
        self.data = data
        self.offset = 0

    def integer(self, fmt):
        value = struct.unpack_from(fmt, self.data, self.offset)[0]
        self.offset += struct.calcsize(fmt)
        return value

    def string(self):
        length = self.integer("<Q")
        end = self.offset + length
        if end > len(self.data):
            raise ValueError("Truncated acknowledgement string")
        value = self.data[self.offset:end].decode("utf-8")
        self.offset = end
        return value

    def licenses(self, expected):
        if self.integer("<Q") != expected:
            raise ValueError("Pinned acknowledgement schema changed")
        licenses = []
        for _ in range(expected):
            kind, text, path = self.integer("<I"), self.string(), self.string()
            if kind > 7 or not text or not path:
                raise ValueError("Invalid acknowledgement entry")
            licenses.append((path, text))
        return licenses


def grammar_licenses(dump):
    reader = Acknowledgements(zlib.decompress(dump))
    syntaxes = reader.licenses(66)
    reader.licenses(12)  # Themes are unused: src/syntax.rs builds Rustidian's own palette.
    if reader.offset != len(reader.data):
        raise ValueError("Unexpected bytes after pinned acknowledgement vectors")
    return syntaxes


def font_notices(data):
    """Copyright (name 0) and license (name 13) strings from a font's name table."""
    notices = []
    for index in range(struct.unpack_from(">H", data, 4)[0]):
        tag, _, table, _ = struct.unpack_from(">4sIII", data, 12 + index * 16)
        if tag != b"name":
            continue
        _, count, storage = struct.unpack_from(">HHH", data, table)
        for record in range(count):
            platform, _, _, name, length, offset = struct.unpack_from(">HHHHHH", data, table + 6 + record * 12)
            if name in (0, 13):
                raw = data[table + storage + offset:table + storage + offset + length]
                text = raw.decode("utf-16-be" if platform in (0, 3) else "mac_roman")
                if text not in notices:
                    notices.append(text)
    return notices


def crate_notice_from_files(name, version, files):
    """One section with the crate's license files, then its fonts' notices and grammars."""
    manifest = tomllib.loads(files["Cargo.toml"].decode("utf-8"))["package"]
    names = sorted(path for path in files if "/" not in path and LICENSE_FILE.match(path))
    names += sorted(path for path in files if path.startswith(LICENSE_DIRS.get(name, "\0")) and path.endswith(".txt"))
    if manifest.get("license-file") in files and manifest["license-file"] not in names:
        names.append(manifest["license-file"])
    texts = [(path, files[path].decode("utf-8").rstrip()) for path in names]
    fonts = {}
    for path in sorted(files):
        lower = path.lower()
        data = None
        if lower.endswith((".ttf", ".otf")):
            data = files[path]
        elif lower.endswith((".ttf.gz", ".otf.gz")):
            data = gzip.decompress(files[path])
        if data is not None:
            fonts.setdefault(tuple(font_notices(data)), []).append(Path(path).name)
    grammars = grammar_licenses(files["generated/acknowledgements_full.bin"]) if (name, version) == GRAMMARS else []
    fallback = next((path for start, path in FALLBACK.items() if name.startswith(start)), None)
    section = SEPARATOR + f"\n{name} {version} — {manifest.get('license', 'see license file')}\n"
    for path, text in texts:
        section += f"\n--- {path} ---\n{text}\n"
    if not texts:
        section += f"\nThe package ships no license file{'; see ' + fallback.name + ' below' if fallback else ''}.\n"
    for notices, paths in fonts.items():
        section += "\n> Font name-table notices: " + ", ".join(paths) + "\n\n" + "\n\n".join(notices) + "\n"
    if grammars:
        section += ("\nMost of the code for generating theme and syntax dumps and curating them is taken from the bat project (https://github.com/sharkdp/bat).\n"
                    "\nEmbedded grammar acknowledgements from two-face 0.5.2+bat-0.26.1\nhttps://codeberg.org/CosmicHarper/two-face/src/tag/v0.5.2+bat-0.26.1/generated/acknowledgements_full.md\n"
                    + "".join("\n" + "-" * 72 + "\n" + path + "\n\n" + text.rstrip() + "\n" for path, text in grammars))
    return section, len(grammars), bool(texts), fallback


def crate_notice(name, version, data):
    prefix = f"{name}-{version}/"
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        files = {member.name.removeprefix(prefix): archive.extractfile(member).read()
                 for member in archive.getmembers() if member.isfile() and member.name.startswith(prefix)}
    return crate_notice_from_files(name, version, files)


def path_crate_notice(name, version, directory):
    files = {}
    for path in sorted(directory.rglob("*")):
        if not path.is_file():
            continue
        relative = path.relative_to(directory)
        if any(part in (".git", "target") for part in relative.parts):
            continue
        files[relative.as_posix()] = path.read_bytes()
    return crate_notice_from_files(name, version, files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-notices", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    baseline = args.baseline_notices.read_bytes()
    if hashlib.sha256(baseline).hexdigest() != BASELINE_NOTICES_SHA256:
        sys.exit(f"{args.baseline_notices} is not the verified v0.1.0 notices file")
    text = baseline.decode("utf-8")
    if text.startswith("Rustidian alpha: "):
        text = "Rustidian: " + text.removeprefix("Rustidian alpha: ")
    # The baseline lists the font crates without their licence texts; add them again below.
    covered = {crate for crate in COVERED.findall(text) if crate[0] not in LICENSE_DIRS}
    locked = {(package["name"], package["version"]): package.get("checksum")
              for package in tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]}
    crates = build_crates()
    local_paths = local_crate_paths()
    if any(name == GRAMMARS[0] and (name, version) != GRAMMARS for name, version in crates - covered):
        parser.error("two-face changed version; update the pinned grammar acknowledgement reader")
    sections, fallbacks, added, without_file, grammar_count = [], {}, [], [], 0
    for name, version in sorted(crates - covered):
        checksum = locked.get((name, version))
        if checksum:
            section, grammars, has_file, fallback = crate_notice(name, version, crate_archive(name, version, checksum))
        elif (name, version) in local_paths:
            section, grammars, has_file, fallback = path_crate_notice(name, version, local_paths[(name, version)])
        else:
            continue  # A crate with neither a checked archive nor a checkout is reported missing below.
        sections.append(section)
        grammar_count += grammars
        added.append(f"{name} {version}")
        if not has_file and fallback:
            fallbacks.setdefault(fallback, []).append(name)
        elif not has_file:
            without_file.append(f"{name} {version}")
    for path, names in fallbacks.items():
        sections.append(SEPARATOR + f"\n{path.name}, the license text for {', '.join(names)}\n\n"
                        + path.read_text(encoding="utf-8").rstrip() + "\n")
    if sections:
        text = text.rstrip("\n") + "\n\n\nCrates added since the baseline notices\n\n" + "\n".join(sections)
    text += "\n\n" + SEPARATOR + "\nExcalidraw laser-pointer — MIT; native constant stroke algorithm adapted from 4372494df0805507ec302026cdc69ae76b9304dc\n\n" + (ROOT / "vendor/LICENSE-excalidraw").read_text()
    text += "\n\n" + SEPARATOR + "\nperfect-freehand — MIT; native stroke algorithm adapted from 176e00f2399f4969e1b0965c5921d96a3e50ce9f\n\n" + (ROOT / "vendor/LICENSE-perfect-freehand").read_text()
    text += "\n\n" + SEPARATOR + "\nRough.js / hachure-fill — MIT; native rendering corrections\n\n" + (ROOT / "vendor/roughr/REFERENCE_LICENSE").read_text()
    for notice in sorted((ROOT / "assets/fonts/drawing").glob("LICENSE-*.txt")):
        text += "\n\n" + SEPARATOR + "\nDrawing font: " + notice.stem + "\n\n" + notice.read_text()
    output = text.encode("utf-8")
    missing = sorted(f"{name} {version}" for name, version in crates - set(COVERED.findall(text)))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(output)
    print(json.dumps({
        "baseline_sha256": hashlib.sha256(baseline).hexdigest(), "build_crates": len(crates),
        "added": added, "added_without_license_file": without_file, "grammar_licenses": grammar_count,
        "baseline_crates_not_in_build": sorted(f"{name} {version}" for name, version in covered - crates),
        "missing_notices": missing, "notices_sha256": hashlib.sha256(output).hexdigest(),
    }))
    if missing:
        sys.exit("Crates without a notice: " + ", ".join(missing))


if __name__ == "__main__":
    main()
