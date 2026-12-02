# macOS port handoff

Branch: `port/macos-poc`. Status: implementation in progress; native desktop acceptance is unverified.

Target machine: owner's M5 Mac, latest macOS. Initial build target: Apple Silicon, macOS 15+; CI uses macOS 26.

## First Mac commands

```bash
git clone --branch port/macos-poc https://github.com/heliocentrist/pulse.git
cd pulse
bash setup-macos.sh
bash demo-macos.sh
```

Install Rust stable, Xcode command line tools and uv first if missing. The first demo uses generated content and does not record or call models. Setup creates a locally signed `.pulse/build/Pulse.app` whose runtime configuration points to this checkout. Run setup again if you move the checkout.

Configure `feedback-app/.env` locally from its example, then `bash start-macos.sh` for a real review. Do not copy Windows keys, sign-in state or private sessions through git.

## Implemented boundaries (awaiting validation)

- OS-selected platform services; existing Windows backend retained.
- ScreenCaptureKit window/display images with source identity validation and no desktop fallback.
- Mac preview thumbnails, bounded local buffering and evidence capture using the shared review pipeline.
- Carbon one-key F8 down/up registration and capture shortcut; AppKit menu, cursor/display geometry and input-region handling.
- Central worker interpreter paths and runtime project discovery for the developer app bundle.
- Native screen/microphone permission checks and a diagnostic `--macos-permissions` command.
- Developer setup, launch, generated demo, tests and Mac build/artifact workflow.

## Not validated on a real Mac

All UI interaction, consent dialogs, microphone attribution to the Python child, target thumbnails/capture, image orientation/Retina placement, hotkey delivery, repeated drawing, focus return, transparent-area click-through, Spaces and transition flicker. Compilation is not acceptance of these behaviors.

## Explicit scope limits

AX tree/events and isolated browser-tab integration are deferred. Review Chrome/Safari as selected windows. No notarized distribution, bundled Python runtime, universal binary or guided-prototype Mac support. Mixed-DPI multi-display geometry needs separate validation.

## Immediate engineering task

Get the new Mac CI build green, run Windows regression checks, then replace this section with the exact results, build links, remaining risks and the next physical-Mac test. Follow the acceptance checklist in `macos-port-plan.md`.
