# Pulse feedback companion

This is the **main deliverable**. It runs independently of guided review and the
older job runtime. Its native UI is Rust/egui with OS-selected capture and window
services under `src/platform/` (Windows Graphics Capture + UIA on Windows 11;
ScreenCaptureKit + AppKit/Carbon via `native/macos.m` on macOS 15+ Apple Silicon);
Python workers handle speech and model calls.

From the repository root:

**Windows (PowerShell):**

```powershell
.\setup.ps1
.\start.ps1 -Paused
.\start.ps1 -Paused -Workspace     # Also show the brief workspace
.\build.ps1 -Release
.\test.ps1
```

**macOS (bash/zsh):**

```bash
bash setup-macos.sh
bash start-macos.sh                # Hold § to draw (or pass --draw-key Option+Space)
bash build-macos.sh --release
bash test-macos.sh
```

On Windows, start scripts check/build the selected package automatically (`target/debug/pulse-review.exe` or `target/release/pulse-review.exe`). On macOS, `setup-macos.sh` / `build-macos.sh` package and sign `.pulse/build/Pulse.app` for a stable local TCC identity; see [macOS setup](../docs/macos-setup.md). Both platforms start with the microphone paused until you confirm a review target.

## Review flow

1. **Welcome:** see previous completed reviews and a **New review** button. The floating companion is hidden.
2. **Choose what to review:** browse window thumbnails or choose a full screen (or browser tab on Windows). Select a target, then click **Start review**. A fresh choice is required for every new review.
3. **Review:** the welcome/picker windows disappear and the compact companion listens. Talk naturally, hold **F8** (Windows) or **`§`** (macOS) to draw and capture, and open the folder for the live brief/transcript.
4. **Stop:** the companion's Stop button stops recording and opens the report. The companion is hidden while the report is displayed.
5. **Report:** review the brief, transcript and clickable screenshots; copy text, **Export** for brief/transcript options. Markdown exports are saved beside the session with relative screenshot links.
6. **New review** in the report returns directly to target selection. **Library** returns to the welcome/history window.

Closed, minimized or disconnected targets are validated before recording/capturing.
If a target disappears during a review, Pulse pauses, preserves the collected speech,
and opens the picker with a visible capture warning. It never switches to a larger
capture scope automatically. Window previews are generated locally on a cancellable
background worker; they are not uploaded to a model. Idle WGC windows reuse their
last valid pixels rather than treating an empty change-driven frame queue as failure.

## Connections and local data

Use `feedback-app/.env` for `OPENROUTER_API_KEY` and `ASSEMBLYAI_API_KEY`; see
[the template](.env.example). The Codex connection uses the user's existing local
sign-in and the evaluated [role policy](scripts/codex_role_policy.json). Model
choice stays owned by Pulse, rather than asking the user to select a model per task.
Speech remains a separate AssemblyAI connection. Provider availability and the saved role policy should be checked before live use.

Saved reviews remain under `.pulse/review-sessions/`; settings and capture targets
remain under `.pulse/`. Existing reviews were not moved or rewritten. The optional
prototype uses a different default session directory for new reviews.

## Browser-tab support

The optional unpacked extension is in [browser](browser/). Register its extension
ID with `feedback-app/scripts/register-browser.ps1 -ExtensionId <id>` after building.
This is for reviewing a chosen tab; it does not use the prototype's Playwright browser.
The registration script targets the relocated executable under the root `target/` directory.

## Development boundary

`src/` and `scripts/` contain the supported app implementation; `tests/` is its
default offline Python suite. Plain root Cargo/Pytest commands exclude research
and prototype tests. The guide reuses the same UI source with an optional compile
feature in its own package; main builds use a no-op extension boundary.

Public evaluation setup and qualified historical aggregates are in [evals](../evals/README.md). Private research artifacts and superseded runtime experiments are excluded from this snapshot.
