"""Reopen only the known artificial fixtures made by the native window run."""
from pathlib import Path
import json
from playwright.sync_api import sync_playwright

folder = Path("reports/drawing-tools")
with sync_playwright() as pw:
    browser = pw.chromium.launch()
    for ext in ("png", "svg", "excalidraw"):
        with browser.new_context(viewport={"width": 1440, "height": 960}) as context:
            page = context.new_page()
            page.add_init_script("delete window.showOpenFilePicker")
            page.goto("https://excalidraw.com", wait_until="domcontentloaded")
            page.get_by_role("button", name="Arrow", exact=True).wait_for()
            try:
                with page.expect_file_chooser(timeout=8000) as chooser:
                    page.keyboard.press("Control+o")
                chooser.value.set_files(folder / ("roundtrip." + ext))
                page.wait_for_function("""() => JSON.parse(localStorage.getItem('excalidraw') || '[]')
                    .some(e => e.text === 'Vault API' && !e.isDeleted)""", timeout=10000)
                scene = page.evaluate("JSON.parse(localStorage.getItem('excalidraw')).filter(e => !e.isDeleted)")
                (folder / f"reopen-{ext}.json").write_text(json.dumps(scene, indent=2))
                shape, label = scene
                assert shape["type"] == "rectangle" and label["containerId"] == shape["id"]
                assert shape["boundElements"][0]["id"] == label["id"]
                print(ext, shape["width"], shape["height"], label["text"])
            finally:
                page.screenshot(path=str(folder / f"reopen-{ext}.png"))
