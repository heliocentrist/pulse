# Pulse: two-day macOS port

Status: Day-one Windows preparation, native Mac CI, and core physical-Mac validation (M5 / macOS 26.6) are complete and merged into `main`. See [the validation status](macos-port-status.md) and [macOS setup](macos-setup.md).

## Outcome and time budget

Deliver a usable, source-built macOS prototype of the primary feedback app in two focused working days, approximately 16 engineering hours. Continue from the existing Windows app; retain Rust/egui, Python workers, prompts, model routing, session format, evaluations and visual style.

Two days is a time-boxed target, not a feature-parity promise. Real Mac testing is required on day two. Start the risky native work and Mac CI on day one so failures arrive early. If the owner can spare an earlier Mac check, use it for the first capture/permission/overlay spike.

Initial test target: macOS 15 or newer, on the owner's Mac's native architecture. Confirm version and architecture before implementation. Use Apple Silicon CI initially; select Intel CI if that matches the actual machine. Older OS support and universal binaries are outside this time box.

## Required end-to-end experience

1. Launch to the welcome/library window; no microphone capture yet.
2. New review opens target selection. Choose a window or display, with a preview, and start.
3. The welcome window hides and the compact companion listens. Pause/resume, duration, microphone indication and stop behave as on Windows.
4. Capture only the selected source. An unavailable source produces a recoverable error, never a broader desktop capture.
5. Hold one key to capture and draw with the red marker; release to save and return to the reviewed app. Repeating the gesture captures a fresh image. Narration stays aligned with drawings and screens.
6. Preserve topic/question bubbles, live brief, transcript, screenshot viewer and screenshot-to-folder animation.
7. Preserve the local visual buffer and selective retrieval. Automatic acquisition remains gated by speech and its existing grace period; no screenshots are sent to a model merely because they were buffered.
8. Stop opens the final report with attached screenshots. Transcript, export, previous reviews and New review work.

The first supported subject is a web app reviewed through its Chrome/Safari window. This does not require the browser extension. It does not imply isolated browser-tab capture or Safari DOM access.

## Deliberate scope limits

- Primary `pulse-review` deliverable only. Keep the guided-review prototype's Windows checks; do not make its Mac port a dependency.
- Keep current models, prompts and batching. Do not mix a provider/model experiment into the OS port.
- OpenRouter and AssemblyAI form the first live smoke route. Check the existing Codex transport if installed; deeper Codex compatibility is a follow-up if it threatens the capture/drawing milestone. No silent provider substitution.
- Native accessibility tree collection/event monitoring is optional after the core flow passes. Return an explicit unavailable status when absent. Existing visual-change sampling and time-based grounding must still work without it.
- Dedicated Chrome/Edge tab capture and DOM/native-host installation, system audio, meeting integration, Intel/Apple Silicon universal packaging, auto-updates, App Store submission and notarized distribution are follow-ups.
- Developer setup may require Python/uv and Rust. A stable local `.app` launch identity is required for permissions; bundling a standalone Python runtime is not.
- Single-display validation is required. Multi-monitor/Spaces/full-screen-app edge cases are recorded separately and must not silently capture the wrong display.

## Technical approach

### Keep the shared application, replace OS services

Expose a small platform facade with `cfg`-selected Windows and macOS implementations. Move existing Windows code with minimal behavior changes; do not redesign the application or introduce a plugin system.

Main Windows boundaries already identified:

- `feedback-app/src/platform.rs`: capture, source listing, target checks, cursor/display coordinates, hotkeys, hit regions, menus, capture exclusion, motion preference and subprocess flags.
- `feedback-app/src/window_capture.rs`: Windows Graphics Capture.
- `feedback-app/src/capture_events.rs`: WinEvent/UI Automation hints.
- `main.rs` and `topic.rs`: hardcoded `.venv/Scripts/python.exe` launches.
- `runtime_paths.rs`: compile-time repository path, unsuitable for a copied app bundle.
- `scripts/register-browser.ps1`: Windows native-host registration, deferred for the initial Mac flow.
- PowerShell speech output and launcher/build scripts: provide Mac launch/setup equivalents; voice output can be disabled explicitly if not used.

Make Windows dependencies target-specific. Gate Windows-only modules and native tests. Shared contract tests should continue running on both OSes. Unsupported OS services must return a visible capability/error state, not pretend success.

Keep Windows HWNDs private to the Windows implementation. Represent Mac sources with their native window/display identity and owner PID. Use only a small, explicit target representation change if needed; avoid a broad session migration.

### macOS capture

Use ScreenCaptureKit for window/display enumeration, previews and capture. Use Rust bindings with a successful native compile spike before committing to a wrapper; a small in-process AppKit bridge is acceptable where needed. Avoid a separate Swift service/IPC protocol in this time box.

- Use content filters to enforce the selected source and exclude Pulse from full-display capture.
- Capture off the render/pointer path; pass pixels through the existing bounded buffer and evidence pipeline.
- Preserve capture timestamps, source identity, dimensions and cursor coordinate conventions. Explicitly translate Retina pixels, logical points and screen origins.
- Make permission denial, closed/minimized targets and capture failure visible and recoverable. Do not substitute full screen for a failed window.

### Companion, panels and drawing

Retain egui typography, controls and animations. Replace Windows-specific surface behavior with AppKit window/panel integration where necessary.

The highest-risk issue is click-through behavior: Windows currently clips one transparent backing window using `SetWindowRgn`. Do not assume macOS has an identical mechanism. Prefer separately bounded companion/bubble/panel viewports so invisible space cannot block the reviewed app. Test nonactivating-panel behavior and keyboard focus early.

- Keep the drawing surface warm/hidden where appropriate to avoid black flashes.
- Acquire a fresh image before every drawing gesture; clear previous drawing state.
- Keep capture, accessibility scans and image encoding off the pointer path; suspend background acquisition during drawing.
- Support key-down and key-up globally, including release after focus changes. Preserve the one-key gesture. Start with F8, detect conflicts and document Mac function-key behavior; allow another single key rather than requiring a three-key chord.
- Escape cancels safely; pause/stop or loss of the hotkey listener must not leave the overlay stuck.
- Respect reduced motion and preserve existing screenshot receipt placement.

### Audio, worker launch and permissions

Reuse streaming transcription and model workers. Add a shared runtime resolver for Python, scripts, assets and writable data; replace all Windows-only interpreter paths. For this developer build, the app may reference a configured repository `.venv/bin/python`, but the path must be resolved at runtime, never compiled from the build machine's checkout.

Use a stable local `Pulse.app` bundle with appropriate permission descriptions. Test how macOS attributes microphone access when Python owns the audio stream. If permissions do not behave reliably through the child process, move microphone acquisition into the signed/native app and forward PCM to the existing speech worker. Time-box that decision; do not spend a day debugging changing Terminal/IDE identities.

Add microphone/screen permission status and retry guidance. Request Accessibility/Input Monitoring only when the chosen hotkey/accessibility mechanism requires it. Do not reset system permissions automatically.

## Day 1: Windows preparation and Mac CI, 8 hours

| Time | Work | Evidence required |
| --- | --- | --- |
| 0–1 h | Create `port/macos-poc`; confirm intended Mac OS/architecture; inventory platform contracts; start Mac CI | A native Mac compiler job starts; scoped checklist exists |
| 1–3 h | Extract platform boundary, gate Windows dependencies/modules/tests, centralize Python/resource paths | Existing Windows main tests pass; Mac reaches shared app compilation |
| 3–5 h | Implement first ScreenCaptureKit source list + image capture and minimal AppKit companion/hotkey integration | Mac CI compiles these APIs; generated preview can launch when tested locally |
| 5–7 h | Connect capture to buffer/target picker, drawing lifecycle, worker launch and Mac setup/`.app` creation | Core paths are real implementations, not success-returning stubs; unit/contract checks pass |
| 7–8 h | Resolve Mac CI failures; run Windows regression checks; prepare exact handoff | Main Mac package builds in CI; a Mac-native artifact and source-build instructions are available |

Start CI early and push incremental commits to the port branch. Use `macos-15` for Apple Silicon; `macos-15-intel` if needed. Build/test `-p pulse-review`, not the optional guided workspace. Build artifacts contain code/generated demo data only, no keys or local sessions.

Mac CI validates compilation, shared tests and packaging structure. It does not prove that consent dialogs, focus, global shortcuts, microphone capture or drawing work on the user's desktop. Running a CI-built binary may also require local signing to establish a stable permission identity.

If the Mac build is not green by the end of day one, identify the specific blocker and move to the real Mac with that evidence. Do not describe the port as ready based on `cfg` stubs.

## Day 2: real Mac integration and acceptance, 8 hours

| Time | Work | Evidence required |
| --- | --- | --- |
| 0–1 h | Clone/pull port branch, identify OS/architecture, install toolchain/dependencies, launch generated demo from stable `.app` | Report, companion and panels render; no credentials or recording needed |
| 1–3 h | Validate screen/window selection, permissions, microphone streaming and key press/release | First real narrated capture is saved with aligned speech; invalid targets fail closed |
| 3–5 h | Exercise repeated drawing, click-through, focus, live bubbles and screenshots | No stale frames, black flashes or stuck keys; underlying app remains usable |
| 5–7 h | Run a 3–5 minute live review; inspect brief/transcript/final report; fix observed blockers | Actionable feedback and annotated evidence survive to final report |
| 7–8 h | Windows regression pass, final Mac smoke, screenshots, limitations and handoff | Repeatable developer setup, green relevant CI and an accurate validation record |

The owner configures provider keys locally on the Mac; never transfer the Windows `.env`, sign-in state or private session directory through GitHub. Start with generated demo material and a local test webpage. Obtain explicit corpus/provider authorization before any paid or private-session model replay.

## Acceptance checklist

- [ ] Welcome → selection → listening → pause/resume → stop → report → New review.
- [ ] Window thumbnails correspond to the actual selected source; app never widens scope after failure.
- [ ] Local web app and one native app can each be reviewed via selected-window capture.
- [ ] A display can be selected explicitly; Pulse does not recursively capture its own companion.
- [ ] Three consecutive hold/draw/release gestures produce three fresh captures with correct strokes.
- [ ] Record one drawing trace: median/p95 frame times and worst stalls on the test Mac; compare with the same generated scene without capture. Investigate repeated >50 ms stalls rather than claiming responsiveness from appearance alone.
- [ ] No black transition frame, lingering invisible click blocker or stuck drawing overlay.
- [ ] Typing/clicking in the reviewed app works while the companion is idle; panel interaction does not steal focus unexpectedly.
- [ ] Speech and captures share timestamps; microphone pause stops acquisition as intended.
- [ ] Bubbles, brief, transcript and final report retain their existing content/evidence contracts.
- [ ] Open a saved screenshot read-only; export a report; reopen the review from the library.
- [ ] Permission denial, missing interpreter/provider configuration and closed targets show useful errors.
- [ ] Windows main tests and Mac shared tests pass; optional Windows guide checks remain intact.

No new large model benchmark is required for an OS-only port. Run existing offline contracts and inspect one generated/manual end-to-end session; model quality regressions require evidence before changing prompts.

## Priorities if the clock runs short

Protect capture scope, fresh drawing, microphone reliability, usable companion controls and evidence-linked reports. Drop native AX enrichment, tab-specific capture, optional spoken responses and distributable packaging first. Preserve explicit unavailable states for deferred features.

A visible capture/drawing control can serve as a temporary recovery path while a global shortcut is repaired, but it does not count as passing the promised hold-to-draw acceptance criterion. Report incomplete criteria plainly.

## Handoff between conversations/machines

During implementation, maintain `docs/macos-port-status.md` with the branch/commit, Mac CI links, commands actually run, verified functions, blockers and next action. Do not use this planning document as evidence that an implementation works.

Day-one handoff must include:

- Green Mac build link, architecture/deployment target and artifact/source launch instructions.
- Windows regression result and files/platform contracts changed.
- What still requires physical Mac verification, especially permissions, audio and overlays.
- The exact first local command and the next failing/relevant test.

Suggested first message for the new implementation conversation:

> Implement the two-day macOS port described in `docs/macos-port-plan.md` in the Pulse repository. Start with the Windows/day-one work on branch `port/macos-poc`, preserve the Windows app, and use Mac CI for native compiler feedback. Prioritize a working main feedback app with selected-source capture, one-key hold-to-draw, streaming speech, the companion, brief and final report. Keep a concrete handoff in `docs/macos-port-status.md`; I will continue on a physical Mac for day two. Follow AGENTS.md. Do not spend this iteration on the guided prototype, model changes, universal binaries or notarized distribution.

## Platform references

- [eframe native platform support](https://github.com/emilk/egui/blob/main/crates/eframe/README.md).
- [Apple: capturing screen content in macOS](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos).
- [Apple: nonactivating panels](https://developer.apple.com/documentation/appkit/nswindow/stylemask-swift.struct/nonactivatingpanel).
- [Apple: microphone authorization](https://developer.apple.com/documentation/bundleresources/requesting-authorization-for-media-capture-on-macos).
- [GitHub: hosted runner OS/architecture labels](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).
