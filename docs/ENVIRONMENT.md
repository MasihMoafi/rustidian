# Rustidian environment variables

Rustidian does not load `.env` files. Set only a variable you need in the
shell or test runner environment. Never put API keys in these variables:
hosted read-aloud keys belong in the OS keyring through Settings.

## Runtime

`RUSTIDIAN_DEFAULT_VAULT=/path/to/vault`

Open this vault when no vault or file argument is given.

`RUSTIDIAN_WAYLAND=1`

Keep a native Wayland window. By default Linux sessions use XWayland
where possible because winit file drops reach only X11 windows.

## Diagnostics

`RUSTIDIAN_FRAME_LOG=/tmp/rustidian-frames.log`

Append per-frame UI timings to this file.

`RUSTIDIAN_TRACE_COMMANDS=1`

Print command-harness trace lines during GUI checks.

## Read aloud and dictation overrides

The defaults are the user-installed Python/model locations documented in
Settings and the system audio tools.

```sh
RUSTIDIAN_KOKORO_PYTHON=/path/to/python
RUSTIDIAN_KOKORO_MODEL=/path/to/kokoro-v1.0.onnx
RUSTIDIAN_KOKORO_VOICES=/path/to/voices-v1.0.bin
RUSTIDIAN_KOKORO_VOICE=af_heart
RUSTIDIAN_KOKORO_SPEED=1.0
RUSTIDIAN_QWEN_PYTHON=/path/to/python
RUSTIDIAN_QWEN_MODEL=/path/to/Qwen3-TTS-model
RUSTIDIAN_READ_ALOUD_PLAYER=/path/to/player
RUSTIDIAN_DICTATION_RECORDER=/path/to/recorder
RUSTIDIAN_DICTATION_COMMAND=/path/to/transcriber
```

## Test-only hooks

`tests/gui_smoke.py` supplies safe isolated values for these itself. Do
not set them for normal use.

```sh
RUSTIDIAN_UI_PROBE=/tmp/rustidian-ui-probe.json
RUSTIDIAN_ELSEWHERE_ROOT=/tmp/rustidian-home
RUSTIDIAN_TRANSCRIPTION_ENDPOINT=http://127.0.0.1:PORT/test-transcriptions
RUSTIDIAN_STABLE_UNICODE=1
RUSTIDIAN_TEST_IO_GATE=/tmp/rustidian-io-gate
```
