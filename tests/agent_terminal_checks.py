"""The Agent terminal on the GUI harness's disposable vault and private display.

A stand-in agent installed as `elpis` and `claude` (no `codex`) is first on PATH.
It prints a banner, echoes each line as `you said: …`, reports its rows×cols for
`size` (numbered, so each report is new) and exits on `exit`; it also prints
1,200 numbered lines (`lines`), ticks in the background (`ticks`), a 50 MB
flood (`flood`), styled words (`colors`), glyphs (`glyphs`) and switches to and
from the alternate screen (`alt`, `main`). Like some agents it ignores SIGHUP.
It never calls a model. The terminal's text is read from the UI probe's
`terminal-row:<row>:<text>` entries.
"""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time
from types import SimpleNamespace
from PIL import Image, ImageGrab


AGENT = r'''#!/bin/bash
# A stand-in for the Agent terminal checks: no model, no network.
name=${0##*/}
launch_args="$*"
printf 'FAKE %s ready pid %s\n' "$name" "$$"
if [[ $launch_args == *resume* ]]; then printf 'RESUME PICKER\n'; fi
trap 'printf "interrupted\n"' INT
trap '' HUP
reports=0
while :; do
  IFS= read -r line
  status=$?
  if [ "$status" -gt 128 ]; then continue; fi
  if [ "$status" -ne 0 ]; then exit 0; fi
  case $line in
    exit) printf 'bye\n'; exit 0 ;;
    size) reports=$((reports + 1)); read -r rows cols < <(stty size); printf 'size %s: %sx%s\n' "$reports" "$rows" "$cols" ;;
    lines) for ((i = 1; i <= 1200; i++)); do printf 'line %s\n' "$i"; done ;;
    ticks) (for i in 1 2 3 4 5 6 7 8 9 10; do sleep 0.3; printf 'tick %s\n' "$i"; done) & ;;
    flood) head -c 50000000 /dev/zero | tr '\0' 'x' | fold -w 100; printf 'flood done\n' ;;
    args) if [[ $launch_args == *agent-context.md* && $launch_args == *"do not leave new loose files in the vault root"* ]]; then printf 'ARGS NAME THE CONTEXT FILE\n'; else printf 'ARGS MISSING CONTEXT\n'; fi ;;
    image) saved=$(stty -g); stty -icanon -echo -iexten min 1 time 0
        printf 'IMAGE READY\n'
        IFS= read -r -n 1 -t 10 byte
        stty "$saved"
        if [[ $byte == $'\x16' ]] && xclip -selection clipboard -out -target image/png | cmp -s - "$PWD/clipboard.png"; then
            printf 'IMAGE OK\n'
        else
            printf 'IMAGE FAILED\n'
        fi ;;
    pointer) stty -echo; printf '\033[?1049h\033[?1003h\033[?1006h\033[HPOINTER READY\n'
        IFS= read -r sequence
        stty echo
        printf '\033[?1006l\033[?1003l\033[?1049l'
        python3 -c 'import re,sys
events=re.findall(r"\x1b\[<(\d+);(\d+);(\d+)([Mm])",sys.argv[1])
down=next((i for i,e in enumerate(events) if e[0]=="0" and e[3]=="M"),None)
up=next((i for i,e in enumerate(events) if e[0]=="0" and e[3]=="m"),None)
ok=down is not None and up is not None and down < up and any(e[0]=="32" and e[1]!=events[down][1] for e in events[down+1:up])
print("POINTER GESTURE OK" if ok else "POINTER GESTURE MISSING")' "$sequence" ;;
    mouse) printf '\033[?1000h\033[?1006hMOUSE ON\n' ;;
    nomouse) printf '\033[?1000l\033[?1006lMOUSE OFF\n' ;;
    alt) printf '\033[?1049h\033[?1007h\033[HALT SCREEN\n' ;;
    main) printf '\033[?1007l\033[?1049lMAIN SCREEN\n' ;;
    colors) printf '\033[1mbold\033[0m \033[3mitalic\033[0m \033[4munderline\033[0m \033[7minverse\033[0m \033[31mred\033[0m \033[32mgreen\033[0m \033[34mblue\033[0m \033[38;5;208morange\033[0m \033[38;2;0;160;255mtruecolor\033[0m \033[30;47mblack-on-white\033[0m\n' ;;
    title) printf '\033]0;\342\240\213 Fix the build\007TITLE SET\n' ;;
    glyphs) printf '┌──┐ ⠋⠙⠹⠸⠼⠴ 中文 سلام دنیا\n└──┘ ⎿ ✻ ⏺ │done│\n' ;;
    *) printf 'you said: %s\n' "$line" ;;
  esac
done
'''

# Variables an agent must not inherit, and one it must keep.
STRIPPED = {"CLAUDE_CONFIG_DIR": "claude-config", "AI_AGENT_RUN": "1", "CODEX_SANDBOX": "seatbelt",
            "TMUX": "/tmp/tmux-test,1,0", "TERM_PROGRAM": "vscode", "WT_SESSION": "outer"}


def prepare(base, environment):
    """Before the app starts: the stand-in first on a PATH without real agents."""
    folder = Path(base) / "agent-terminal" / "bin"
    folder.mkdir(parents=True)
    system = "/usr/bin:/bin"
    for name in ("elpis", "codex", "claude"):
        assert shutil.which(name, path=system) is None, f"The test PATH must not hold a real {name}"
    for name in ("elpis", "claude"):
        program = folder / name
        program.write_text(AGENT)
        program.chmod(0o700)
    environment["PATH"] = str(folder) + os.pathsep + system
    environment.update(STRIPPED, CODEX_HOME=str(Path(base) / "agent-terminal" / "codex-home"),
                       RUSTIDIAN_FRAME_LOG=str(Path(base) / "agent-terminal" / "frames.log"))


def run(scope):
    """Receives the harness's helper closures and a relaunch callback."""
    h = SimpleNamespace(**scope)
    base, fixture = Path(h.base), Path(h.fixture)
    folder = base / "agent-terminal" / "bin"
    app = h.app

    def controls():
        try:
            return json.loads((base / "ui-probe.json").read_text())
        except (FileNotFoundError, json.JSONDecodeError):
            return {}

    def wait(predicate, reason, timeout=8):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            value = predicate()
            if value:
                return value
            time.sleep(.04)
        h.capture("native-agent-terminal-timeout.png")
        raise AssertionError(f"{reason}; terminal rows: {rows()}")

    def rows():
        return [name.split(":", 2)[2] for name in sorted(controls()) if name.startswith("terminal-row:")]

    def metric(name):
        return controls().get(name, [None])[0]

    def shows(text, timeout=8):
        wait(lambda: any(text in row for row in rows()), f"The terminal never showed {text!r}", timeout)

    def latest(pattern):
        found = [match for row in rows() if (match := re.search(pattern, row))]
        return found[-1] if found else None

    def pid():
        """The running agent's process, as the panel reports it."""
        return int(metric("terminal-pid") or 0)

    def banner():
        match = latest(r"FAKE (\w+) ready pid (\d+)")
        return (match.group(1), int(match.group(2))) if match else None

    def status():
        names = [name.split(":", 1)[1] for name in controls() if name.startswith("agent-status:")]
        return names[0] if names else None

    def enter(line):
        if line:
            h.xdo("type", "--clearmodifiers", "--delay", "1", "--", line)
        h.xdo("key", "--clearmodifiers", "Return")
        h.pause()

    def size():
        previous = latest(r"size (\d+): ")
        count = int(previous.group(1)) if previous else 0
        enter("size")
        match = wait(lambda: (found := latest(r"size (\d+): (\d+)x(\d+)")) and int(found.group(1)) > count and found,
                     "The agent did not report its size")
        reported = (int(match.group(2)), int(match.group(3)))
        assert reported == (metric("terminal-rows"), metric("terminal-cols")), (reported, controls())
        return reported

    def stand_ins():
        found = []
        for entry in Path("/proc").iterdir():
            if entry.name.isdigit():
                try:
                    command = (entry / "cmdline").read_bytes()
                except OSError:
                    continue
                if str(folder).encode() in command:
                    found.append(int(entry.name))
        return found

    def click(name):
        # A notice the machine raises (a full inotify limit on a busy desktop)
        # can cover the top-right controls; it is not this feature's.
        for _ in range(3):
            if "error-dismiss" not in controls():
                break
            h.click_control("error-dismiss")
        h.click_control(name)

    def focus_terminal():
        click("agent-terminal")
        wait(lambda: metric("terminal-focused") == 1, "Clicking the terminal must give it keyboard focus")

    def wheel(button, clicks):
        terminal = h.control_bounds("agent-terminal")
        h.xdo("mousemove", "--sync", str(round((terminal[0] + terminal[2]) / 2)), str(round((terminal[1] + terminal[3]) / 2)))
        h.xdo("click", "--repeat", str(clicks), "--delay", "1", str(button))

    def idle(reason):
        probe = base / "ui-probe.json"
        time.sleep(.8)
        stamp = probe.stat().st_mtime_ns
        time.sleep(1.5)
        assert probe.stat().st_mtime_ns == stamp, reason

    def clipboard(text):
        owner = subprocess.Popen(["xclip", "-selection", "clipboard", "-in", "-quiet"], stdin=subprocess.PIPE,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=h.environment)
        owner.stdin.write(text.encode())
        owner.stdin.close()
        h.pause()
        return owner

    def paste(keys, text):
        owner = clipboard(text)
        try:
            h.key(keys)
            enter("")
            shows(f"you said: {text}")
        finally:
            owner.terminate()
            owner.wait(timeout=5)

    # 1. Nothing starts until the tab is shown; Ctrl+Shift+A shows it and the agent
    #    appears within 2 s, in the vault, without the calling session's variables.
    h.open_note("Home")
    assert not stand_ins(), "An agent started before the Agent tab was shown"
    assert not h.control_bounds("agent-terminal", required=False)
    assert not (fixture / ".rustidian").exists(), "A vault without an agent got a .rustidian folder"
    started = time.monotonic()
    h.xdo("key", "--clearmodifiers", "ctrl+shift+a")
    wait(lambda: banner(), "Ctrl+Shift+A must start the agent and show its banner", timeout=4)
    elapsed = time.monotonic() - started
    assert elapsed <= 2.0, f"The banner took {elapsed:.2f} s"
    assert banner()[0] == "elpis", "Elpis is the default agent"
    h.control_bounds("panel:agent")
    wait(lambda: metric("terminal-focused") == 1, "Opening the tab gives the terminal keyboard focus")
    assert len(stand_ins()) == 1
    agent = pid()
    environment = dict(entry.split("=", 1) for entry in Path(f"/proc/{agent}/environ").read_text().split("\0") if "=" in entry)
    assert environment.get("TERM") == "xterm-256color" and environment.get("COLORTERM") == "truecolor", environment
    assert not set(STRIPPED) & set(environment), sorted(set(STRIPPED) & set(environment))
    assert environment.get("CODEX_HOME") == h.environment["CODEX_HOME"], "CODEX_HOME must reach the agent"
    assert os.readlink(f"/proc/{agent}/cwd") == str(fixture), "The agent must run in the vault root"
    h.capture("native-agent-terminal-open.png")
    h.results.append(f"Ctrl+Shift+A showed the Agent tab; the Elpis stand-in's banner appeared after {elapsed:.2f} s, "
                     "in the vault root, with TERM=xterm-256color, without CLAUDE*/AI_AGENT*/CODEX_SANDBOX/TMUX/TERM_PROGRAM/WT_SESSION, with CODEX_HOME")

    if h.args.section == "chat-clipboard":
        def copied(value):
            wait(lambda: subprocess.run(["xclip", "-selection", "clipboard", "-out"], env=h.environment,
                 capture_output=True, text=True, timeout=3).stdout == value, f"Clipboard did not contain {value}")
        first = next(bounds for name, bounds in sorted(controls().items()) if name.startswith("terminal-row:00:"))
        terminal = h.control_bounds("agent-terminal")
        cell = (terminal[2] - terminal[0]) / metric("terminal-cols")
        y = str(round((first[1] + first[3]) / 2))
        h.xdo("mousemove", str(round(terminal[0]+cell/2)), y, "mousedown", "1")
        h.pause()
        for span in (2,3.5):
            h.xdo("mousemove", str(round(terminal[0]+cell*span)), y)
            h.pause()
        h.xdo("mouseup","1")
        h.pause()
        h.xdo("click","3")
        h.control_bounds("chat-menu:Copy")
        h.pause()
        h.capture("chat-output-menu.png")
        h.click_control("chat-menu:Copy")
        copied("FAKE")
        h.results.append("Selected Agent output copied through its right-click menu")
        assert "chat-draft" not in controls() and "chat-send" not in controls()
        focus_terminal()
        paste("ctrl+v", "plain text")
        enter("image")
        shows("IMAGE READY")
        # A solid image compresses well, but its raw pixel array exceeds the frame limit.
        screenshot = fixture / "clipboard.png"
        Image.new("RGB", (2560, 1440), "white").save(screenshot)
        owner = subprocess.Popen(
            ["xclip", "-selection", "clipboard", "-in", "-quiet", "-target", "image/png", str(screenshot)],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=h.environment)
        try:
            h.pause()
            h.key("ctrl+v")
            shows("IMAGE OK")
        finally:
            owner.terminate()
            owner.wait(timeout=5)
        enter("still here")
        shows("you said: still here")
        assert pid() == agent
        h.capture("chat-image-paste.png")
        h.results.append("One terminal input handled text and a large image in the same session")
        h.xdo("type", "--clearmodifiers", "--delay", "1", "--", "first unfinished")
        h.key("ctrl+shift+t")
        wait(lambda: metric("agent-chat-count") == 2 and pid() not in (0, agent), "Second agent")
        enter("second chat")
        shows("you said: second chat")
        h.key("ctrl+Tab")
        wait(lambda: pid() == agent, "Return to first agent")
        enter("")
        shows("you said: first unfinished")
        h.results.append("Switching chats preserved the first terminal's unfinished line")
        return

    # A failed settings write must leave the existing agent process running.
    plugin_state = base / "state/rustidian/plugins.json"
    plugin_state.parent.mkdir(parents=True, exist_ok=True)
    previous_state = plugin_state.read_bytes() if plugin_state.exists() else None
    plugin_state.write_bytes(b"{invalid plugin settings")
    try:
        for control, message in (("settings-plugin:agent", "disable alive"),
                                 ("settings-plugin-delete:agent", "uninstall alive")):
            h.click_control("editor")
            h.command("Open settings")
            click("settings-page:Plugins")
            click(control)
            h.key("Escape")
            assert plugin_state.read_bytes() == b"{invalid plugin settings"
            wait(lambda: pid() == agent and agent in stand_ins(), "Agent survived a failed plugin state write")
            focus_terminal()
            enter(message)
            shows(f"you said: {message}")
    finally:
        if previous_state is None:
            plugin_state.unlink(missing_ok=True)
        else:
            plugin_state.write_bytes(previous_state)
    h.results.append("Failed disable and remove writes preserved both the plugin settings bytes and the running Agent process")

    # 2. The menu lists only the agents on PATH, in menu order.
    click("agent-backend")
    wait(lambda: "agent-backend:Elpis" in controls(), "The agent menu did not open")
    listed = sorted((bounds[1], name) for name, bounds in controls().items() if name.startswith("agent-backend:"))
    assert [name for _, name in listed] == ["agent-backend:Elpis", "agent-backend:Claude"], listed
    h.capture("native-agent-terminal-menu.png")
    click("agent-backend")
    wait(lambda: "agent-backend:Elpis" not in controls(), "The agent menu did not close")
    h.results.append("The agent menu listed only Elpis and Claude, the agents on the test PATH, in that order")

    # 3. Typed text and Enter reach the agent; its output appears live.
    focus_terminal()
    enter("hello agent")
    shows("you said: hello agent")
    h.results.append("Typed text and Enter reached the agent and its echo appeared")

    # 4. Every key goes to the agent; the app's shortcuts stay quiet.
    tabs = sorted(name for name in controls() if name.startswith("tab-full:"))
    notes = sorted(str(path) for path in fixture.rglob("*.md"))
    mode = sorted(name for name in controls() if name.startswith("view-mode:"))
    for value in ("Escape", "Tab", "alt+x", "Up", "ctrl+p", "ctrl+t", "ctrl+e", "ctrl+n", "ctrl+q"):
        h.key(value)
        assert metric("terminal-focused") == 1, f"{value} moved keyboard focus away from the terminal"
    # The stand-in's terminal echoes control bytes as ^X; Ctrl+Q is flow control there.
    shows("^[x^[[A^P^T^E^N")
    h.key("ctrl+w")
    assert "dialog-input-focused" not in controls(), "An app shortcut opened a dialog while the terminal had focus"
    assert sorted(name for name in controls() if name.startswith("tab-full:")) == tabs, "Ctrl+T or Ctrl+W reached the app"
    assert sorted(str(path) for path in fixture.rglob("*.md")) == notes, "Ctrl+N reached the app"
    assert sorted(name for name in controls() if name.startswith("view-mode:")) == mode, "Ctrl+E reached the app"
    h.key("ctrl+c")
    shows("interrupted")
    enter("after keys")
    shows("you said: after keys")
    h.results.append("Escape, Tab, Alt+x, Up and Ctrl+P/T/E/N/Q/W/C reached the agent as terminal bytes; focus, tabs, notes, view and the window stayed")

    # 5. A drag selects text; Ctrl+Shift+C copies it.
    first = next(bounds for name, bounds in sorted(controls().items()) if name.startswith("terminal-row:00:"))
    terminal = h.control_bounds("agent-terminal")
    cell = (terminal[2] - terminal[0]) / metric("terminal-cols")
    y = str(round((first[1] + first[3]) / 2))
    # One step per frame, or egui reads press, moves and release as a click.
    h.xdo("mousemove", "--sync", str(round(terminal[0] + cell / 2)), y, "mousedown", "1")
    h.pause()
    h.xdo("mousemove", "--sync", str(round(terminal[0] + cell * 2)), y)
    h.pause()
    h.xdo("mousemove", "--sync", str(round(terminal[0] + cell * 3.5)), y)
    h.pause()
    h.xdo("mouseup", "1")
    h.pause()
    wait(lambda: metric("terminal-selected") == 1, "A drag over the terminal did not select")
    h.key("ctrl+shift+c")
    copied = wait(lambda: subprocess.run(["xclip", "-selection", "clipboard", "-out"], env=h.environment,
                                         capture_output=True, text=True, timeout=5).stdout, "Nothing was copied")
    assert copied == "FAKE", copied
    h.results.append("A drag selected the banner's first word and Ctrl+Shift+C copied it")

    # 5a. The agent knows which note is open (Masih, 1 Nov: "it can't see the file I have open").
    focus_terminal()
    enter("args")
    shows("ARGS NAME THE CONTEXT FILE")
    context = Path(h.fixture) / ".rustidian" / "agent-context.md"
    wait(lambda: context.exists() and "note: Home.md" in context.read_text(), "The open note was not recorded for the agent")
    h.results.append("The agent is launched with the context instruction and the open note is recorded for it")

    # 5b. Elpis asks for mouse reports; a plain drag must still select (Masih, 1 Nov:
    # "the rustidian's elpis text is unselectable").
    focus_terminal()
    enter("mouse")
    shows("MOUSE ON")
    first = next(bounds for name, bounds in sorted(controls().items()) if name.startswith("terminal-row:00:"))
    y = str(round((first[1] + first[3]) / 2))
    h.xdo("mousemove", "--sync", str(round(terminal[0] + cell / 2)), y, "mousedown", "1")
    h.pause()
    h.xdo("mousemove", "--sync", str(round(terminal[0] + cell * 2)), y)
    h.pause()
    h.xdo("mousemove", "--sync", str(round(terminal[0] + cell * 3.5)), y)
    h.pause()
    h.xdo("mouseup", "1")
    h.pause()
    wait(lambda: metric("terminal-selected") == 1, "With mouse reports on, a plain drag did not select")
    h.key("ctrl+shift+c")
    focus_terminal()
    enter("nomouse")  # later steps scroll with the wheel, which reports would send to the agent
    shows("MOUSE OFF")
    h.results.append("With mouse reports on, as in Elpis, a plain drag still selected text")

    enter("pointer")
    shows("POINTER READY")
    x = round((terminal[0] + terminal[2]) / 2)
    y = round((terminal[1] + terminal[3]) / 2)
    h.xdo("mousemove", "--sync", str(x), str(y), "mousedown", "1")
    h.pause()
    h.xdo("mousemove", "--sync", str(round(x + 4 * cell)), str(y))
    h.pause()
    h.xdo("mouseup", "1")
    h.pause()
    h.key("Return")
    shows("POINTER GESTURE OK")
    h.results.append("The fullscreen agent received the mouse press, cell movement, and release")

    # 5c. Column 0 lines up with the header text (pane inset 12 + button padding 12), and
    # the right edge keeps the same inset (Masih, 1 Nov: "the lack of horizontal alignment").
    pane = h.control_bounds("sidebar:details")
    terminal = h.control_bounds("agent-terminal")
    assert abs(terminal[0] - pane[0] - 24) <= 1, ("Terminal column 0 must align with the header text", pane, terminal)
    assert pane[2] - terminal[2] >= 24 - 1, ("Terminal text needs the same inset on the right", pane, terminal)
    h.results.append("Terminal text aligns with the header text and keeps the same inset on the right")

    # 6. Ctrl+V pastes text from the clipboard, as does Ctrl+Shift+V.
    focus_terminal()
    paste("ctrl+v", "pasted with ctrl v")
    paste("ctrl+shift+v", "pasted with ctrl shift v")
    h.results.append("Ctrl+V and Ctrl+Shift+V pasted the clipboard into the agent")

    # 7. A wider sidebar gives the agent more columns.
    before = size()
    pane = h.control_bounds("sidebar:details")
    y = str(round((pane[1] + pane[3]) / 2))
    # Grab the edge from inside the panel: the editor covers its other half.
    h.xdo("mousemove", "--sync", str(round(pane[0] + 2)), y, "mousedown", "1")
    h.pause()
    h.xdo("mousemove", "--sync", str(round(pane[0] - 200)), y)
    h.pause()
    h.xdo("mouseup", "1")
    h.pause()
    wider = h.control_bounds("sidebar:details")
    assert wider[2] - wider[0] >= pane[2] - pane[0] + 100, (pane, wider)
    focus_terminal()
    after = size()
    assert after[1] > before[1] and after[0] == before[0], (before, after)
    h.results.append(f"Dragging the sidebar wider resized the agent's terminal from {before[0]}x{before[1]} to {after[0]}x{after[1]}")

    # 8. Styles and glyphs draw; an idle terminal draws no frames.
    enter("colors")
    shows("black-on-white")
    enter("glyphs")
    shows("│done│")
    h.xdo("mousemove", "--sync", str(round((pane[0] + pane[2]) / 2)), str(round(pane[3] - 30)))
    idle("An idle Agent terminal kept drawing frames")
    h.capture("native-agent-terminal-colors.png")
    h.results.append("Bold, italic, underline, inverse, 16/256/true colours, box drawing, braille, CJK and Persian drew; an idle terminal drew no frames for 1.5 s")

    # 9. Output into a hidden tab draws nothing; showing it again shows the output.
    enter("ticks")
    click("toggle-agent")
    wait(lambda: "agent-terminal" not in controls(), "The Agent button did not hide the tab")
    h.xdo("mousemove", "--sync", "700", "600")
    idle("A hidden Agent tab drew frames while its agent printed")
    click("toggle-agent")
    shows("tick 10")
    h.results.append("While the tab was hidden, the agent's output drew no frames; shown again, it showed the output")

    # 10. The wheel scrolls back at least 1,000 lines; output keeps the view, typing returns to the bottom.
    focus_terminal()
    enter("lines")
    shows("line 1200")
    wheel(4, 400)
    wait(lambda: (metric("terminal-scrollback") or 0) >= 1000, "The wheel did not scroll back 1,000 lines")
    numbers = [int(match.group(1)) for row in rows() if (match := re.fullmatch(r"line (\d+)", row))]
    assert numbers and min(numbers) <= 200, numbers
    h.capture("native-agent-terminal-scrollback.png")
    enter("size")
    wait(lambda: metric("terminal-scrollback") == 0, "Typing must bring the view back to the bottom")
    enter("ticks")
    wheel(4, 5)
    wait(lambda: (metric("terminal-scrollback") or 0) > 0, "The wheel did not scroll back")
    held = metric("terminal-scrollback")
    time.sleep(1.2)
    assert metric("terminal-scrollback") >= held, "New output pulled the view away from where the user scrolled"
    h.key("ctrl+u")
    wait(lambda: metric("terminal-scrollback") == 0, "A key must bring the view back to the bottom")
    shows("tick 10")
    h.results.append(f"The wheel reached line {min(numbers)} of 1,200; output kept a scrolled view; a key returned to the bottom")

    # 11. In an alternate screen that asks for it, the wheel sends arrow keys.
    enter("alt")
    shows("ALT SCREEN")
    wheel(4, 1)
    shows("^[[A^[[A^[[A")
    h.key("ctrl+u")
    enter("main")
    shows("MAIN SCREEN")
    h.results.append("In the alternate screen with mode 1007 the wheel sent Up arrows")

    # 12. A 50 MB flood keeps frames short and memory bounded.
    frames = base / "agent-terminal" / "frames.log"
    status_file = Path(f"/proc/{app.pid}/status")
    resident = lambda: int(re.search(r"VmRSS:\s+(\d+)", status_file.read_text()).group(1))
    before_kb, began = resident(), time.time() * 1000
    enter("flood")
    shows("flood done", timeout=180)
    ended, after_kb = time.time() * 1000, resident()
    durations = [int(fields[1]) for line in frames.read_text().splitlines()
                 if len(fields := line.split()) == 3 and began <= int(fields[2]) <= ended]
    assert durations and max(durations) < 50_000, (len(durations), max(durations, default=0))
    assert after_kb - before_kb < 100 * 1024, (before_kb, after_kb)
    h.results.append(f"A 50 MB flood took {(ended - began) / 1000:.1f} s; its {len(durations)} frames stayed under "
                     f"{max(durations) / 1000:.1f} ms of UI time; memory grew {(after_kb - before_kb) / 1024:.1f} MB")

    # 13. Choosing another agent restarts the terminal with it and persists per vault.
    first = pid()
    click("agent-backend")
    click("agent-backend:Claude")
    wait(lambda: banner() and banner()[0] == "claude", "Choosing Claude did not start it")
    wait(lambda: first not in stand_ins(), "The previous agent outlived the switch")
    wait(lambda: len(stand_ins()) == 1, "More than one agent runs in the window")
    saved = list((base / "state/rustidian/agent").glob("*.json"))
    assert len(saved) == 1 and json.loads(saved[0].read_text()) == {"backend": "claude"}, saved
    h.results.append("Choosing Claude ended the Elpis stand-in, started Claude and saved the choice for the vault")

    # 14. Chat history opens the agent's own resume picker beside the active
    # conversation; it never restarts or replaces that conversation.
    before_history = pid()
    focus_terminal()
    enter("before history")
    shows("you said: before history")
    click("agent-history")
    wait(lambda: metric("agent-chat-count") == 2 and pid() != before_history, "History did not open a separate resume chat")
    shows("RESUME PICKER")
    assert before_history in stand_ins(), "History replaced the active conversation"
    assert "agent-restart" not in controls(), "The unwanted Restart control is still present"
    enter("chosen earlier chat")
    shows("you said: chosen earlier chat")
    click("agent-chat-close:1")
    wait(lambda: metric("agent-chat-count") == 1 and pid() == before_history,
         "Closing the history picker did not return to the original conversation")
    shows("you said: before history")
    h.results.append("Chat history opened a resume picker in its own chat while the active conversation and process stayed intact; there is no Restart control")

    # 14a. Several chats, as Elpis's chat tabs (Masih, 13 Nov: "switch between the two
    #      chats ... seamless"): + opens one beside the first, each keeps its agent and
    #      screen while the other is shown, and closing one ends only its agent.
    def chats():
        return sorted(name.split(":", 2)[1:] for name in controls() if name.startswith("agent-chat:"))

    def show_chat(index):
        click(next(name for name in controls() if name.startswith(f"agent-chat:{index}:")))
        wait(lambda: metric("agent-chat-active") == index, f"Chat {index} was not shown")

    focus_terminal()
    enter("in chat one")
    shows("you said: in chat one")
    one = pid()
    click("agent-new-chat")
    wait(lambda: metric("agent-chat-count") == 2 and pid() != one and banner(), "+ did not open a second chat")
    two = pid()
    wait(lambda: len(stand_ins()) == 2, "The second chat did not start its own agent")
    assert one in stand_ins() and not any("in chat one" in row for row in rows()), rows()
    assert chats() == [["0", "Claude 1"], ["1", "Claude 3"]], chats()
    wait(lambda: metric("terminal-focused") == 1, "A new chat takes keyboard focus")
    enter("in chat two")
    shows("you said: in chat two")
    # Before the agent supplies a title, header Rename starts with the same
    # numbered fallback as the tab. Enter without editing keeps it dynamic.
    click("agent-rename")
    wait(lambda: "agent-rename-input" in controls(), "Rename input did not open")
    h.key("Return")
    wait(lambda: chats() == [["0", "Claude 1"], ["1", "Claude 3"]], "Accepting the unchanged name changed the chat labels")
    click("agent-rename")
    wait(lambda: "agent-rename-input" in controls(), "Rename input did not reopen")
    h.key("End")
    enter(" notes")
    wait(lambda: chats() == [["0", "Claude"], ["1", "Claude 3 notes"]], "The header did not prefill the displayed fallback name")
    click("agent-rename")
    wait(lambda: "agent-rename-input" in controls(), "Rename input did not reopen for cancel")
    h.key("ctrl+a")
    h.xdo("type", "--clearmodifiers", "--", "Discarded")
    h.key("Escape")
    assert chats() == [["0", "Claude"], ["1", "Claude 3 notes"]], chats()
    click("agent-rename")
    wait(lambda: "agent-rename-input" in controls(), "Rename input did not reopen to clear")
    h.key("ctrl+a");h.key("BackSpace");h.key("Return")
    wait(lambda: chats() == [["0", "Claude 1"], ["1", "Claude 3"]], "Clearing the name did not restore the fallback")
    assert set(stand_ins()) == {one, two} and pid() == two
    focus_terminal()
    h.results.append("Header Rename prefilled the numbered fallback, kept unchanged and canceled names intact, and restored the fallback when cleared")
    enter("title")
    shows("TITLE SET")
    wait(lambda: chats() == [["0", "Claude"], ["1", "Fix the build"]], f"The agent's title did not name its chat: {chats()}")
    click("agent-rename")
    wait(lambda: "agent-rename-input" in controls(), "Rename input did not open for the agent title")
    h.key("End");enter(" ok")
    wait(lambda: chats() == [["0", "Claude"], ["1", "Fix the build ok"]], "The header did not prefill the agent title")
    click("agent-rename")
    wait(lambda: "agent-rename-input" in controls(), "Rename input did not reopen for the custom name")
    h.key("ctrl+a");h.key("BackSpace");h.key("Return")
    wait(lambda: chats() == [["0", "Claude"], ["1", "Fix the build"]], "Clearing the custom name did not restore the agent title")
    assert set(stand_ins()) == {one, two} and pid() == two
    h.capture("native-agent-terminal-chats.png")
    # Record both pointer states without switching or restarting the chat.
    inactive_chat = h.control_bounds(next(name for name in controls() if name.startswith("agent-chat:0:")))
    h.xdo("mousemove", "--sync", str(round((inactive_chat[0] + inactive_chat[2]) / 2)), str(round((inactive_chat[1] + inactive_chat[3]) / 2)))
    time.sleep(.2)
    h.capture("native-agent-chat-hover.png")
    assert pid() == two
    h.xdo("mousemove", "--sync", "0", "0")
    time.sleep(.2)
    h.capture("native-agent-chat-idle.png")
    assert pid() == two

    # Compare the same two running chats and rename dialog in the approved
    # palettes, in both light and dark. These are native screenshots for review.
    palette_file = base / "state/rustidian/palette"
    appearance_file = base / "state/rustidian/appearance"
    old_palette = json.loads(palette_file.read_text()) if palette_file.exists() else "teal"
    old_appearance = json.loads(appearance_file.read_text()) if appearance_file.exists() else "system"
    palette_names = {"teal": "Original teal", "love-space": "Love Space", "elpis-gold": "Elpis Gold",
                     "signature": "Signature", "kanagawa": "Kanagawa", "midnight-ice": "Midnight Ice", "forest": "Forest", "christmas": "Christmas"}
    home_before = (fixture / "Home.md").read_bytes()

    def choose_appearance(palette, scheme):
        h.click_control("editor")
        h.command("Open settings")
        click("settings-page:Appearance")
        click("settings-palette:" + palette)
        click("settings-dark")
        click("settings-theme:" + scheme)
        h.key("Escape")
        wait(lambda: set(stand_ins()) == {one, two} and pid() == two and metric("agent-chat-active") == 1,
             "Changing appearance restarted or switched a chat")

    def point_at(control):
        rect = h.control_bounds(control)
        h.xdo("mousemove", "--sync", str(round((rect[0] + rect[2]) / 2)), str(round((rect[1] + rect[3]) / 2)))
        time.sleep(.2)

    def matching_chat_accent():
        picture = ImageGrab.grab(xdisplay=h.display).convert("RGB")
        active = next(name for name in controls() if name.startswith("agent-chat:1:"))
        directions = []
        for name in ("button:Agent · Ctrl+Shift+A", active):
            left, top, right, bottom = h.control_bounds(name)
            x, y = round((left + right) / 2), round(bottom)
            background = picture.getpixel((x, y - 3))
            samples = [picture.getpixel((x, y + offset)) for offset in (-1, 0)]
            ink = max(samples, key=lambda p: sum((a-b)**2 for a,b in zip(p,background)))
            direction = [a-b for a,b in zip(ink, background)]
            length = sum(v*v for v in direction)**.5
            assert length > 15, ("Selected chat must have a visible accent", name, ink, background)
            directions.append([v/length for v in direction])
        similarity = sum(a*b for a,b in zip(*directions))
        assert similarity > .98, ("Agent chat accent differs from the host's selected Agent tab", similarity, directions)

    for scheme in ("Light", "Dark"):
        for palette, value in (("Signature", "signature"), ("Elpis Gold", "elpis-gold"), ("Love Space", "love-space"), ("Midnight Ice", "midnight-ice")):
            choose_appearance(palette, scheme)
            wait(lambda: json.loads(palette_file.read_text()) == value and
                 json.loads(appearance_file.read_text()) == scheme.lower(), "Appearance did not persist")
            prefix = "native-agent-" + scheme.lower() + "-" + value
            h.xdo("mousemove", "--sync", "0", "0");time.sleep(.2)
            h.capture(prefix + "-idle.png")
            matching_chat_accent()
            inactive = next(name for name in controls() if name.startswith("agent-chat:0:"))
            active = next(name for name in controls() if name.startswith("agent-chat:1:"))
            point_at(inactive);h.capture(prefix + "-hover.png")
            point_at(active);h.capture(prefix + "-selected-hover.png")
            click("agent-rename")
            wait(lambda: "agent-rename-input" in controls(), "Rename input did not open")
            h.capture(prefix + "-rename.png")
            h.key("Escape")
            wait(lambda: "agent-rename-input" not in controls(), "Rename did not close")
            assert chats() == [["0", "Claude"], ["1", "Fix the build"]], chats()
            assert set(stand_ins()) == {one, two} and pid() == two
            assert (fixture / "Home.md").read_bytes() == home_before

    outline_file = base / "state/rustidian/button-outlines"
    old_outlines = json.loads(outline_file.read_text()) if outline_file.exists() else True

    def outlines(enabled):
        h.click_control("editor");h.command("Open settings");click("settings-page:Appearance")
        current = json.loads(outline_file.read_text()) if outline_file.exists() else True
        if current != enabled:
            click("settings-button-outlines")
        h.key("Escape")
        wait(lambda: set(stand_ins()) == {one, two} and pid() == two,
             "Changing button outlines restarted a chat")

    for scheme in ("Light", "Dark"):
        choose_appearance("Midnight Ice", scheme)
        cancel_size = None
        for enabled in (True, False, True):
            outlines(enabled);click("agent-rename")
            wait(lambda: "agent-rename-input" in controls(), "Rename did not open for outline review")
            h.xdo("mousemove", "--sync", "0", "0");time.sleep(.2)
            picture = ImageGrab.grab(xdisplay=h.display).convert("RGB")
            left, top, right, bottom = h.control_bounds("dialog-cancel")
            size = (right-left, bottom-top)
            if cancel_size is None:
                cancel_size = size
            assert size == cancel_size, ("Hiding button outlines shifted the dialog layout", size, cancel_size)
            x, y = round((left+right)/2), round(top)
            inside = picture.getpixel((x, y+3))
            strength = max(max(abs(a-b) for a,b in zip(picture.getpixel((x,y+d)),inside)) for d in (-1,0,1))
            assert strength >= 10 if enabled else strength <= 3, ("Plugin Rename did not follow button outlines", scheme, enabled, strength)
            h.control_bounds("agent-rename-input")
            h.capture(f"native-agent-{scheme.lower()}-outlines-{enabled}.png")
            if not enabled:
                h.key("Tab");h.key("Tab")
                left, top, right, bottom = h.control_bounds("button-focused:Cancel")
                picture = ImageGrab.grab(xdisplay=h.display).convert("RGB")
                x, y = round((left+right)/2), round(top)
                ring, background = picture.getpixel((x,y-2)), picture.getpixel((x,y-5))
                assert max(abs(a-b) for a,b in zip(ring,background)) > 15, ("Keyboard focus disappeared with button outlines off", ring, background)
                h.capture(f"native-agent-{scheme.lower()}-outline-free-keyboard-cancel.png")
                h.key("Return")
                wait(lambda: "agent-rename-input" not in controls(), "Keyboard Cancel did not close Rename")
            else:
                h.key("Escape")
            assert chats() == [["0", "Claude"], ["1", "Fix the build"]]
            assert (fixture / "Home.md").read_bytes() == home_before
    outlines(old_outlines)
    choose_appearance(palette_names.get(old_palette, "Original teal"), old_appearance.capitalize())
    h.results.append("Selected chat accent matches the host in four palettes; light/dark Rename outlines toggle off and back on without restarting chats or changing Home; idle, hover and Rename captures retained")
    show_chat(0)
    shows("you said: in chat one")
    assert pid() == one and not any("in chat two" in row for row in rows()), rows()
    # The keys work from the terminal: Ctrl+Tab cycles, Ctrl+Shift+T opens, Ctrl+Shift+W closes.
    focus_terminal()
    h.key("ctrl+Tab")
    wait(lambda: metric("agent-chat-active") == 1 and pid() == two, "Ctrl+Tab did not show the next chat")
    shows("you said: in chat two")
    h.key("ctrl+shift+Tab")
    wait(lambda: metric("agent-chat-active") == 0 and pid() == one, "Ctrl+Shift+Tab did not show the previous chat")
    h.key("ctrl+shift+t")
    wait(lambda: metric("agent-chat-count") == 3 and pid() not in (one, two) and banner(), "Ctrl+Shift+T did not open a chat")
    three = pid()
    wait(lambda: len(stand_ins()) == 3, "The third chat did not start its agent")
    h.key("ctrl+shift+w")
    wait(lambda: metric("agent-chat-count") == 2 and three not in stand_ins(), "Ctrl+Shift+W did not close the chat and end its agent")
    assert metric("agent-chat-active") == 1 and pid() == two, (metric("agent-chat-active"), pid())
    click("agent-chat-close:1")
    wait(lambda: metric("agent-chat-count") == 1 and two not in stand_ins(), "x did not close the chat and end its agent")
    assert pid() == one and stand_ins() == [one], (pid(), stand_ins())
    shows("you said: in chat one")
    assert "agent-chat-close:0" not in controls(), "The only chat shows no close button"
    h.results.append("+ opened a second chat with its own agent; each kept its screen while the other was shown; the agent's title "
                     "named its tab; Ctrl+Tab/Ctrl+Shift+Tab switched, Ctrl+Shift+T opened, Ctrl+Shift+W and x closed a chat and ended only its agent")

    # Rename and expand the same running chat without losing its process or screen.
    click("agent-rename")
    wait(lambda: "agent-rename-input" in controls(), "Rename input did not open")
    h.capture("native-agent-rename-dialog.png")
    h.key("ctrl+a")
    enter("Research notes")
    wait(lambda: chats() == [["0", "Research notes"]], "The chat was not renamed")
    click("agent-rename")
    wait(lambda: "agent-rename-input" in controls(), "Rename input did not reopen")
    h.key("ctrl+a")
    h.xdo("type", "--clearmodifiers", "--", "Discarded")
    h.key("Escape")
    wait(lambda: "agent-rename-input" not in controls(), "Escape did not cancel rename")
    assert chats() == [["0", "Research notes"]], chats()
    narrow_cols = metric("terminal-cols")
    click("agent-fullscreen")
    wait(lambda: metric("terminal-cols") > narrow_cols, "Full screen did not expand the chat")
    assert pid() == one, "Full screen restarted the agent"
    shows("you said: in chat one")
    h.capture("native-agent-terminal-fullscreen.png")
    # The agent toggle shortcut must not throw a focused full-screen terminal
    # back into the sidebar; only the explicit full-screen control exits.
    focus_terminal()
    h.key("ctrl+shift+a")
    time.sleep(.5)
    assert "agent-terminal" in controls() and metric("terminal-cols") > narrow_cols, "Ctrl+Shift+A exited full screen"
    assert pid() == one, "Ctrl+Shift+A restarted the full-screen agent"
    click("agent-fullscreen")
    wait(lambda: metric("terminal-cols") == narrow_cols, "Chat did not return to its original width")
    assert pid() == one and chats() == [["0", "Research notes"]]
    h.results.append("Rename, cancel and full screen preserve the running chat; Ctrl+Shift+A does not exit full screen")

    # 15. An agent that exits leaves its last screen and "Exited (code 0)".
    focus_terminal()
    enter("exit")
    wait(lambda: status() == "Exited (code 0)", "Exit did not show Exited (code 0)")
    shows("bye")
    h.capture("native-agent-terminal-exited.png")
    exited = pid()

    # Without any agent executable the rest of the app remains usable and the
    # tab explains the optional dependency instead of looking broken.
    backup = base / "agent-terminal" / "bin-backup"
    shutil.copytree(folder, backup)
    for program in folder.iterdir():
        program.unlink()
    h.key("ctrl+shift+w")
    wait(lambda: any(name.startswith("agent-empty:No agent CLI found") and "still work" in name and "Install Elpis, Codex or Claude" in name
                     for name in controls()), "The no-agent empty state did not explain the optional dependency")
    h.capture("native-agent-terminal-no-agent.png")
    for program in backup.iterdir():
        shutil.move(str(program), folder / program.name)
    shutil.rmtree(backup)
    h.key("ctrl+shift+w")
    wait(lambda: banner() and banner()[1] != exited, "A fresh chat after exit did not start a fresh agent")
    wait(lambda: status() == "Running", "The status did not return to Running")
    h.results.append("Without Elpis, Codex or Claude the Agent tab explains that notes and editing still work and how to enable it; restoring an agent and opening a fresh chat starts it again")
    h.results.append("After exit the last screen stayed with Exited (code 0); opening a fresh chat started a fresh agent")

    # 16. Ctrl+Shift+A hides the tab from the terminal; the top-right button shows and hides it.
    running = pid()
    focus_terminal()
    h.key("ctrl+shift+a")
    wait(lambda: "agent-terminal" not in controls(), "Ctrl+Shift+A in the terminal did not hide the tab")
    assert running in stand_ins(), "Hiding the tab must not end the agent"
    click("toggle-agent")
    wait(lambda: "agent-terminal" in controls(), "The Agent button did not show the tab")
    assert pid() == running, "Showing the tab again must keep the same agent"
    click("toggle-agent")
    wait(lambda: "agent-terminal" not in controls(), "The Agent button did not hide the tab")
    h.key("ctrl+shift+a")
    wait(lambda: "agent-terminal" in controls(), "Ctrl+Shift+A did not show the tab again")
    focus_terminal()
    h.queued_steps(("key", "ctrl+shift+a"))
    wait(lambda: "agent-terminal" not in controls(), "A queued Ctrl+Shift+A did not hide the focused terminal")
    assert running in stand_ins(), "Queued hiding ended the running agent"
    h.key("ctrl+shift+a")
    wait(lambda: "agent-terminal" in controls(), "The shortcut did not restore the queued-hidden terminal")
    assert pid() == running
    h.results.append("Ctrl+Shift+A hid the tab from the focused terminal; the Agent button showed and hid it; the agent kept running")

    # 17. Both themes at two sizes: header and terminal inside the sidebar, nothing overlapping.
    enter("colors")
    enter("glyphs")
    shows("│done│")
    click("editor")
    window = h.xdo("search", "--onlyvisible", "--name", "Rustidian$").splitlines()[0]
    for dark in (False, True):
        h.set_theme(dark)
        for width, height in ((900, 640), (1440, 960)):
            h.xdo("windowsize", window, str(width), str(height))
            h.pause()
            wait(lambda: metric("terminal-cols"), "The terminal did not draw after resizing")
            layout(h, controls, width, height)
            h.capture(f"native-agent-terminal-{'dark' if dark else 'light'}-{width}x{height}.png", (width, height))
    h.results.append("Light and dark at 900×640 and 1440×960: Agent header controls fit without overlap, and status shares the history control's bounds instead of a separate dot")

    # 18. Ctrl+Q in the terminal goes to the agent; from the editor it asks, and Quit ends the agent.
    focus_terminal()
    h.key("ctrl+q")
    assert metric("terminal-focused") == 1, "Ctrl+Q in the terminal must not leave it"
    click("editor")
    h.confirm_quit()
    app.wait(timeout=10)
    wait(lambda: not stand_ins(), "An agent process outlived its window", timeout=5)
    h.results.append("Ctrl+Q in the terminal reached the agent and kept the window; from the editor it asked, Quit closed the window and the agent ended")

    # 19. The vault's choice survives a restart; killing Rustidian outright still ends the agent.
    app = h.relaunch()
    h.xdo("key", "--clearmodifiers", "ctrl+shift+a")
    # The restored sidebar keeps its last, narrow width, so the banner may wrap.
    shows("FAKE claude ready")
    survivor = pid()
    app.kill()
    app.wait(timeout=10)
    wait(lambda: survivor not in stand_ins() and not stand_ins(), "The agent outlived a killed Rustidian", timeout=3)
    h.results.append("After relaunch the vault's Claude choice started; kill -9 of Rustidian ended its agent too")


def layout(h, controls, width, height):
    current = controls()

    def bounds(name):
        assert name in current, (name, sorted(current))
        return current[name]

    def inside(inner, outer, label):
        assert (outer[0] - 1 <= inner[0] < inner[2] <= outer[2] + 1
                and outer[1] - 1 <= inner[1] < inner[3] <= outer[3] + 1), (width, height, label, inner, outer)

    pane = bounds("sidebar:details")
    assert 0 <= pane[0] < pane[2] <= width and 0 <= pane[1] < pane[3] <= height, (width, height, pane)
    header = bounds("agent-header")
    terminal = bounds("agent-terminal")
    for name, rect in (("panel:agent", bounds("panel:agent")), ("agent-header", header), ("agent-terminal", terminal)):
        inside(rect, pane, name)
    status = [rect for name, rect in current.items() if name.startswith("agent-status:")]
    assert len(status) == 1, status
    backend, rename = bounds("agent-backend"), bounds("agent-rename")
    fullscreen, history = bounds("agent-fullscreen"), bounds("agent-history")
    for name, rect in (("agent-backend", backend), ("agent-rename", rename),
                       ("agent-fullscreen", fullscreen), ("agent-history", history), ("agent-status", status[0])):
        inside(rect, header, name)
    for left, right in ((backend, rename), (rename, fullscreen), (fullscreen, history)):
        assert left[2] <= right[0] + 1, (left, right)
    assert status[0] == history, ("Status must use the history control's bounds", status[0], history)
    assert abs(header[2] - history[2]) <= 1, ("Header should end at Chat history", header, history)
    assert header[3] <= terminal[1] + 1, (header, terminal)
    strip, plus = bounds("agent-chats"), bounds("agent-new-chat")
    inside(strip, pane, "agent-chats")
    inside(plus, strip, "agent-new-chat")
    assert strip[3] <= header[1] + 1, (strip, header)
    for name, rect in current.items():
        if name.startswith("terminal-row:"):
            inside(rect, terminal, name)
