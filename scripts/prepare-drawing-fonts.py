"""Reproduce native font assets from the pinned Excalidraw web font subsets.

Run on a remote worker with fonttools and brotli as pinned in drawing-reference.yml.
The output includes the original font notices and a source/output hash manifest.
"""
import hashlib
import io
import json
import tarfile
import tempfile
import urllib.request
from pathlib import Path

from fontTools.merge import Merger
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

REVISION = "4372494df0805507ec302026cdc69ae76b9304dc"
FAMILIES = {"Excalifont": 400, "Nunito": 500, "ComicShanns": 400,
            "Lilita": 400, "Cascadia": 400, "Assistant": 400}


def main():
    output = Path("reports/drawing-fonts")
    output.mkdir(parents=True, exist_ok=True)
    url = f"https://codeload.github.com/excalidraw/excalidraw/tar.gz/{REVISION}"
    with urllib.request.urlopen(url, timeout=90) as response:
        archive = tarfile.open(fileobj=io.BytesIO(response.read()), mode="r:gz")
    manifest = {"source": url, "fonts": {}}
    with archive, tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        for family, weight in FAMILIES.items():
            members = sorted((member for member in archive.getmembers()
                              if f"/fonts/{family}/" in member.name and member.name.endswith(".woff2")
                              and (family != "Assistant" or member.name.endswith("Assistant-Regular.woff2"))),
                             key=lambda member: member.name)
            assert members, family
            paths, notices, sources = [], set(), []
            for member in members:
                data = archive.extractfile(member).read()
                font = TTFont(io.BytesIO(data))
                for entry in font["name"].names:
                    if entry.nameID in (0, 13, 14):
                        notices.add(entry.toUnicode())
                if "fvar" in font:
                    axes = {axis.axisTag: weight if axis.axisTag == "wght" else axis.defaultValue
                            for axis in font["fvar"].axes}
                    font = instantiateVariableFont(font, axes, inplace=True)
                font.flavor = None
                path = root / (Path(member.name).stem + ".ttf")
                font.save(path)
                paths.append(str(path))
                sources.append({"path": member.name.split("/", 1)[1],
                                "sha256": hashlib.sha256(data).hexdigest()})
            merged = Merger().merge(paths) if len(paths) > 1 else TTFont(paths[0])
            # Native font derivatives have their own names, preserving reserved
            # upstream names only in attribution and source metadata.
            native_name = {"Excalifont":"Rustidian Sketch", "Nunito":"Rustidian Rounded",
                "ComicShanns":"Rustidian Sketch Mono", "Lilita":"Rustidian Display",
                "Cascadia":"Rustidian Legacy Mono", "Assistant":"Rustidian Interface"}[family]
            for name_id, value in [(1,native_name),(2,"Regular"),(4,native_name),
                                   (6,native_name.replace(" ","-")),(16,native_name),(17,"Regular")]:
                merged["name"].setName(value, name_id, 3, 1, 0x409)
                merged["name"].setName(value, name_id, 1, 0, 0)
            target = output / (family + ".ttf")
            merged.save(target)
            # Full notices are maintained alongside the shipped assets; font
            # name tables alone often contain only a license URL.
            notice = Path("assets/fonts/drawing") / ("LICENSE-" + family + ".txt")
            (output / notice.name).write_text(notice.read_text(), encoding="utf-8")
            manifest["fonts"][family] = {"weight": weight, "sources": sources,
                "sha256": hashlib.sha256(target.read_bytes()).hexdigest(),
                "glyphs": len(merged.getBestCmap()), "family": merged["name"].getDebugName(1)}
            (output / "provenance.json").write_text(json.dumps(manifest, indent=2) + "\n")
            print(family, manifest["fonts"][family], flush=True)


if __name__ == "__main__":
    main()
