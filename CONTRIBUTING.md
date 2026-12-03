# Development

The quickest orientation is the [README](README.md), followed by [architecture](docs/architecture.md) and [AGENTS.md](AGENTS.md).

## Local setup

- **Windows 11**: Rust stable with the MSVC toolchain, Python 3.12 and uv. `./setup.ps1` creates `.venv`, installs the main Python dependencies and builds the feedback app (`./build.ps1`). The optional guide requires `./setup.ps1 -Target Guided`.
- **macOS 15+ (Apple Silicon)**: Xcode Command Line Tools, Rust stable, Python 3.12 and uv. `bash setup-macos.sh` creates `.venv`, builds and signs `.pulse/build/Pulse.app` (`bash build-macos.sh` for rebuilds). See [macOS setup](docs/macos-setup.md).

The offline suites do not require credentials, a microphone, a signed-in Codex account or a running browser. Model transports are mocked at the boundary. Run:

```powershell
# Windows
.\test.ps1
.\test.ps1 -Target Guided
```

```bash
# macOS
bash test-macos.sh
```

Live checks in `feedback-app/scripts/check_*_live.py`, `check-timeline.py`, `smoke-agent.py` and ignored native integration tests are a separate category. Read their inputs and provider configuration before running them; they make real calls.

## Scope changes carefully

- Keep the main companion independent of browser exploration and research harnesses.
- Change one context/model strategy at a time. Compare fixed input batches and include the visual worker in latency/token accounting.
- Preserve original narration, captures and accepted question history when changing the report pipeline.
- Avoid broad native refactors during capture or drawing fixes; the render path has deliberate performance boundaries.

## Visual checks

`./demo.ps1` on Windows (`bash demo-macos.sh` on macOS) uses a generated review in the actual native renderer. `./demo.ps1 -View Companion` (`bash demo-macos.sh companion`) opens its floating surface. Changes to layout, control states or animation should be inspected in the app, including reduced motion and smaller window sizes. Documentation images must use this generated material, not private recordings.

## A useful change description

Explain the concrete trigger, the resulting behavior, the checks run and any remaining uncertainty. A passing schema check or one successful replay is not a general model-quality claim. Include relevant screenshots for visible changes, and keep benchmarks scoped to their corpus and provider.
