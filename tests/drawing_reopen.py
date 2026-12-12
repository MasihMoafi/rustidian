"""Reopen only the known artificial fixtures made by the native window run."""
from pathlib import Path
import json
import base64
from playwright.sync_api import sync_playwright, TimeoutError as BrowserTimeout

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
                page.get_by_text("100%", exact=True).first.wait_for()
                path = folder / ("roundtrip." + ext)
                try:
                    with page.expect_file_chooser(timeout=4000) as chooser:
                        page.get_by_text("Open", exact=True).first.click(timeout=3000)
                    chooser.value.set_files(path)
                except BrowserTimeout:
                    page.keyboard.press("Escape")
                    mime = {"png":"image/png", "svg":"image/svg+xml", "excalidraw":"application/vnd.excalidraw+json"}[ext]
                    page.evaluate("""([name, data, type]) => {
                        const files = new DataTransfer();
                        files.items.add(new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], name, {type}));
                        document.querySelector("canvas").dispatchEvent(new DragEvent("drop", {
                            bubbles: true, cancelable: true, dataTransfer: files, clientX: 640, clientY: 400
                        }));
                    }""", [path.name, base64.b64encode(path.read_bytes()).decode(), mime])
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
