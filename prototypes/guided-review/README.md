# Guided review prototype — optional

This is a **secondary deliverable**, built and tested independently of the main
feedback companion. It adds implementation handovers, Playwright exploration,
prepared scenarios, spoken browser navigation and feedback attribution. It reuses
the main native UI rather than maintaining a fork of the compact companion.

From the repository root:

```powershell
.\setup.ps1 -Target Guided
.\build.ps1 -Target Guided
.\test.ps1 -Target Guided
.\prototypes\guided-review\start.ps1 -Paused -Workspace
```

To prepare the included generated preview:

```powershell
.\prototypes\guided-review\start.ps1 -Paused -Workspace -Handover .\prototypes\guided-review\examples\guided-demo\handover.json
```

Preparation makes model calls through the existing configured connection. To reuse
an already prepared plan without repeating preparation, pass its `review-plan.json`
instead. Generated plans and raw results remain local-only.
The generated example is separate from historical private recordings.

The separate binary is `target/debug/pulse-guided-review.exe`. New reviews default
to `.pulse/guided-review-sessions/`; `-Session` can reopen an earlier saved review.
Connections/keys are shared with the main app, without copying authentication data.
Browser selection remains explicit when the microphone starts. Run one native
variant at a time: they share global hotkeys and model/capture preferences.

The included demo server now lives with the browser worker. Every context poll gets
a terminal reply, failures appear in the companion, and browser timeouts recover
the controls instead of leaving them busy indefinitely. An external builder preview
still needs its own running server.

For actual native/browser integration checks after setup:

```powershell
$env:PULSE_GUIDED_PLAN = 'C:\path\to\prepared\review-plan.json'
cargo test -p pulse-guided-review browser_executes_native_spoken_commands -- --ignored --nocapture
```

`src/native.rs`, `scripts/`, `examples/` and `tests/` contain the optional behavior.
The detailed [design/agent contract](DESIGN-NOTES.md) is retained as implementation
history; use the commands on this page for the relocated project.
