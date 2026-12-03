# macOS port status and handoff

Status: **merged into `main`; physical-Mac core flow validated on Apple Silicon (M5, macOS 26.6)**. Native capture, streaming speech, Codex/ChatGPT + AssemblyAI live review, `§` hold-to-draw, transparent companion click-through, and report generation are all working on real hardware while keeping Windows support intact.

## Target machine and build environment

- **Verified hardware/OS**: Apple Silicon (`arm64`, owner's M5 Mac), **macOS 26.6** (`BuildVersion 25G72`).
- **Deployment target / CI**: `MACOSX_DEPLOYMENT_TARGET=15.0`, Apple Silicon CI (`macos-15` in `.github/workflows/macos.yml`).

## Verified results

| Check | Result | Evidence |
| --- | --- | --- |
| Physical Mac setup & bundle | Passed: Python 3.12 `.venv` + ad-hoc-signed `.pulse/build/Pulse.app` | Local `setup-macos.sh` / `build-macos.sh` on macOS 26.6 `arm64` |
| Mac native + Python + eval tests | **119 Rust passed** (1 opt-in ignored), **130 Python passed** | Local `bash test-macos.sh` on macOS 26.6 `arm64` |
| Generated previews (`report`, `companion`, `drawing`) | Passed: placement, Retina clarity, transparent click-through and focus verified on desktop | Local `bash demo-macos.sh` runs |
| Mac drawing trace (generated 10 s baseline) | **537** visible `pulse.hold.input` callbacks, 0 dropped; interval median **16.663 ms**, p95 **17.849 ms**, max **35.397 ms**, **0 stalls > 50 ms** once visible (single 758 ms cold-start frame 0→1) | Local `.pulse/demo-macos-*/draw-profile.json` |
| Screen Recording & Microphone attribution | Passed: macOS attributed both to **Pulse**; Python `speech_stream.py` inherited mic access with **no second prompt** | Live desktop review on macOS 26.6 |
| Codex / ChatGPT transport on macOS | Passed: generated-only multimodal smoke (`gpt-6-sol`, 4.1 s total) + full 2m 45s live review (brief, visual grounding, selective buffer retrieval, final report) | Local `check_codex_connection.py` + live review |
| Single-window 2x Retina 1:1 capture & `§` hold-to-draw | Passed: `2940 × 1666` native 2x PNG with `alpha_margins=(t=0,b=0,l=0,r=0)`, crisp red capture border, aligned 1:1 with zero shrinkage | Local `Pulse.app` live capture after `initWithDisplay:includingWindows:` fix |
| Report UI screenshot grid | Passed: screenshots moved under prose (`max_width=690`), left-aligned across items with responsive multi-column wrapping and no right-edge clipping | Visually verified on real review report |
| Windows regression (prior checkpoint) | 241 native + 153 Python passed | [Windows CI](https://github.com/heliocentrist/pulse/actions/runs/46927036236); re-verified via GitHub Actions on push |

## Physical-Mac bugs found and fixed

1. **Retina scaling (`1x` blurry capture)**: `scale_at()` in `feedback-app/native/macos.m` used `CGDisplayPixelsWide`, which returns logical points (`1470`) instead of backing pixels (`2940`). Fixed via `CGDisplayCopyDisplayMode` (`CGDisplayModeGetPixelWidth / CGDisplayModeGetWidth`) and `filter.pointPixelScale`.
2. **10% shrunk / bottom-left window capture (`60 px` top, `112 px` right padding)**: `initWithDesktopIndependentWindow:` + `SCScreenshotManager.captureImageWithFilter:` on macOS 26 left transparent/black shadow-frame margins even with `ignoreShadowsSingleWindow = YES`. Fixed by capturing single windows via `initWithDisplay:includingWindows:@[w]` (`includeMenuBar = NO`) + `config.sourceRect` cropped to the window's visible display intersection + `config.ignoreShadowsDisplay = YES`. Confirmed `2940 × 1666` with `(0, 0, 0, 0)` margins.
3. **Hold-to-draw shortcut & border**: Mac `F8` controls media playback by default and `Fn+F8` cannot be held while drawing on a trackpad. Changed macOS default hold-to-draw key to **`§`** (`kVK_ISO_Section`), added `--draw-key` overrides (`Option+Space`, `` ` ``, `F7`, `F8`, `F9`), updated welcome/overlay hints to follow `platform::draw_key_label()`, and added a crisp inset red capture border in `hold_view` (`object_surface.rs`) around the exact 1:1 capture bounds.
4. **First-time microphone consent UX**: `pulse_permissions(1)` previously returned `NotDetermined` synchronously before the user clicked Allow, immediately flashing a red "System Settings" error. Added `pulse_request_microphone(callback)` + `Message::MicrophonePermission(bool)` so Pulse waits calmly and auto-resumes listening when granted.
5. **Codex CLI discovery under LaunchServices**: `Pulse.app` inherits a minimal `PATH` from LaunchServices (`/usr/bin:/bin:/usr/sbin:/sbin`). Updated `feedback-app/scripts/codex_transport.py` to locate `codex` and `node` in `/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`, `~/.npm-global/bin` and `/Applications/Codex.app/Contents/Resources`.
6. **Report thumbnail clipping & misalignment**: Moved `report_view.rs` thumbnails below each item's prose column into a left-aligned responsive grid (`1–3` columns) so multi-screenshot items never clip off the right edge or drift horizontally.
7. **Cross-platform build ergonomics & clean warnings**: Grouped OS backends under `feedback-app/src/platform/{mod,windows,macos}.rs`, scoped `base64` to Windows target dependencies, resolved all 45 Rust compiler warnings (`cargo check -p pulse-review --all-targets --locked` finishes cleanly with 0 warnings), added root `build-macos.sh` (parity with `build.ps1`), added `--release` and `PULSE_CODESIGN_IDENTITY` support in `scripts/build-macos-app.sh`, and updated `README.md`, `CONTRIBUTING.md`, `AGENTS.md`, `docs/architecture.md`, `feedback-app/README.md` and `docs/macos-setup.md` for side-by-side Windows/macOS builds.

## Observed macOS quirks & open follow-ups

- **Onboarding**: A guided first-run onboarding flow (Screen Recording + Microphone status, ANSI vs ISO hold-to-draw key picker, and Codex vs OpenRouter + AssemblyAI setup) is needed next.
- **macOS 15+/26 ScreenCaptureKit picker dialog**: First capture after granting Screen Recording shows Apple's *"requesting to bypass the system private window picker"* prompt; clicking **Allow** works cleanly.
- **Ad-hoc rebuild TCC invalidation**: Ad-hoc signing changes the app's code hash on rebuild. Documented the `−` reset in System Settings and added optional `PULSE_CODESIGN_IDENTITY` for persistent local signing.
- **Remaining desktop edge checks**: Explicit `Screen 1` display capture (confirming Pulse excludes itself), closing/minimizing a selected window live (confirming fail-closed pause), live drawing trace under real ScreenCaptureKit load, mixed-DPI multi-display geometry, and Spaces/full-screen apps.
- **Explicitly deferred**: Native AX enrichment, isolated browser-tab capture/DOM host, bundled Python runtime, notarized `.dmg`/universal distribution, and `prototypes/guided-review` Mac support.
