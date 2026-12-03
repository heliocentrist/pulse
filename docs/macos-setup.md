# macOS developer setup

Branch `port/macos-poc` builds the primary `pulse-review` native app on Apple Silicon Macs (macOS 15+). Physical-Mac validation results and open items are tracked in [macos-port-status.md](macos-port-status.md). The Windows app remains the primary target and builds from the same repository via `setup.ps1` / `build.ps1`.

## Prerequisites

- Apple Silicon Mac (`arm64`), macOS 15 or newer (verified on macOS 26.6 / M5).
- Xcode Command Line Tools (`xcode-select --install`).
- Rust stable toolchain (`rustc`, `cargo`).
- [uv](https://docs.astral.sh/uv/getting-started/installation/) (creates the local Python 3.12 `.venv`).

## Setup, rebuild and demos

```bash
git clone --branch port/macos-poc https://github.com/heliocentrist/pulse.git
cd pulse
bash setup-macos.sh          # Create .venv, install Python workers, build & sign Pulse.app
bash demo-macos.sh report    # Credential-free generated Studio report preview
bash demo-macos.sh companion # Credential-free floating companion preview
bash demo-macos.sh drawing   # 10-second generated drawing trace (writes draw-profile.json)
```

For subsequent Rust/Objective-C rebuilds without recreating `.venv`:

```bash
bash build-macos.sh            # Debug build + re-sign .pulse/build/Pulse.app
bash build-macos.sh --release  # Release build + re-sign .pulse/build/Pulse.app
```

Setup builds `.pulse/build/Pulse.app`, signs it, and writes `Contents/Resources/pulse-runtime.json` pointing to this checkout. Keep the checkout and `.venv` in place, and rerun `bash setup-macos.sh` if you move the checkout. This local bundle is not a standalone or notarized installer.

### Keeping permissions across rebuilds

By default, `scripts/build-macos-app.sh` ad-hoc signs `Pulse.app` (`codesign --force --sign -`), which needs no Apple Developer account. Because ad-hoc signing changes the app's code hash on every rebuild, macOS TCC may stop returning window titles to the rebuilt binary even while **Pulse** still looks enabled in **System Settings → Privacy & Security → Screen & System Audio Recording**.

- **Quick reset after an ad-hoc rebuild**: select **Pulse** in **Screen & System Audio Recording**, click **`−`** to remove the stale entry, quit Pulse (`⌘Q`), and relaunch with `bash start-macos.sh`.
- **Optional persistent signing**: create a local self-signed Code Signing certificate in Keychain Access and set `PULSE_CODESIGN_IDENTITY="Your Cert Name"` when running `bash build-macos.sh` so TCC permissions survive rebuilds.

To reuse a prebuilt binary from CI instead of compiling locally:

```bash
PULSE_PREBUILT_BINARY=/absolute/path/handoff/pulse-review bash setup-macos.sh
```

## Live review setup (AssemblyAI + OpenRouter or Codex / ChatGPT)

Speech streaming uses **AssemblyAI**. Reasoning/report models can use either **OpenRouter** or your local **Codex / ChatGPT plan**:

1. Create `feedback-app/.env` locally (git-ignored; never commit or paste keys in chat):
   ```bash
   if [[ ! -e feedback-app/.env ]]; then cp feedback-app/.env.example feedback-app/.env; fi
   ```
   Add `ASSEMBLYAI_API_KEY` (and `OPENROUTER_API_KEY` if using OpenRouter).
2. *(Optional — use your ChatGPT plan instead of OpenRouter)*:
   ```bash
   npm install -g @openai/codex
   codex login
   ```
   `codex_transport.py` automatically searches `/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin` and `~/.npm-global/bin` under macOS LaunchServices. In Pulse, open **Review target and AI connection… → AI connection → Check local Codex connection → Use Codex for review models**.
3. Launch Pulse:
   ```bash
   bash start-macos.sh
   ```

## First-run permissions and shortcuts

1. **Screen Recording**: click **New review**. macOS prompts for Screen Recording and, on macOS 15+/26, displays a system prompt noting that Pulse is requesting to bypass the system private window picker (normal for ScreenCaptureKit custom window pickers; Pulse does not capture system audio). Click **Allow** and **Refresh** (relaunching Pulse if macOS asks).
2. **Window or Screen target**: choose a Chrome/Safari/native window or a display. Browser-tab isolation is not enabled on macOS; window capture works directly for web apps without an extension.
3. **Microphone**: when you start a review for the first time, Pulse requests microphone access and automatically starts streaming speech once you click **Allow**. The Python speech worker inherits `Pulse.app`'s permission with no second prompt.
4. **Hold-to-draw shortcut**: the macOS default is **`§`** (single key on ISO Mac keyboards, avoiding Mac `F8` media-key conflicts). Hold **`§`** to freeze the selected window with a red capture border, draw with the red marker, and release **`§`** to save and return focus to the reviewed app. Press **`Esc`** to cancel.
   - On **US ANSI keyboards** (no `§` key) or to pick another shortcut, pass `--draw-key`:
     ```bash
     bash start-macos.sh --draw-key Option+Space   # ⌥Space
     bash start-macos.sh --draw-key '`'            # Backtick / grave
     bash start-macos.sh --draw-key F7             # F7, F8, or F9
     ```
   - `Ctrl+Shift+Space` remains registered as the alternate screenshot-editor shortcut.

## Diagnostics and offline tests

```bash
.pulse/build/Pulse.app/Contents/MacOS/pulse-review --product-info
.pulse/build/Pulse.app/Contents/MacOS/pulse-review --macos-permissions
bash test-macos.sh
```

Note that running `--macos-permissions` directly from a terminal reflects the terminal's TCC attribution rather than `Pulse.app`'s LaunchServices bundle identity.

## Deferred macOS scope

Native AX tree/event enrichment, isolated browser-tab capture/DOM host registration, dedicated first-run onboarding UI, bundled Python runtime, notarized distribution, universal binaries and the optional `prototypes/guided-review` Mac port remain follow-ups.
