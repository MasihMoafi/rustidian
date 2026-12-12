"""Capture actual reference gestures in a disposable browser context."""
import json
from pathlib import Path

from playwright.sync_api import sync_playwright


def main():
    reports = Path("reports/drawing-reference")
    reports.mkdir(parents=True, exist_ok=True)
    observations = []
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        try:
            context = browser.new_context(viewport={"width": 1200, "height": 800})
            try:
                page=context.new_page()
                page.goto("https://excalidraw.com", wait_until="domcontentloaded")
                page.get_by_role("button", name="Arrow", exact=True).wait_for()
                page.keyboard.press("a")
                page.get_by_test_id("round-arrow").locator("..").click()
                page.locator('input[name="sloppiness"]').first.locator("..").click()
                for x,y in [(420,260),(620,405),(850,260)]:
                    page.mouse.click(x,y)
                page.keyboard.press("Enter")
                page.mouse.click(1000,650)
                page.screenshot(path=str(reports / "smooth-curve.png"))
            finally:
                context.close()
            context = browser.new_context(viewport={"width": 1200, "height": 800})
            try:
                page=context.new_page()
                page.goto("https://excalidraw.com", wait_until="domcontentloaded")
                page.get_by_role("button", name="Arrow", exact=True).wait_for()
                page.keyboard.press("r")
                page.mouse.move(420,300)
                page.mouse.down()
                page.mouse.move(540,400,steps=8)
                page.mouse.up()
                page.mouse.move(544,350)
                page.mouse.down()
                page.mouse.move(594,350,steps=8)
                page.mouse.up()
                page.wait_for_timeout(600)
                resized=page.evaluate("JSON.parse(localStorage.getItem('excalidraw') || '[]')")
                assert len(resized)==1 and abs(resized[0]["x"]-420)<1 and abs(resized[0]["width"]-170)<1, resized
                observations.append({"gesture":"resize rectangle from outside side border", "saved":resized})
                page.screenshot(path=str(reports / "side-border-resize.png"))
                page.evaluate("localStorage.clear()")
                page.reload(wait_until="domcontentloaded")
                page.get_by_role("button", name="Arrow", exact=True).wait_for()
                for x in (420,700):
                    page.keyboard.press("r")
                    page.mouse.move(x,300)
                    page.mouse.down()
                    page.mouse.move(x+120,400,steps=8)
                    page.mouse.up()
                page.keyboard.press("Control+a")
                page.keyboard.press("Control+g")
                page.mouse.dblclick(480,300)
                page.wait_for_timeout(300)
                page.screenshot(path=str(reports / "group-double-click.png"))
                assert page.locator("textarea:visible").count()==0
                page.mouse.move(480,300)
                page.mouse.down()
                page.mouse.move(500,330,steps=8)
                page.mouse.up()
                page.wait_for_timeout(600)
                page.screenshot(path=str(reports / "group-member-moved.png"))
                observations.append({"gesture":"double click group then drag member", "saved":page.evaluate("JSON.parse(localStorage.getItem('excalidraw') || '[]')")})
                page.keyboard.press("Escape")
                page.screenshot(path=str(reports / "group-escape.png"))
                # Start a new scene: Escape changes selection history, so Undo
                # here is not a reliable way to restore the member's position.
                page.evaluate("localStorage.clear()")
                page.reload(wait_until="domcontentloaded")
                page.get_by_role("button", name="Arrow", exact=True).wait_for()
                for x in (420,700):
                    page.keyboard.press("r")
                    page.mouse.move(x,300)
                    page.mouse.down()
                    page.mouse.move(x+120,400,steps=8)
                    page.mouse.up()
                page.keyboard.press("Control+a")
                page.keyboard.press("Control+g")
                page.keyboard.press("r")
                page.mouse.move(560,500)
                page.mouse.down()
                page.mouse.move(680,600,steps=8)
                page.mouse.up()
                page.keyboard.press("Control+a")
                page.keyboard.press("Control+g")
                page.mouse.dblclick(480,300)
                page.screenshot(path=str(reports / "nested-group-outer.png"))
                page.wait_for_timeout(700)
                page.mouse.dblclick(480,300)
                page.screenshot(path=str(reports / "nested-group-inner.png"))
                assert page.locator("textarea:visible").count()==0
                page.mouse.move(480,300)
                page.mouse.down()
                page.mouse.move(500,330,steps=8)
                page.mouse.up()
                page.wait_for_timeout(600)
                observations.append({"gesture":"nested group member drag", "saved":page.evaluate("JSON.parse(localStorage.getItem('excalidraw') || '[]')")})
            finally:
                context.close()
            for route in ("sharp", "round", "elbow", "line"):
                context = browser.new_context(viewport={"width": 1200, "height": 800})
                try:
                    page = context.new_page()
                    page.goto("https://excalidraw.com", wait_until="domcontentloaded")
                    page.get_by_role("button", name="Arrow", exact=True).wait_for()
                    page.keyboard.press("l" if route == "line" else "a")
                    if route != "line":
                        route_input = page.get_by_test_id(route + "-arrow")
                        route_input.locator("..").click()
                        assert route_input.is_checked()
                    page.mouse.click(440, 320)
                    page.mouse.click(650, 500)
                    page.mouse.move(900, 320)
                    page.wait_for_timeout(250)
                    page.screenshot(path=str(reports / (route + "-preview.png")))
                    page.mouse.click(900, 320)
                    page.keyboard.press("Enter")
                    page.mouse.click(1000, 650)
                    page.screenshot(path=str(reports / (route + "-committed.png")))
                    page.mouse.dblclick(650, 500)
                    page.wait_for_timeout(250)
                    page.screenshot(path=str(reports / (route + "-double-click.png")))
                    observations.append({
                        "route": route,
                        "text_editor_visible_after_double_click": page.locator("textarea:visible").count(),
                        "controls": page.locator("body").inner_text(),
                    })
                    if route != "line":
                        page.keyboard.press("Escape")
                        page.mouse.click(1000, 650)
                        page.keyboard.down("Control")
                        try:
                            page.mouse.dblclick(650, 500)
                        finally:
                            page.keyboard.up("Control")
                        page.wait_for_timeout(250)
                        page.screenshot(path=str(reports / (route + "-ctrl-double-click.png")))
                        observations.append({
                            "route": route,
                            "gesture": "Control + double click",
                            "text_editor_visible": page.locator("textarea:visible").count(),
                            "controls": page.locator("body").inner_text(),
                        })
                finally:
                    context.close()
        finally:
            browser.close()
    (reports / "observations.json").write_text(json.dumps(observations, indent=2) + "\n")


if __name__ == "__main__":
    main()
