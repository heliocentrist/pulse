# macOS port handoff

Branch: `port/macos-poc`. Status: Windows preparation and native Mac CI are complete; physical-Mac acceptance is next. The existing Windows checkout and `main` branch are unchanged.

Target machine: owner's M5 Mac, latest macOS (exact version still to record). Build target: Apple Silicon, macOS 15+. CI uses macOS 15; an earlier macOS 26 job compiled the Objective-C bridge, but the next job waited in that runner pool, so the complete verification uses macOS 15.

## Verified implementation and results

Code checkpoint: `4500a17`. Later handoff/documentation commits do not change the implementation.

| Check | Result | Evidence |
| --- | --- | --- |
| Mac native build and bridge | Passed on Apple Silicon; arm64 binary checked; locally signed app packaged | [Mac CI](https://github.com/heliocentrist/pulse/actions/runs/46927036247) |
| Mac native tests | 118 passed, 1 opt-in ignored | Same CI; includes native pixel color/row order, cross-language frame ABI, target identity, silent sampling and runtime relocation |
| Mac Python contracts/eval harness | 130 passed | Same CI; no microphone, credentials or live model calls |
| Windows main and optional guide native tests | 241 passed, 3 opt-in ignored | [Windows CI](https://github.com/heliocentrist/pulse/actions/runs/46927036236); repeated locally on the final implementation |
| Windows Python contracts, optional guide and eval harness | 153 passed | Same Windows CI and local individual suite runs |
| Windows visual regression | Generated report and transcript inspected in the port binary | Local native UI; no private recording used |
| Windows drawing render smoke | 568 visible input callbacks over an 8-second generated preview; interval median 13.209 ms, p95 14.514 ms, max 24.933 ms | Local `.pulse/windows-port-ui-check/draw-profile.json`; not Mac/input/capture latency acceptance |

The [developer binary artifact](https://github.com/heliocentrist/pulse/actions/runs/46927036247/artifacts/15629969657) is optional (CI retention: seven days). Building from source avoids relying on artifact expiry. The archive contains an arm64 developer executable, not a standalone installer. Configure and locally sign it with setup on the Mac before using it.

No model/prompt/batching change was made. No private review, key, audio or sign-in state was uploaded or replayed. The source branch uses generated public fixtures for tests and previews.

## First Mac commands

```bash
git clone --branch port/macos-poc https://github.com/heliocentrist/pulse.git
cd pulse
bash setup-macos.sh
bash demo-macos.sh
```

Install Rust stable, Xcode command line tools and uv first if missing. The first demo uses generated content and does not record or call models. Setup creates a locally signed `.pulse/build/Pulse.app` whose runtime configuration points to this checkout. Run setup again if you move the checkout.

Configure `feedback-app/.env` locally from its example, then `bash start-macos.sh` for a real review. Do not copy Windows keys, sign-in state or private sessions through git.

## Implemented boundaries (compiled and tested where noted)

- OS-selected platform services; existing Windows backend retained.
- ScreenCaptureKit window/display images with source identity validation and no desktop fallback. The picker exposes Window/Screen only on Mac, with Screen Recording guidance when windows are missing.
- Mac preview thumbnails, bounded local buffering and evidence capture using the shared review pipeline.
- Carbon F8 down/up registration and capture shortcut; alternate F7/F9 via `--draw-key`; AppKit menu, cursor/display geometry, input-region timer and previous-app focus restoration. Physical key delivery and click-through still need desktop testing.
- Central worker interpreter paths and runtime project discovery for the developer app bundle.
- Native screen/microphone permission checks and a diagnostic `--macos-permissions` command.
- Developer setup, launch, generated demo, tests and Mac build/artifact workflow.

## Not validated on a real Mac

All UI interaction, consent dialogs, microphone attribution to the Python child, target thumbnails/capture, image orientation/Retina placement, hotkey delivery, repeated drawing, focus return, transparent-area click-through, Spaces and transition flicker. Compilation is not acceptance of these behaviors.

## Explicit scope limits

AX tree/events and isolated browser-tab integration are deferred. Review Chrome/Safari as selected windows. No notarized distribution, bundled Python runtime, universal binary or guided-prototype Mac support. Mixed-DPI multi-display geometry needs separate validation.

## Immediate engineering task

Continue on the physical Mac. Read `AGENTS.md` and [the setup guide](macos-setup.md), then run the generated report/companion/drawing previews before adding credentials. Record `uname -m`, `sw_vers -productVersion`, permission prompts and any launch errors.

First live milestone: select a browser window containing the public generated prototype, start narration, save one fresh drawing, stop, and confirm its image and narration appear together in the report. Then repeat three drawing gestures and check pause/resume, focus and transparent-area clicks. Follow the complete acceptance checklist in `macos-port-plan.md`.

### Known implementation choices requiring attention

- The companion currently keeps the existing shared viewport layout. AppKit toggles `ignoresMouseEvents` against visible rectangles with a small main-run-loop timer. It is not a proven nonactivating `NSPanel` implementation; if clicks/focus are unreliable, replace this mechanism with separately bounded panels on the Mac.
- Capture uses bounded ScreenCaptureKit screenshot requests, with no persistent recording stream. Source lookup/capture can each wait up to three seconds; measure actual latency and buffer cadence. Capture work is off the pointer path and the shared acquisition gate suspends it during drawing.
- Microphone access is requested on the native app, while Python owns `sounddevice` input. macOS permission attribution must be verified; if the child needs separate consent or never becomes ready, prioritize moving PCM acquisition into the native process before polishing anything else.
- Primary-display Retina geometry is implemented. Mixed-DPI multi-display placement is not validated. Verify orientation and placement on the M5 first.
- Mac media-key settings may require Fn+F8. Alternate F7/F9 remain function keys. Confirm the desired physical one-key interaction on the actual keyboard before marking that acceptance item complete.
- Native AX events/tree and dedicated browser-tab integration remain explicitly unavailable. Capturing a selected Chrome/Safari window supports web-app review without them.

Suggested continuation message:

> Continue the Pulse macOS port on this M5 Mac from branch `port/macos-poc`. Read `docs/macos-port-status.md` and `docs/macos-setup.md`. Native Mac CI and Windows regression checks passed; now validate and fix real permissions, microphone access, capture, F8 release/fresh drawings, focus and click-through. Start with generated previews before live providers. Keep Windows working and update the status with observed results rather than treating compilation as desktop acceptance.
