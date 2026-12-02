# Guided review POC

The native Pulse app can receive implementation handovers, explore a web preview, prepare review situations, collect spoken feedback and return grounded feedback files to the builders. The existing companion, speech, screenshot buffer and F8 drawing remain in place.

## Try the included demo

From `review-poc`:

```powershell
# One-time dependencies, including Chromium
.\setup.ps1

# Keep this terminal running, or run the server as a background process.
..\.venv\Scripts\python.exe -m http.server 8798 --bind 127.0.0.1 --directory examples\guided-demo
```

In another terminal:

```powershell
.\start.ps1 -Paused -Workspace -Handover .\examples\guided-demo\handover.json
```

Pulse explores the local preview before the session. Choose all changes or uncheck a change, then click a prepared scenario. The browser replays its short recipe and stops at a useful review state. A concise prompt appears through the companion's existing chat bubbles. You can then explore normally, talk, or use F8. The script is an agenda, not a restriction on browsing.

The microphone starts only when you explicitly start/resume. Choose the preview browser window in the existing target picker once for this review, so screenshots are not taken from an older review target. Capture scope is never silently broadened.

Finish the session to generate the regular final report. Pulse then prepares builder feedback automatically. The brief also has an **Export feedback for builders** retry button and a **Feedback by change** section. Files stay local; the app does not send messages, create tickets, modify a repository or merge anything.

For an already prepared plan, pass its `review-plan.json` to `-Handover`; no exploration/model calls are repeated just to open it.

## Conversational navigation

While listening, you can ask Pulse to move through the prepared review:

- “Show me the next thing” or “Let’s move on” opens the next selected scenario.
- “Go back” returns through the actual visit history.
- “Go back to the invitation flow” resolves the named change by meaning and opens its most recently visited scenario, or its first scenario if not visited yet.
- “Show that again from the start” replays the current recipe.
- “Stay here” cancels a pending move. A new spoken thought, manual selection, pause or finish also invalidates an old pending command.

Commands use the existing completed-speech dialogue call, with a compact catalog of selected scenario/change IDs and the current scenario. There are no new topic-model calls or screenshots for command recognition. The guided dialogue cadence is 1.5 seconds when fresh completed speech is available, rather than the ordinary seven-second cadence; no requests run on silence or partial speech. The companion receives the prepared guide prompt after a situation opens successfully. The final scenario never wraps or finishes the session automatically.

The model interprets intent; native code resolves and validates destinations. Commands can only replay prepared scenarios in the selected scope. They cannot issue arbitrary Playwright actions or open arbitrary URLs. Product feedback about navigation, quoted labels and hypothetical behavior should not move the browser. Unknown/ambiguous flows can receive a clarification; Pulse cannot invent an unprepared flow.

Navigation waits while F8 drawing or browser work is active. Commands expire ten seconds after dispatch and are canceled if new speech, session epoch, selected scope or manual navigation has made the result stale. Long drawings may therefore require repeating a navigation request after release. Original transcript text is retained. Exact command spans and their execution status are recorded separately and appended as control annotations to the organizer/report/handover, preserving feedback around a command in a mixed utterance.

The generated-only Codex check covers commands, named references, short destination answers, mixed feedback, negation, quoted labels and hypothetical behavior. The latest run passed 15/15 cases: median model-call latency 3.2 seconds, range 2.4–4.5 seconds. These are not microphone-to-browser timings. A separate native-to-Playwright check executed next, named pricing, return to invitations and history-back against the included preview. Live microphone testing remains the next user check.

```powershell
..\.venv\Scripts\python.exe scripts\eval_guided_navigation.py --backend codex --output ..\.pulse\guided-review-demo\voice-navigation-eval.json
$env:PULSE_GUIDED_PLAN = 'C:\path\to\prepared\review-plan.json'
cargo test browser_executes_native_spoken_commands -- --ignored --nocapture
```

## Implementation-agent contract

[Example handover](examples/guided-demo/handover.json) contains a build identifier, preview URL, optional build-marker selector, and changes with stable IDs/revisions, original intent, implementation summary and originating `agent_id`. Several agents can contribute changes to one build.

An agent can drop its handover into an inbox:

```powershell
..\.venv\Scripts\python.exe scripts\review_handover.py receive C:\work\handover.json --output ..\.pulse\review-inbox\build-123
.\start.ps1 -Paused -Workspace -Session C:\work\review-123 -Handover ..\.pulse\review-inbox\build-123
```

An inbox combines the latest received entry for each change ID. It rejects mixed preview origins or build IDs, rather than combining incompatible versions. Use a separate inbox for each build. A single handover file is also supported.

The originating agent can wait for the result:

```powershell
..\.venv\Scripts\python.exe scripts\review_handover.py wait C:\work\review-123 --agent builder-invitations --timeout 1800
```

This returns a JSON `feedback_ready` result with the matching agent packet. Without `--agent`, it returns the full feedback packet. It waits for a completion receipt written after all packets are ready. A timeout leaves the saved review intact.

Output under `<session>/implementation-handoff/`:

- `feedback.json` and `feedback.md`: the complete review feedback, build and change revisions, source quotations, selected evidence, actual Q&A and unassigned work.
- `agent-<hash>.json`: feedback relevant to one builder, with its necessary source statements. Shared items retain the same feedback IDs across packets.
- `evidence/`: the cited screenshots, using relative paths in Markdown.
- `ready.json`: local completion receipt for the caller.

Visiting a scenario or remaining silent never marks a change accepted. Unrelated ideas and ambiguous targets remain explicitly unassigned. Failed preparation and unsuccessful script replays are surfaced in preparation notes.

## What is implemented

- Bounded model-guided Playwright exploration, using actual ARIA snapshots and screenshots. Models return constrained navigation data, not executable code.
- Short scenario recipes, with exact accessible role/name locators. Recipes are independently replayed before being presented as ready. “Verified” means the view could be reached, not that the feature is correct.
- Full/subset selection, including a repair pass when a change lacks an independently scoped scenario.
- A separate, isolated Chromium window for the review. No browser extension is required for its DOM context.
- Time-stamped URL, DOM, prompt, scenario and build observations. Unchanged observations coalesce; long gaps are not treated as continuous observation. The active scenario is only a hint when attributing feedback.
- Browser work on a background process. Context polling stops while paused or drawing with F8; there are no new Windows accessibility scans on the drawing path.
- Final semantic attribution from original speech, temporal context, the preliminary report, actual Q&A and up to six selected screenshots. Unknown source IDs, invented quotes, out-of-scope change IDs and uninspected attachments fail validation before feedback is written.
- Declared preview-origin restrictions. When a build marker is supplied, a mismatch prevents a builder export. Without a marker, the output records that the build was not verified.
- The reviewer's configured model connection controls preparation and attribution. A builder-supplied plan cannot change that preference. CLI `--backend` is an explicit caller override. Codex preparation/attribution currently reuse the provisional Astra organizer/report profiles; these new tasks have not had a broad model evaluation.

## Validation and limits

The generated two-change preview was explored with Codex and Playwright. Three scenarios replayed successfully: a stale invitation confirmation, an existing-member response and annual-price clarity. The agent discovered the stale confirmation during exploration; it was not listed as a known bug in the handover.

A generated spoken-review check correctly attributed five items: invitation feedback, pricing feedback, a reference back to invitations while pricing was open, a shared spacing concern and unrelated future work. It produced two builder packets. Offline tests cover origin/build boundaries, independent replay, temporal gaps, scope and quote validation, provider preference, completion receipts and the persistent browser protocol.

Native checks confirmed subset selection and actual headed-browser playback. Existing drawing and capture code is unchanged; a new frame-time benchmark was not run. Live microphone behavior uses the existing speech pipeline and still needs a real user session with this workflow.

This POC targets small, unauthenticated web previews with synthetic/test data. It does not provision application data, authenticate to arbitrary apps, handle iframe/new-tab workflows, discover changed code from Git, or provide a durable multi-agent job runner. Browser contexts are isolated; backend data is not automatically sandboxed. Build markers check a declared version, not deployment provenance. Larger handovers may exceed the six-script/twelve-turn preparation budget; uncovered changes are reported rather than considered reviewed.

Preparation evidence and model-call metadata are saved beside the prepared plan. User-session evidence remains in the session folder. The checked-in demo contains only generated data.
