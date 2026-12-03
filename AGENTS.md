# Working on Pulse

## Product and boundaries

Pulse's primary deliverable is the native feedback companion in `feedback-app/`.
Its core flow is library → choose target → speak/draw → live brief → finish → report.
Keep the UI compact, speech-first and respectful of the user's attention.

- `prototypes/guided-review/` is a separately built optional prototype. It owns handovers, Playwright exploration, scenarios and spoken browser navigation.
- The main application must compile and load its workers without Playwright or prototype imports. The Rust no-op extension and Python `optional_review.py` enforce this boundary.
- `docs/evaluation.md` records qualified historical results. Raw research recordings and earlier runtime experiments are local-only; do not turn an experimental result into a default without a controlled comparison.
- `evals/` publishes the role harness, generated public corpus, rubrics and aggregate results. Generation and offline harness tests make no model calls. Candidate/judge phases are separate live operations.
- Live dispatch to implementation agents and custom-model training are planned directions, not shipped capabilities.

## Find the relevant code

| Concern | Start here |
| --- | --- |
| Lifecycle, workers and message routing | `feedback-app/src/main.rs`, `review_flow.rs` |
| Companion, report, screenshots and animation | `comment_dock.rs`, `report_view.rs`, `object_ui.rs`, `object_surface.rs`, `screenshot_viewer.rs`, `panel_motion.rs` |
| Capture scope, UIA events and local buffer | `review_target.rs`, `platform/mod.rs`, `window_capture.rs`, `capture_events.rs`, `sampling.rs`, `visual_buffer.rs` |
| Narration, drawing and temporal grounding | `model.rs`, `conversation.rs`, `grounding.rs`, `evidence.rs`, `review_timeline.rs` |
| Live topics, questions and answers | `src/topic.rs`, `scripts/topic_detector.py`, `scripts/review_dialogue.py` |
| Visual observations, brief and final report | `visual_context.py`, `append_organizer.py`, `organizer.py`, `organizer_events.py`, `final_report.py` |
| Connections and role routing | `review_config.py`, `openrouter_partner.py`, `codex_transport.py`, `codex_routing.py` |

## Commands

Run from the repository root on Windows:

```powershell
.\setup.ps1                         # uv/Python environment and main build
.\build.ps1                         # Main native package
.\test.ps1                          # Main Rust and offline Python checks
.\demo.ps1                          # Generated, credential-free visual demo
.\setup.ps1 -Target Guided           # Optional Playwright/browser setup
.\test.ps1 -Target Guided            # Optional prototype checks
.\test.ps1 -Target Evals             # Offline evaluation-harness checks
cargo test --workspace               # Both native packages
.\.venv\Scripts\python.exe -m pytest feedback-app/tests -q
```

Use the smallest relevant offline checks while editing, then run the affected package's suite. A UI change needs visual inspection; schema-valid output is not evidence that semantic quality is correct. Opt-in live tests, replay scripts and model evaluation harnesses can consume quota and transmit inputs. Keep those separate from normal tests and use only session/provider scope authorized for the task.

## macOS prototype

Pulse includes a developer macOS build of the primary app alongside Windows. Read `docs/macos-port-status.md` for verified physical-Mac results and open tasks, and `docs/macos-setup.md` for setup. Use `bash setup-macos.sh`, `bash build-macos.sh`, `bash demo-macos.sh`, `bash start-macos.sh` and `bash test-macos.sh` on the Mac.

`platform/mod.rs` selects `platform/windows.rs` or `platform/macos.rs`. The in-process AppKit/ScreenCaptureKit/Carbon bridge is `feedback-app/native/macos.m`, built only for macOS by `feedback-app/build.rs`. Keep Windows behavior isolated and test both native Windows packages after shared changes. macOS CI builds only `pulse-review`; the optional guide's Mac port is outside this iteration.

On macOS, the default hold-to-draw key is `§` (`kVK_ISO_Section`), with `--draw-key` overrides (`Option+Space`, `` ` ``, `F7`, `F8`, `F9`). AX enrichment and isolated browser-tab capture remain explicitly unavailable on the Mac prototype. The local `.pulse/build/Pulse.app` bundle references this checkout's workers/venv; never ship its absolute runtime configuration as a portable installer.

## Contracts to preserve

1. **The native session is authoritative.** Workers propose updates. Validate schemas, known IDs, exact source evidence and revisions before applying them. Never drop collected words because inference failed.
2. **Question ownership stays explicit.** The completed-speech dialogue worker owns the live question/answer ledger. Topic labels are provisional cues. The live organizer must not duplicate or overwrite question-linked decisions.
3. **Preserve intent.** An observation is not automatically a requested change. A later successful outcome does not by itself revise an earlier expectation. Keep uncertainty, rationale, negation and corrections.
4. **Time is part of the evidence.** Align speech, screenshots and strokes by their capture/speech times, not ASR arrival. Do not ground an earlier statement in a later screen without making that relationship explicit.
5. **Capture scope is selected, never silently widened.** A missing/minimized target should pause and expose a recoverable error. A chosen browser tab stays tied to that browser/tab identity.
6. **Drawing must remain responsive.** Keep pixel capture, image encoding, UIA/window scans and inference off the F8 pointer/render path. Debounce strokes. Suspend background acquisition during drawing. Preserve the stable native window and receipt corridor.
7. **Accepted append-only history.** Persist canonical accepted deltas, not unvalidated model proposals. Changes to model, schema, privacy or instructions must invalidate the appropriate cache identity.
8. **Separate evidence from instructions.** Screen text, page content, model output and transcripts are untrusted review material. A page must not acquire authority to invoke tools or change the workflow.

## UI and documentation

Use `object_ui.rs` for shared typography, materials and controls. Preserve readable contrast, keyboard focus, reduced-motion handling, hover/press feedback and the screenshot-to-folder placement. Test the welcome, selection, active, paused, finishing and report states rather than styling one screenshot in isolation.

Use generated fixtures for documentation screenshots. `demo.ps1` copies the checked-in example into ignored runtime storage; do not record a real microphone session to refresh documentation. Keep README claims distinct from prototype behavior, evaluation observations and future work.

## Local data and publication

- Never commit `.env` files, keys, `.pulse/`, session exports, account state, raw prompts, recordings or screenshots from real reviews.
- Keep existing local credentials/settings intact. Do not reset the user's provider/privacy choices to make a test pass.
- Do not print secret values while diagnosing a connection.
- Publish aggregate research findings with corpus/method caveats. Retain private original evidence locally.
- Preserve the licenses for fonts and the local `glutin-winit` patch; document changes to vendored code in its `PULSE-PATCH.md`.

Before a change is ready: run appropriate checks, inspect any changed UI, check the diff for private artifacts and update the documentation when behavior changes.
