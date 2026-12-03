# Engineering notes

Pulse combines a latency-sensitive native interface with slower, fallible semantic workers. The design keeps capture, evidence and accepted state under local control rather than delegating the whole application to a model.

## Native shell, separate workers

The main executable is Rust/eframe/egui. It owns lifecycle, capture scope, timestamps, drawing, persistence and the UI. Python workers handle streaming speech and model requests through bounded JSON messages. A blocked request should not block pointer input or destroy collected feedback.

`main.rs` is the integration point; focused modules contain the drawing surface, screenshot viewer, companion placement, animation, capture policy, timeline and grounding logic. OS-specific services sit behind `feedback-app/src/platform/` (`windows.rs` and `macos.rs`, plus the macOS-only Objective-C bridge in `feedback-app/native/macos.m`) so the UI, timeline, visual buffer and Python workers stay shared across Windows and macOS. This is intentionally a prototype: the integration module is still large, and module extraction should follow clear ownership boundaries rather than a framework rewrite.

## Capture is a scope and a timeline

Each review starts with an explicitly chosen window, screen or (on Windows) browser tab:

- **Windows**: uses `Windows.Graphics.Capture`, with target availability checks and cached pixels for windows whose change-driven capture queue has no new frame, UI Automation hints, and an optional Chrome/Edge extension supplying tab-bound pixels and DOM context through native messaging.
- **macOS (Apple Silicon, macOS 15+)**: uses `ScreenCaptureKit` (`SCScreenshotManager`) via `feedback-app/native/macos.m`, cropping single windows tightly through a window-including display filter (`initWithDisplay:includingWindows:` + `sourceRect`) and excluding Pulse's own process on full-display capture. Native AX enrichment and isolated browser-tab capture are explicitly reported as unavailable rather than faked.

Automatic visual memory is gated by speech and a three-second grace period. A background worker probes at roughly 450 ms, applies regional change/transient heuristics and holds a ring bounded by 30 seconds, 12 frames and 96 MiB. It is not a continuous saved video. Completed speech selects temporally overlapping views; only promoted views become durable session evidence.

Accessibility events can help detect changes such as menus. UIA/DOM facts, cursor hints and drawings can help ground a reference to a control. They are evidence with timing and provenance, not permission to infer an intention that the user never stated. Availability of these semantic signals varies by application.

If the target disappears, capture should fail visibly, pause and request a new choice. It must not silently capture the whole desktop instead.

## Hold-to-draw is an interaction budget

While holding the draw key (**F8** on Windows; **`§`** by default on macOS, configurable via `--draw-key`), the user sees the captured view framed by a red capture border and draws with a red marker. The gesture preserves its original screen, origin and time interval. Releasing it commits the completed stroke and saved evidence; individual pointer samples never trigger inference.

The rendering surface stays allocated across the gesture. Background image acquisition and expensive window/accessibility maintenance are suspended. Stable native geometry also keeps the thumbnail-to-folder animation from repeatedly reshaping the companion window.

`panel_motion.rs` uses small critically damped springs for panel position, size and opacity. Controls interpolate hover and press states. Reduced motion is respected.

## Different jobs need different response budgets

| Lane | Input | Responsibility |
| --- | --- | --- |
| Speech | Microphone PCM chunks | AssemblyAI turns and word times aligned to the screen clock |
| Topic | Bounded recent speech and previous label | A short provisional focus label; no questions or accepted decisions |
| Dialogue | Fresh completed speech, short preceding context, question ledger, current focus and limited scene metadata | Occasional clarification and evidence-backed answer/revision matching |
| Visual observer | Selected downsized screenshot | Compact factual description and approximate regions; no user-intent inference |
| Live organizer | New speech/evidence and accepted history | Lightweight themes, rationale and representative screenshot attachments |
| Final report | Full narration, Q&A, preliminary outline and screenshot index | Detailed synthesis, with bounded retrieval of original evidence |

The topic and dialogue lanes are separate so a provisional label can arrive without treating partial speech as an answer. The organizer typically batches at about 30 seconds. It does not own the live question ledger. The dialogue worker currently has less visual context than the organizer, which is an important limitation for grounded, timely questions.

The default image policy caps the model input's longest edge at 960 px. Original saved pixels remain available for viewing and selective retrieval; shrinking a model input does not replace the original evidence.

## Proposed state is not accepted state

Model outputs are schema-validated and compiled into local operations. The applier checks known IDs, exact source quotations, revision identity and protected question-linked state before committing changes. Stale or invalid output must not erase the source narration or the last useful brief.

The live organizer's history is append-only. Sent evidence is retained, and subsequent turns synchronize the canonical accepted delta. Raw model proposals do not become authoritative history. Cache identities include the model/role policy, schema, instructions and privacy settings.

The final report deliberately has access to the complete original narration. Its image-retrieval loop is bounded and validates attachment IDs. The actual question/answer ledger is appended separately. Final synthesis can recover detail missed by the live brief, but it does not retroactively fix an awkward live conversation.

These checks prevent structural failures. They do not prove semantic correctness: a source quotation can still support the wrong interpretation. The answer-preservation issue in [the evaluation notes](evaluation.md) illustrates that distinction.

## Connections and privacy

The initial API path is OpenRouter plus AssemblyAI. OpenRouter settings include provider and data-retention controls. The optional Codex transport uses the local signed-in app-server with tools disabled; the account's default model is not silently selected. Role profiles live in `feedback-app/scripts/codex_role_policy.json` and remain provisional.

Credentials are loaded locally from `.env` or environment settings and are excluded from artifacts and logs. Reviews/settings are stored under ignored `.pulse/`. Selected content is still transmitted to the configured remote services during live use. The local visual ring and the model's prompt cache are separate mechanisms.

## Optional guided review

`pulse-guided-review` compiles the shared native UI with its extension enabled. Its own Python workers explore a supplied preview, prepare situations, interpret spoken navigation and attribute feedback to changes. The main app uses a no-op boundary and has tests that reject imports from the optional browser/research code.

This separation keeps the primary companion usable without a handover, a browser agent or an implementation-agent connection.

## Next engineering work

1. Establish a fresh end-to-end live baseline for target loss/recovery, F8, question revisions and final evidence.
2. Preserve desired behavior separately from later reported outcomes in the dialogue contract.
3. Give timely dialogue bounded, timestamped visual facts and measure end-of-speech-to-bubble latency.
4. Package a portable report with annotations and evidence.
5. Test a single builder handoff/review loop before expanding orchestration.
