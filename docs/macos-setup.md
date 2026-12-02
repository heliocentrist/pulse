# macOS developer prototype

Use branch `port/macos-poc`. This is a source-based developer build; physical-Mac validation is tracked in [the handoff](macos-port-status.md). The Windows app on `main` remains the primary deliverable.

## Setup on the owner's Mac

Target: Apple Silicon, macOS 15+. Verify with `uname -m` and `sw_vers -productVersion`. The owner's test machine is an M5 on the latest macOS.

Install Xcode command line tools, Rust stable and uv, then:

```bash
git clone --branch port/macos-poc https://github.com/heliocentrist/pulse.git
cd pulse
bash setup-macos.sh
bash demo-macos.sh report
```

The demo opens the generated Studio review without recording or model calls. Also try `bash demo-macos.sh companion` and `bash demo-macos.sh drawing`. The drawing preview reuses generated pixels and exits after ten seconds, writing a local Chrome trace; it does not validate real capture or global key delivery.

Setup builds `.pulse/build/Pulse.app`, ad-hoc signs it and writes a local runtime reference to this checkout. Keep the checkout and `.venv` in place. This bundle is not a standalone distribution. Run setup again if you move it. You do not need an Apple Developer certificate for these local developer checks.

To reuse the native binary from the Mac CI artifact, unpack it and run:

```bash
PULSE_PREBUILT_BINARY=/absolute/path/handoff/pulse-review bash setup-macos.sh
```

Setup still installs local workers and configures/signs the app on this machine. A CI binary alone does not include credentials or a Python environment.

## First live review

Copy `feedback-app/.env.example` to `feedback-app/.env` and configure keys locally. The first smoke route is OpenRouter plus AssemblyAI. Never paste keys into chat or commit them. Existing local Codex routing is optional and must be checked separately if selected.

```bash
if [[ ! -e feedback-app/.env ]]; then cp feedback-app/.env.example feedback-app/.env; fi
# Edit .env locally; keep any existing configured values.
bash start-macos.sh
```

1. Select New review. macOS may ask for Screen Recording access when targets are listed. Grant it, then refresh; macOS may require closing and reopening Pulse.
2. Select a Chrome/Safari window showing the public generated prototype, then start. Window capture is sufficient for web apps; it does not need the browser extension.
3. If microphone access is first requested, the review pauses. Grant it and resume. If Python gets its own permission prompt or speech never becomes ready, record which process macOS names and stop here; microphone attribution is a physical-Mac risk to resolve before judging the experience.
4. Hold F8, draw and release. On Mac keyboards configured for media keys this may require Fn+F8. For a different single function key, launch with `bash start-macos.sh --draw-key F7` (F9 is also supported). The displayed release instruction follows the chosen key.
5. Test pause/resume, the folder, question bubbles, repeated drawings and Stop → report.

A global shortcut registration failure is shown in status. Native accessibility tree collection is currently unavailable, explicitly labeled in saved captures. Capture still uses selected pixels, timestamps and the shared speech-gated buffer. No background dialog should request permissions during drawing.

## Diagnostics and offline tests

```bash
.pulse/build/Pulse.app/Contents/MacOS/pulse-review --product-info
.pulse/build/Pulse.app/Contents/MacOS/pulse-review --macos-permissions
bash test-macos.sh
```

The permission diagnostic checks status without requesting access. Microphone values follow Apple's authorization enum: 0 not determined, 1 restricted, 2 denied, 3 authorized. Do not reset system permissions as a routine repair.

For source/capture diagnostics, `--list-review-targets` may request Screen Recording access. Keep its output local: titles can contain private information. Do not run real provider/review replays without reviewing the corpus and destination first.

## What still needs desktop testing

The [two-day plan](macos-port-plan.md) has the complete acceptance checklist. Start with a single display. Pay particular attention to image orientation/Retina placement, clicks through empty companion space, focus return, F8 release while the overlay has focus and three fresh drawings in a row. Mixed-DPI displays, Spaces and full-screen apps need separate verification.

The current AppKit implementation toggles mouse-event transparency against the visible UI regions using a small main-run-loop timer; it does not copy Windows `SetWindowRgn` semantics. Measure this and change to separate panel viewports if input/focus behavior is unreliable. Do not claim nonactivating-panel parity before testing it.

ScreenCaptureKit capture workers perform bounded screenshot requests rather than maintaining a continuous recording stream. Source lookup/capture latency and the buffer's real cadence need measurement on the Mac; request timeouts are reported, not silently replaced by desktop capture.

Dedicated browser-tab capture/DOM registration, AX enrichment, a bundled interpreter, notarization and the guided-review prototype's Mac port remain follow-ups.
