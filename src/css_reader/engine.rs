//! An opt-in, private Chromium process paints just the note viewport.
//! Commands and frames cross inherited pipes, never a browser profile or TCP port.
use super::{Frame, Input, Page, document};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const ENGINE_ERROR: &str =
    "The CSS reader needs a working, sandboxed installation of Chrome, Chromium or Brave.";
const MAX_MESSAGE: u64 = 48 * 1024 * 1024;

fn executable() -> Result<&'static str, String> {
    [
        "/opt/google/chrome/chrome",
        "/usr/lib/chromium/chromium",
        "/opt/brave.com/brave/brave",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file())
    .ok_or_else(|| ENGINE_ERROR.into())
}

pub(super) struct Engine {
    child: Child,
    input: ChildStdin,
    output: mpsc::Receiver<Value>,
    session: String,
    sequence: u64,
    _profile: tempfile::TempDir,
}

impl Drop for Engine {
    fn drop(&mut self) {
        crate::plugin_job::kill_group(&mut self.child);
        let _ = self.child.wait();
    }
}

impl Engine {
    pub fn start() -> Result<Self, String> {
        let path = executable()?;
        let profile = tempfile::Builder::new()
            .prefix("rustidian-css-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        // Chrome's pipe transport uses 3 for input and 4 for output. No user
        // text participates in the shell program, arguments or environment.
        let mut command = Command::new("/bin/sh");
        command
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", profile.path())
            .env("LANG", "en_US.UTF-8")
            .arg("-c")
            .arg(r#"exec "$@" 3<&0 4>&1 </dev/null >/dev/null"#)
            .arg("rustidian-css")
            .arg(path)
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .args([
                "--headless",
                "--remote-debugging-pipe",
                "--no-first-run",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-sync",
                "--disable-default-apps",
                "--disable-extensions",
                "--disable-breakpad",
                "--disable-dev-shm-usage",
                "--disable-crash-reporter",
                "--no-default-browser-check",
                "--host-resolver-rules=MAP * ~NOTFOUND",
                "--no-proxy-server",
                "about:blank",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|_| ENGINE_ERROR)?;
        let input = child.stdin.take().ok_or(ENGINE_ERROR)?;
        let mut stream = BufReader::new(child.stdout.take().ok_or(ENGINE_ERROR)?);
        let (send, output) = mpsc::sync_channel(2);
        std::thread::spawn(move || {
            loop {
                let mut bytes = Vec::new();
                if stream
                    .by_ref()
                    .take(MAX_MESSAGE)
                    .read_until(0, &mut bytes)
                    .is_err()
                    || bytes.pop() != Some(0)
                {
                    break;
                }
                let Ok(message) = serde_json::from_slice::<Value>(&bytes) else {
                    break;
                };
                if message.get("id").is_some() && send.send(message).is_err() {
                    break;
                }
            }
        });
        let mut engine = Self {
            child,
            input,
            output,
            session: String::new(),
            sequence: 0,
            _profile: profile,
        };
        let page = engine.call("Target.createTarget", json!({"url":"about:blank"}))?;
        let target = engine.call(
            "Target.attachToTarget",
            json!({"targetId":page["targetId"],"flatten":true}),
        )?;
        engine.session = target["sessionId"].as_str().ok_or(ENGINE_ERROR)?.to_owned();
        engine.call("Network.enable", json!({}))?;
        engine.call(
            "Network.setBlockedURLs",
            json!({"urls":["http:*","https:*","ftp:*","file:*","ws:*","wss:*"]}),
        )?;
        let tree = engine.call("Page.getFrameTree", json!({}))?;
        engine.call("Page.setDocumentContent",json!({
            "frameId":tree["frameTree"]["frame"]["id"],
            "html":r#"<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; font-src data:; img-src data:; base-uri 'none'; form-action 'none'; object-src 'none'"><style id="base"></style><style id="theme"></style></head><body></body></html>"#
        }))?;
        engine.evaluate(include_str!("reader.js"))?;
        Ok(engine)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.sequence += 1;
        let mut message = json!({"method":method, "params":params,"id":self.sequence});
        if !self.session.is_empty() {
            message["sessionId"] = json!(self.session);
        }
        let mut bytes = serde_json::to_vec(&message).map_err(|_| ENGINE_ERROR)?;
        bytes.push(0);
        self.input.write_all(&bytes).map_err(|_| ENGINE_ERROR)?;
        let mut reply = self
            .output
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| ENGINE_ERROR)?;
        if reply["id"] != self.sequence || reply.get("error").is_some() {
            return Err(format!("CSS reader could not complete {method}."));
        }
        Ok(reply["result"].take())
    }

    fn evaluate(&mut self, expression: &str) -> Result<Value, String> {
        let mut result = self.call(
            "Runtime.evaluate",
            json!({"expression":expression, "returnByValue":true,"awaitPromise":true}),
        )?;
        if result.get("exceptionDetails").is_some() {
            return Err("Could not display the styled note.".into());
        }
        Ok(result["result"]["value"].take())
    }

    pub fn load(&mut self, page: Page) -> Result<(), String> {
        let [width, height] = page.size;
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width":width,"height":height,"deviceScaleFactor":page.scale,"mobile":false}),
        )?;
        self.call("Emulation.setEmulatedMedia",json!({"features":[
            {"name":"prefers-color-scheme","value":if page.dark {"dark"}else{"light"}},
            {"name":"prefers-reduced-motion","value":if page.reduce {"reduce"}else{"no-preference"}}]}))?;
        let body = document::markup(
            &page.title,
            &page.source,
            page.inline_title,
            page.dark,
            page.syntax,
        );
        let mut base = document::STYLE.to_owned();
        for (name, color) in [
            ("background-primary", page.colors.background),
            ("background-secondary", page.colors.sidebar),
            ("text-normal", page.colors.text),
            ("text-muted", page.colors.muted),
            ("text-accent", page.colors.accent),
        ] {
            base.push_str(&format!(
                "\n:where(html) {{ --{name}: {}; }}",
                document::color_css(color)
            ));
        }
        let data = json!({"base":base, "css":page.css,"body":body,"dark":page.dark,
            "scroll":page.scroll, "reduce":page.reduce,"probe":page.probe, "size":page.font_size});
        // Only JSON values are interpolated. The stylesheet is a text node.
        self.evaluate(&format!("window.rustidian.load({data})"))?;
        Ok(())
    }

    pub fn input(&mut self, input: Input) -> Result<(), String> {
        match input {
            Input::Move(x, y, down) => self.mouse("mouseMoved", x, y, down)?,
            Input::Press(x, y) => self.mouse("mousePressed", x, y, true)?,
            Input::Release(x, y) => self.mouse("mouseReleased", x, y, false)?,
            Input::Scroll(x, y, dx, dy) => {
                self.call(
                    "Input.dispatchMouseEvent",
                    json!({"type":"mouseWheel","x":x,"y":y,"deltaX":dx,"deltaY":dy}),
                )?;
            }
            Input::Key(key, shift) => {
                self.evaluate(&format!("window.rustidian.key({}, {shift})", json!(key)))?;
            }
        }
        Ok(())
    }

    fn mouse(&mut self, kind: &str, x: f32, y: f32, down: bool) -> Result<(), String> {
        self.call("Input.dispatchMouseEvent",json!({"type":kind,"x":x,"y":y,
            "buttons":if down {1}else{0}, "button":if down||kind=="mouseReleased" {"left"}else{"none"},
            "clickCount":if kind=="mouseMoved" {0}else{1}}))?;
        Ok(())
    }

    pub fn paint(&mut self) -> Result<Frame, String> {
        let reply = self.call(
            "Page.captureScreenshot",
            json!({"format":"png","fromSurface":true,"optimizeForSpeed":true}),
        )?;
        let png = STANDARD
            .decode(reply["data"].as_str().ok_or(ENGINE_ERROR)?)
            .map_err(|e| e.to_string())?;
        let bitmap = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?
            .into_rgba8();
        let pixels = eframe::egui::ColorImage::from_rgba_unmultiplied(
            [bitmap.width() as usize, bitmap.height() as usize],
            bitmap.as_raw(),
        );
        let meta = serde_json::from_value(self.evaluate("window.rustidian.frame()")?)
            .map_err(|e| e.to_string())?;
        Ok(Frame { pixels, meta })
    }
}
