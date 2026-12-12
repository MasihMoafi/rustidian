"""Capture actual reference gestures in a disposable browser context."""
import json
import math
from pathlib import Path

from playwright.sync_api import sync_playwright


def fresh_board(context):
    page = context.new_page()
    page.goto("https://excalidraw.com", wait_until="domcontentloaded")
    page.get_by_role("button", name="Arrow", exact=True).wait_for()
    page.get_by_text("100%", exact=True).first.wait_for(timeout=8000)
    return page


def capture_tools(browser, reports):
    """Observe optional controls on the live site before relying on source names."""
    complex_cases = ("multi-bar", "multi-line", "multi-radar", "negative", "sequence",
                     "branches", "pie", "overlap", "divider", "polygon", "mixed-layout")
    for task in (*complex_cases, "layout", "text", "sticky", "find", "stats", "shapes", "pen", "export", "bucket", "recognize", "lasso", "table", "mermaid"):
        context = browser.new_context(viewport={"width": 1440, "height": 960}, device_scale_factor=1)
        try:
            page = fresh_board(context)
            press = page.keyboard.press

            def save(case):
                page.wait_for_timeout(900)
                path = reports / ("tools-" + case)
                page.screenshot(path=str(path.with_suffix(".png")))
                data = page.evaluate("""() => ({
                  text: document.body.innerText,
                  controls: [...document.querySelectorAll('button, input, [role=menuitem]')]
                    .filter(e => e.getBoundingClientRect().width)
                    .map(e => e.title || e.ariaLabel || e.placeholder || e.innerText),
                  elements: JSON.parse(localStorage.getItem('excalidraw') || '[]')
                    .filter(e => !e.isDeleted),
                })""")
                path.with_suffix(".json").write_text(json.dumps(data, indent=2))

            def drag(x, y, x2, y2):
                page.mouse.move(x, y)
                page.mouse.down()
                page.mouse.move(x2, y2, steps=20)
                page.mouse.up()

            if task in ("overlap", "divider"):
                press("r")
                drag(360, 240, 680, 480)
                if task == "overlap":
                    press("r")
                    drag(540, 300, 840, 540)
                else:
                    press("l")
                    drag(520, 195, 520, 525)
                press("b")
                save(task+"-before")
                page.mouse.click(440, 350)
                save(task+"-left")
                page.mouse.click(605, 375)
                save(task+"-middle")
                press("Control+z")
                save(task+"-undo")
            elif task == "polygon":
                press("l")
                for pt in [(385,245),(680,245),(670,440),(390,430)]:
                    page.mouse.click(*pt)
                    page.wait_for_timeout(300)
                press("Enter")
                press("v")
                press("Control+a")
                save("polygon-line")
                for action in ("convert", "break"):
                    press("Control+/")
                    page.wait_for_timeout(400)
                    page.keyboard.type(action+" polygon" if action=="break" else "convert to polygon")
                    save("polygon-"+action+"-palette")
                    press("Enter")
                    save("polygon-"+action)
                press("Control+z")
                save("polygon-undo")
            elif task == "mixed-layout":
                for box in [(334,190,554,360),(450,320,660,420),(540,370,840,560)]:
                    press("r")
                    drag(*box)
                press("Control+a")
                save("packed")
                press("Alt+h")
                save("packed-horizontal")
                press("Control+z")
                press("Control+a")
                press("Alt+v")
                save("packed-vertical")
            elif task == "layout":
                # Different widths and heights distinguish equal center spacing
                # from equal whitespace. Start every action from the same scene.
                for box in [(334,190,444,270), (522,361,582,411), (822,530,952,630)]:
                    press("r")
                    drag(*box)
                press("Control+a")
                save("layout-start")
                for name in ("Align left", "Center horizontally", "Align right", "Align top",
                             "Center vertically", "Align bottom", "Distribute horizontally",
                             "Distribute vertically"):
                    button = page.locator(f'button[title^="{name}"], button[aria-label^="{name}"]').first
                    button.click(timeout=4000)
                    save("layout-" + name.lower().replace(" ", "-"))
                    press("Control+z")
                    page.wait_for_timeout(350)
                    press("Control+a")
                save("layout-undo")
                save("keys-start")
                for shortcut in ("Control+Shift+ArrowLeft", "Control+Shift+ArrowRight",
                                 "Control+Shift+ArrowUp", "Control+Shift+ArrowDown",
                                 "Alt+h", "Alt+v"):
                    press(shortcut)
                    tag = shortcut.lower().replace("control", "ctrl").replace("arrow", "").replace("+", "-")
                    save("keys-" + tag)
                    press("Control+z")
                    page.wait_for_timeout(350)
                    press("Control+a")
                save("keys-undo")
            elif task in ("table","multi-bar","multi-line","multi-radar","negative"):
                context.grant_permissions(["clipboard-read", "clipboard-write"])
                page.mouse.move(530, 320)
                source = "Week\tVisits\nMon\t3\nTue\t6\nWed\t4"
                if task.startswith("multi-"):
                    source = "Week\tEast\tWest\nMon\t3\t4\nTue\t6\t2\nWed\t4\t5\nThu\t2\t6"
                if task=="negative":
                    source = "Day\tDelta\nMon\t-3\nTue\t6\nWed\t0"
                page.evaluate("s => navigator.clipboard.writeText(s)", source)
                press("Control+v")
                save("table" if task == "table" else task+"-paste")
                chart = {"multi-line":"Line", "multi-radar":"Radar"}.get(task,"Bar") + " chart"
                option = page.get_by_text(chart,exact=True)
                if option.count():
                    option.first.click()
                    save("chart" if task == "table" else task)
            elif task in ("mermaid", "sequence", "branches", "pie"):
                press("Control+/")
                page.wait_for_timeout(450)
                page.keyboard.type("mermaid")
                page.wait_for_timeout(350)
                press("Enter")
                save("mermaid" if task=="mermaid" else task+"-dialog")
                editor = page.locator('textarea:visible, .cm-content:visible, [contenteditable="true"]:visible')
                if editor.count():
                    editor.first.click()
                    press("Control+a")
                    source = {
                        "mermaid": "flowchart LR\nA[Draft] --> B{Ready}\nB --> C[Send]",
                        "sequence": "sequenceDiagram\nAlice->>Bob: Hello\nBob-->>Alice: Good morning",
                        "branches": "flowchart TD\nA([Begin]) --> B{Ready?}\nB -->|Yes| C[Send]\nB -->|No| D[Edit]\nD --> B",
                        "pie": 'pie title Visits\n"Mon" : 3\n"Tue" : 6\n"Wed" : 4',
                    }[task]
                    page.keyboard.insert_text(source)
                    save("flow-source" if task=="mermaid" else task+"-source")
                    button = page.get_by_role("button", name="Insert", exact=True)
                    if button.count() and button.first.is_enabled():
                        button.first.click()
                    else:
                        press("Control+Enter")
                    save("flow-inserted" if task=="mermaid" else task+"-inserted")
            elif task == "bucket":
                press("r")
                drag(420, 260, 640, 380)
                press("b")
                save("bucket")
                page.mouse.click(530, 320)
                save("filled")
                press("Control+z")
                save("fill-undo")
            elif task == "recognize":
                press("Shift+x")
                save("recognize")
                page.mouse.move(420, 260)
                page.mouse.down()
                for x,y in [(640,262),(639,380),(418,378),(420,262)]:
                    page.mouse.move(x, y, steps=12)
                page.mouse.up()
                save("recognized")
            elif task == "lasso":
                press("r")
                drag(420, 260, 640, 380)
                press("o")
                drag(760, 260, 920, 420)
                press("Control+/")
                page.wait_for_timeout(450)
                page.keyboard.type("lasso")
                page.wait_for_timeout(350)
                press("Enter")
                save("lasso")
                page.mouse.move(375, 225)
                page.mouse.down()
                for x,y in [(700,210),(680,425),(390,430),(375,225)]:
                    page.mouse.move(x, y, steps=12)
                save("lasso-preview")
                page.mouse.up()
                save("lasso-selected")
            elif task == "sticky":
                press("n")
                page.mouse.click(530, 320)
                save("note")
                if page.locator("textarea:visible").count():
                    page.keyboard.type("Project plan")
                    press("Escape")
                save("note-edited")
            elif task == "pen":
                press("p")
                save("pen")
                page.mouse.move(420, 260)
                page.mouse.down()
                for x,y in [(640,260),(640,400),(420,400),(420,260)]:
                    page.mouse.move(x,y,steps=12)
                page.mouse.up()
                press("v")
                press("Control+a")
                save("pen-loop")
                page.mouse.click(500, 260, button="right")
                save("pen-menu")
            elif task == "text":
                page.mouse.dblclick(530, 320)
                page.locator("textarea:visible").wait_for()
                page.keyboard.type("Narrow III wide WWW")
                press("Escape")
                save("text")
                press("Control+Shift+.")
                save("larger")
                press("Control+Shift+,")
                save("smaller")
                press("Alt+w")
                save("wrap")
                page.mouse.click(550, 320, button="right")
                save("text-menu")
            elif task == "find":
                for y in [260, 440]:
                    page.mouse.dblclick(530, y)
                    page.locator("textarea:visible").wait_for()
                    page.keyboard.type("Project " + str(y))
                    press("Escape")
                press("Control+f")
                page.wait_for_timeout(450)
                page.keyboard.type("project")
                save("find")
                press("Enter")
                save("find-next")
                press("Escape")
                press("Control+/")
                save("commands")
            else:
                press("r")
                drag(420,260,640,380)
                if task == "stats":
                    press("Alt+/")
                    save("stats")
                elif task == "export":
                    press("Control+Shift+e")
                    save("export")
                else:
                    page.mouse.click(530, 260, button="right")
                    save("shape-menu")
                    press("Escape")
                    page.mouse.click(920, 600, button="right")
                    save("blank-menu")
                    press("Escape")
                    press("Enter")
                    if page.locator("textarea:visible").count():
                        page.keyboard.type("Label")
                        press("Escape")
                    press("Control+Shift+.")
                    save("label-size")
        finally:
            context.close()


def capture_editing(browser, reports):
    """Use a fresh board for each sequence so preferences cannot leak between cases."""
    for name in ("keys", "text-tool", "handles", "lock", "tools", "shape-hit", "bind", "flow", "vertices", "eraser"):
        context = browser.new_context(viewport={"width": 1440, "height": 960}, device_scale_factor=1)
        try:
            page = fresh_board(context)
            press = page.keyboard.press
            click = page.mouse.click

            def drag(x, y, end_x, end_y):
                page.mouse.move(x, y)
                page.mouse.down()
                page.mouse.move(end_x, end_y, steps=10)
                page.mouse.up()

            def save(case):
                page.wait_for_timeout(850)
                prefix = reports / ("interaction-" + case)
                page.screenshot(path=str(prefix.with_suffix(".png")))
                data = page.evaluate("""() => {
                  const input = document.querySelector("textarea.excalidraw-wysiwyg");
                  return {
                    selection: input && [input.selectionStart, input.selectionEnd],
                    elements: JSON.parse(localStorage.getItem("excalidraw") || "[]")
                      .filter(e => !e.isDeleted),
                    hints: document.body.innerText
                  };
                }""")
                prefix.with_suffix(".json").write_text(json.dumps(data, indent=2))

            if name == "eraser":
                press("r")
                drag(420, 260, 640, 380)
                press("r")
                drag(740, 260, 960, 380)
                press("e")
                page.mouse.move(370, 320)
                page.mouse.down()
                page.mouse.move(690, 320, steps=20)
                save("erase-preview")
                page.keyboard.down("Alt")
                page.mouse.move(1020, 320, steps=20)
                page.mouse.up()
                page.keyboard.up("Alt")
                save("erase-spare")
                press("Control+z")
                save("erase-undo")
            elif name == "flow":
                press("r")
                drag(420, 260, 640, 380)
                page.keyboard.down("Control")
                press("ArrowRight")
                save("flow-preview")
                press("Escape")
                page.keyboard.up("Control")
                save("flow-cancel")
                press("Control+ArrowRight")
                save("flow-right")
                press("Control+ArrowDown")
                save("flow-down")
                press("Control+z")
                save("flow-undo")
                click(530, 260)
                page.keyboard.down("Control")
                press("ArrowDown")
                press("ArrowDown")
                page.keyboard.up("Control")
                save("flow-pair")
            elif name == "vertices":
                press("l")
                for x, y in ((420, 260), (580, 420), (780, 260)):
                    click(x, y)
                press("Enter")
                press("Enter")
                click(580, 420)
                save("point-selected")
                press("Control+d")
                save("point-copy")
                press("Delete")
                save("point-delete")
                page.keyboard.down("Alt")
                page.mouse.move(900, 520)
                save("point-preview")
                click(900, 520)
                page.keyboard.up("Alt")
                save("point-append")
                click(580, 420)
                page.keyboard.down("Shift")
                click(780, 260)
                page.keyboard.up("Shift")
                save("point-multiple")
                drag(580, 420, 620, 480)
                save("point-move-both")
                press("Control+d")
                save("point-copy-both")
                press("Delete")
                save("point-delete-both")
            elif name == "handles":
                press("a")
                drag(420, 260, 730, 420)
                press("Enter")
                page.locator("textarea:visible").wait_for()
                page.keyboard.type("Route")
                press("Control+Enter")
                save("arrow-label")
                press("Control+Enter")
                save("arrow-points")
                drag(575, 340, 575, 440)
                save("arrow-bend")
            elif name == "lock":
                press("r")
                press("q")
                drag(420, 260, 640, 380)
                save("locked")
                drag(740, 410, 940, 530)
                press("q")
                save("unlocked")
            elif name == "tools":
                press("r")
                click(530, 320)
                save("click-rect")
                press("a")
                press("a")
                save("arrow-twice")
                press("a")
                save("arrow-thrice")
                press("v")
                press("l")
                click(420, 260)
                click(620, 420)
                page.mouse.move(820, 260)
                press("Escape")
                save("escape-line")
            elif name == "shape-hit":
                press("o")
                drag(420, 260, 640, 380)
                click(900, 600)
                click(424, 264)
                save("ellipse-corner")
                click(530, 320)
                save("ellipse-inside")
                click(530, 260)
                save("ellipse-edge")
            else:
                press("r")
                drag(420, 260, 640, 380)
                if name == "keys":
                    press("Enter")
                    page.locator("textarea:visible").wait_for()
                    page.keyboard.type("Draft")
                    press("Escape")
                    save("enter-label")
                    press("Enter")
                    save("enter-selection")
                    page.keyboard.type("Next")
                    press("Control+Enter")
                    save("enter-replace")
                elif name == "text-tool":
                    press("t")
                    save("text-active")
                    click(530, 320)
                    page.keyboard.type("Center")
                    press("Escape")
                    save("text-center")
                    press("t")
                    click(530, 320)
                    page.locator("textarea:visible").wait_for()
                    save("text-caret")
                    page.keyboard.type("Changed")
                    press("Escape")
                    save("text-edit")
                else:
                    press("r")
                    drag(840, 260, 1040, 380)
                    press("a")
                    drag(530, 320, 940, 320)
                    save("center-arrow")
                    drag(530, 260, 530, 420)
                    save("center-moved")
        finally:
            context.close()


def capture_interactions(browser, reports):
    # Mirror drawing_checks in gui_smoke.py at unit scale, in canvas coordinates.
    for journey in ("pen", "label", "connector", "vertices", "alt", "mid-alt", "ctrl-alt"):
        context = browser.new_context(viewport={"width": 1440, "height": 960}, device_scale_factor=1)
        try:
            page = fresh_board(context)
            if journey in ("connector", "vertices"):
                page.keyboard.press("a")
                page.get_by_test_id("sharp-arrow").locator("..").click()
                for x, y in ((420, 260), (620, 405), (850, 260)):
                    page.mouse.click(x, y)
                page.keyboard.press("Enter")
                page.mouse.click(960, 650)
                if journey == "connector":
                    page.mouse.dblclick(620, 405)
                    page.locator("textarea:visible").wait_for()
                    page.keyboard.type("Connector label")
                    page.mouse.click(960, 650)
                    page.screenshot(path=str(reports / "reference-arrow-label-center.png"))
                else:
                    page.keyboard.down("Control")
                    page.mouse.dblclick(620, 405)
                    page.keyboard.up("Control")
                    cursors = {}
                    for x, y in ((420, 260), (520, 332), (620, 405), (850, 260), (960, 650)):
                        page.mouse.move(x, y)
                        page.wait_for_timeout(150)
                        cursors[f"{x},{y}"] = page.evaluate(
                            "([x,y]) => getComputedStyle(document.elementFromPoint(x,y)).cursor", [x, y])
                    (reports / "reference-cursors.json").write_text(json.dumps(cursors, indent=2))
                    page.mouse.move(620, 405)
                    page.screenshot(path=str(reports / "reference-edit-arrow-ctrl.png"))
                    page.mouse.down()
                    page.mouse.move(650, 445, steps=8)
                    page.mouse.up()
            elif journey.endswith("alt"):
                page.keyboard.press("r")
                page.mouse.move(420, 260)
                page.mouse.down()
                page.mouse.move(620, 405, steps=8)
                page.mouse.up()
                page.mouse.move(520, 332)
                page.mouse.down()
                modifiers = ["Control", "Alt"] if journey == "ctrl-alt" else ["Alt"]
                for step in range(1, 9):
                    if step == (4 if journey == "mid-alt" else 1):
                        for key in modifiers:
                            page.keyboard.down(key)
                    if step == 7 and journey == "mid-alt":
                        page.keyboard.up("Alt")
                    page.mouse.move(520 + 10 * step, round(332 + 7.5 * step))
                    page.wait_for_timeout(100)
                page.mouse.up()
                for key in reversed(modifiers):
                    page.keyboard.up(key)
                page.screenshot(path=str(reports / f"reference-{journey}.png"))
            elif journey == "pen":
                page.keyboard.press("p")
                for row, mode in ((380, "Constant"), (490, "Variable")):
                    page.locator(f'label[title="{mode}"]:has(input[name="strokeOptions.variability"])').click()
                    page.mouse.move(420, row)
                    page.mouse.down()
                    for step in range(1, 81):
                        page.mouse.move(420 + step * 4, round(row + math.sin(step / 10) * 35))
                        page.wait_for_timeout(16)
                    page.mouse.up()
                page.mouse.click(800, 550)
                page.wait_for_function("JSON.parse(localStorage.getItem('excalidraw') || '[]').length === 3")
                page.screenshot(path=str(reports / "reference-continuous-pen.png"))
            else:
                page.keyboard.press("r")
                page.mouse.move(420, 260)
                page.mouse.down()
                page.mouse.move(660, 400, steps=8)
                page.mouse.up()
                page.mouse.dblclick(540, 330)
                editor = page.locator("textarea:visible")
                editor.wait_for()
                page.keyboard.type("Original label")
                page.mouse.click(960, 650)
                editor.wait_for(state="hidden")
                page.screenshot(path=str(reports / "reference-label-dismissed.png"))
                page.mouse.dblclick(540, 330)
                editor.wait_for()
                selection = editor.evaluate("e => [e.selectionStart, e.selectionEnd, e.value]")
                page.screenshot(path=str(reports / "reference-label-selected.png"))
                assert selection == [0, len("Original label"), "Original label"], selection
                page.keyboard.type("Replaced label")
                page.keyboard.press("Control+Enter")
                editor.wait_for(state="hidden")
                page.screenshot(path=str(reports / "reference-double-click-label.png"))
                page.keyboard.press("Control+z")
                for name, x, y in (("object", 540, 330), ("canvas", 900, 600)):
                    page.mouse.click(x, y, button="right")
                    page.wait_for_timeout(200)
                    page.screenshot(path=str(reports / f"reference-{name}-context.png"))
                    page.keyboard.press("Escape")
            page.wait_for_timeout(700)
            scene = page.evaluate("JSON.parse(localStorage.getItem('excalidraw') || '[]')")
            (reports / f"reference-{journey}.json").write_text(json.dumps(scene, indent=2))
        except Exception:
            failed = context.pages[-1]
            failed.screenshot(path=str(reports / "failed-board.png"))
            print(failed.locator("body").inner_text()[:1500])
            raise
        finally:
            context.close()


def capture_constraints(browser, reports):
    cases = json.loads((Path(__file__).parent / "fixtures/excalidraw-constraints.json").read_text())
    observed = []
    for case in cases:
        context = browser.new_context(viewport={"width": 1440, "height": 960}, device_scale_factor=1)
        try:
            page = fresh_board(context)
            page.keyboard.press(case["key"])
            page.mouse.move(*case["start"])
            for modifier in case["modifiers"]:
                page.keyboard.down(modifier)
            page.mouse.down()
            page.mouse.move(*case["end"], steps=8)
            page.wait_for_timeout(120)
            page.mouse.up()
            for modifier in reversed(case["modifiers"]):
                page.keyboard.up(modifier)
            page.wait_for_function("JSON.parse(localStorage.getItem('excalidraw') || '[]').length === 1")
            element = page.evaluate("JSON.parse(localStorage.getItem('excalidraw'))[0]")
            assert element["type"] == case["tool"], element
            x, y = case["start"]
            box = [element["x"] - x, element["y"] - y, element["width"], element["height"]]
            observed.append({"case": case, "box": box, "element": element})
            page.screenshot(path=str(reports / f"reference-constraint-{case['tool']}.png"))
        except Exception:
            failed = context.pages[-1]
            failed.screenshot(path=str(reports / "failed-board.png"))
            print(failed.locator("body").inner_text()[:1500])
            raise
        finally:
            context.close()
    (reports / "reference-constraints.json").write_text(json.dumps(observed, indent=2))
    return observed



def capture_canvas_options(browser, reports):
    for option in ("default", "Arrow binding", "Snap to midpoints"):
        context = browser.new_context(viewport={"width": 1440, "height": 960}, device_scale_factor=1)
        try:
            page = fresh_board(context)
            page.keyboard.press("r")
            page.mouse.move(420, 260)
            page.mouse.down()
            page.mouse.move(640, 380, steps=8)
            page.mouse.up()
            page.mouse.click(960, 650)
            if option != "default":
                page.mouse.click(900, 600, button="right")
                page.get_by_text(option, exact=True).first.click()
            page.keyboard.press("a")
            page.get_by_test_id("sharp-arrow").locator("..").click()
            page.mouse.move(850, 330)
            page.mouse.down()
            page.mouse.move(644, 326, steps=12)
            page.mouse.up()
            page.wait_for_timeout(1000)
            name = option.lower().replace(" ", "-")
            scene = page.evaluate("JSON.parse(localStorage.getItem('excalidraw') || '[]')")
            (reports / f"reference-{name}.json").write_text(json.dumps(scene, indent=2))
            page.screenshot(path=str(reports / f"reference-{name}.png"))
            if option == "default":
                page.mouse.click(900, 600, button="right")
                page.get_by_text("Minimap", exact=True).first.click()
                page.wait_for_timeout(500)
                page.screenshot(path=str(reports / "reference-minimap.png"))
        finally:
            context.close()


def capture_diagram(browser, reports):
    context = browser.new_context(viewport={"width": 1440, "height": 960}, device_scale_factor=1)
    # Use the app's download fallback instead of Chromium's native save dialog.
    context.add_init_script("delete window.showSaveFilePicker; delete window.showOpenFilePicker;")
    try:
        page = fresh_board(context)

        def record(name):
            page.wait_for_timeout(900)
            page.screenshot(path=str(reports / f"reference-{name}.png"))
            scene = page.evaluate("JSON.parse(localStorage.getItem('excalidraw') || '[]')")
            (reports / f"reference-{name}.json").write_text(json.dumps(scene, indent=2))
            return [element for element in scene if not element.get("isDeleted")]

        def drag(start, end):
            page.mouse.move(*start)
            page.mouse.down()
            page.mouse.move(*end, steps=8)
            page.mouse.up()

        page.keyboard.press("r")
        drag((420, 260), (640, 380))
        page.mouse.dblclick(530, 320)
        page.locator("textarea:visible").wait_for()
        page.keyboard.type("Vault API")
        page.keyboard.press("Escape")
        page.get_by_test_id("font-family-normal").click()
        page.mouse.dblclick(530, 320)
        page.locator("textarea:visible").wait_for()
        page.keyboard.type("Vault files and plugins")
        page.keyboard.press("Escape")
        label = record("font-normal")
        assert label[1]["originalText"] == "Vault files and plugins", label
        page.keyboard.press("Control+z")
        undone = record("font-undo")
        assert undone[1]["originalText"] == "Vault API", undone
        page.mouse.click(530, 320, button="right")
        page.get_by_text("Add to library", exact=True).first.click()
        record("library-add")
        page.mouse.click(960, 650)
        page.keyboard.press("a")
        page.get_by_test_id("round-arrow").locator("..").click()
        for x, y in ((520, 332), (520, 470), (790, 620)):
            page.mouse.click(x, y)
        page.keyboard.press("Enter")
        page.mouse.click(960, 650)
        original = record("bound")
        drag((530, 320), (610, 380))
        moved = record("bound-moved")
        page.keyboard.press("Control+z")
        restored = record("bound-undo")
        page.reload(wait_until="domcontentloaded")
        page.get_by_role("button", name="Arrow", exact=True).wait_for()
        reopened = record("bound-reopened")
        assert len(original) == len(moved) == len(restored) == len(reopened) == 3
        assert moved[0]["x"] != original[0]["x"]
        assert original[0]["x"] == restored[0]["x"] == reopened[0]["x"]
        page.mouse.click(1406, 34)
        record("library-reopened")
        page.mouse.click(1410, 102)
        with page.expect_download() as save:
            page.get_by_test_id("lib-dropdown--export").click()
        exported = reports / "reference.excalidrawlib"
        save.value.save_as(exported)
        items = json.loads(exported.read_text())["libraryItems"]
        assert len(items) == 1
        box, text = items[0]["elements"]
        assert text["originalText"] == "Vault API" and text["containerId"] == box["id"]
        assert any(bound["id"] == text["id"] for bound in box["boundElements"])
    except Exception:
        context.pages[-1].screenshot(path=str(reports / "failed-diagram.png"))
        raise
    finally:
        context.close()


def main():
    reports = Path("reports/drawing-reference")
    reports.mkdir(parents=True, exist_ok=True)
    observations = []
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        try:
            capture_tools(browser, reports)
            capture_editing(browser, reports)
            observations.extend(capture_constraints(browser, reports))
            capture_interactions(browser, reports)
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
                    page.mouse.click(420, 260)
                    page.mouse.click(620, 405)
                    page.mouse.move(850, 260)
                    page.wait_for_timeout(250)
                    page.screenshot(path=str(reports / (route + "-preview.png")))
                    page.mouse.click(850, 260)
                    page.keyboard.press("Enter")
                    page.mouse.click(960, 650)
                    page.screenshot(path=str(reports / (route + "-committed.png")))
                    page.mouse.dblclick(620, 405)
                    page.wait_for_timeout(250)
                    page.screenshot(path=str(reports / (route + "-double-click.png")))
                    observations.append({
                        "route": route,
                        "text_editor_visible_after_double_click": page.locator("textarea:visible").count(),
                        "controls": page.locator("body").inner_text(),
                    })
                    if route != "line":
                        page.keyboard.press("Escape")
                        page.mouse.click(960, 650)
                        page.keyboard.down("Control")
                        try:
                            page.mouse.dblclick(620, 405)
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
            capture_diagram(browser, reports)
            capture_canvas_options(browser, reports)
        finally:
            browser.close()
    (reports / "observations.json").write_text(json.dumps(observations, indent=2) + "\n")


if __name__ == "__main__":
    main()
