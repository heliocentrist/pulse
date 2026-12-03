<p align="center"><img src="docs/assets/pulse-mark.svg" width="64" alt="Pulse"></p>

<h1 align="center">Pulse</h1>

<p align="center"><strong>Talk through what you see. Keep the intent, context and evidence together.</strong></p>

<p align="center">
  <a href="https://github.com/heliocentrist/pulse/actions/workflows/checks.yml"><img src="https://github.com/heliocentrist/pulse/actions/workflows/checks.yml/badge.svg" alt="Windows Checks"></a>
  <a href="https://github.com/heliocentrist/pulse/actions/workflows/macos.yml"><img src="https://github.com/heliocentrist/pulse/actions/workflows/macos.yml/badge.svg" alt="macOS Checks"></a>
  <img src="https://img.shields.io/badge/platform-Windows_11_%7C_macOS_15%2B-35383e" alt="Windows 11 and macOS 15+">
  <img src="https://img.shields.io/badge/native-Rust_%2B_egui-35383e" alt="Rust and egui">
  <img src="https://img.shields.io/badge/status-working_prototype-f77518" alt="Working prototype">
</p>

Pulse is a native desktop companion for reviewing software, prototypes and documents by speaking. It keeps narration aligned with screenshots and drawings, follows the current topic, asks occasional clarifying questions, and turns a review into an evidence-linked brief.

The goal is to make giving useful feedback feel like talking to a thoughtful teammate. The implementation explores what that takes: temporal grounding, low-latency interaction, bounded visual memory and careful preservation of decisions as a conversation evolves.

![The native Pulse report, populated with generated demo feedback and screenshots](docs/assets/report-overview.png)

*Actual native UI with generated example content. No private review recordings are included in this repository.*

<details>
<summary>See the timestamped transcript and attached screens</summary>

![Generated transcript, screenshots and a clarification in the native Pulse app](docs/assets/transcript.png)

</details>

## The experience

1. **Choose the subject.** Select a window, screen or browser tab from a thumbnail picker.
2. **Talk naturally.** The compact, draggable companion follows the review while staying out of the way.
3. **Point when it helps.** Hold **F8** on Windows (or **`§`** on macOS; configurable via `--draw-key`), draw on the captured view, then release to save it with the surrounding speech.
4. **Keep the thread.** Topic and question bubbles provide lightweight feedback. Open the folder to see the live brief and transcript.
5. **Finish with something useful.** Review the final brief, Q&A and attached evidence; copy or export Markdown for a teammate or implementation agent.

The app opens on a review library. Microphone capture begins only after selecting a target and starting a review. Stop opens the report and hides the companion.

## Why this is interesting

- **Visual context without recording a video.** A speech-gated, bounded local buffer retains changed views. Timestamped retrieval promotes relevant frames into saved evidence.
- **A native interaction surface.** Rust/egui renders the companion, animated panels and screenshot viewer. Windows capture, accessibility events and a browser bridge provide context.
- **Two speeds of reasoning.** Short topic/dialogue calls serve the conversation; a slower organizer maintains the brief. Final synthesis can inspect selected original screenshots.
- **Evidence-backed state changes.** Model proposals pass through local schema, source-quote and revision checks before updating the brief or question ledger.
- **Measured trade-offs.** Fixed-batch experiments informed prompt caching, visual context compression and report generation. Findings include failures and limits, not just averages.

Read the [engineering notes](docs/architecture.md), [evaluation lab](evals/README.md) and [findings](docs/evaluation.md) for the implementation decisions and what remains unresolved.

## Evaluations are part of the project

The [evaluation lab](evals/README.md) contains the five-role harness, exact rubrics, 15 generated public cases, blinded candidate judging, first-pass/retry separation and machine-readable historical results. It uses production prompts, schemas and validators rather than a disconnected benchmark prompt.

| Historical comparison | Observed result | Engineering decision |
| --- | --- | --- |
| Accepted append-only history, 19 paired batches | Organizer API cost $0.797 → $0.389; cache-read share 9.35% → 90.29% | Adopt stable accepted history; do not claim a latency win |
| Compact visual context vs richer maps, four reviews | Organizer median 23.5 s → 39.4 s, without material report-quality gain | Keep compact observations as the default |
| Direct final synthesis, one recorded ending | 5 calls / 42.5 s → 2 calls / 10.8 s | Replace repeated cleanup with source-based synthesis and bounded retrieval |

These are scoped observations from different experiments, not interchangeable benchmarks or current price guarantees. The model-role comparison also exposed answer-preservation and grounding failures despite high average scores. [Results and caveats](docs/evaluation.md) · [aggregate JSON/CSV](evals/results) · [role rubric](evals/rubric.json).

## Run it

Pulse builds natively from the same repository on **Windows 11** (primary target) and **macOS 15+ Apple Silicon** (developer prototype).

### Requirements

- **Windows 11**: Rust stable with MSVC build tools, Python 3.12, and [uv](https://docs.astral.sh/uv/getting-started/installation/).
- **macOS 15+ (Apple Silicon)**: Xcode Command Line Tools, Rust stable, Python 3.12, and [uv](https://docs.astral.sh/uv/getting-started/installation/). See [macOS setup](docs/macos-setup.md) for permissions, signing and shortcut notes.
- A microphone for live reviews.

### Setup, demo and live review

| Step | Windows (PowerShell) | macOS (bash/zsh) |
| --- | --- | --- |
| Clone & setup | `.\setup.ps1` | `bash setup-macos.sh` |
| Credential-free demo | `.\demo.ps1` (`-View Companion`) | `bash demo-macos.sh` (`companion` / `drawing`) |
| Configure keys locally | `Copy-Item feedback-app/.env.example feedback-app/.env` | `cp feedback-app/.env.example feedback-app/.env` |
| Start a live review | `.\start.ps1` | `bash start-macos.sh` |

The generated demo opens a completed review in the real native app without credentials, audio capture or model calls. It is copied to ignored local storage before launch; the checked-in example stays unchanged. This is a visual demonstration, not a simulated model-quality result.

The initial API route uses OpenRouter for model calls and AssemblyAI for speech. The optional Codex route uses an existing local ChatGPT sign-in (`codex login`) and a provisional, evaluated role policy. Speech still requires AssemblyAI. Pulse does not silently substitute another provider when the configured connection fails. See [connection and capture setup](feedback-app/README.md) and [macOS developer setup](docs/macos-setup.md).

## Architecture at a glance

```mermaid
flowchart LR
    User[Speech and hold-to-draw] --> Native[Native companion]
    Native --> Speech[Streaming transcription]
    Native --> Buffer[Speech-gated visual buffer]
    Speech --> Timeline[Timestamped review evidence]
    Buffer --> Timeline
    Speech --> Fast[Topic and dialogue workers]
    Fast --> Bubbles[Topic cues and Q&A]
    Bubbles --> Timeline
    Timeline --> Observer[Cached visual observations]
    Observer --> Organizer[Append-only live organizer]
    Organizer --> Brief[Live brief]
    Timeline --> Report[Final synthesis and image retrieval]
    Brief --> Report
    Report --> Export[Report and Markdown export]
```

The native UI owns capture scope, timestamps and accepted session state. Python workers propose semantic updates. Original narration and images remain available even if a model result fails validation.

## Project map

| Location | Responsibility |
| --- | --- |
| [`feedback-app/src`](feedback-app/src) | Native UI, OS platform facade (`platform/{windows,macos}.rs`), hold-to-draw, temporal evidence and session state |
| [`feedback-app/native`](feedback-app/native) | In-process macOS AppKit / ScreenCaptureKit / Carbon bridge (compiled on macOS only) |
| [`feedback-app/scripts`](feedback-app/scripts) | Speech, visual observation, conversation, organizer and report workers |
| [`feedback-app/tests`](feedback-app/tests) | Offline model-contract and pipeline tests |
| [`feedback-app/browser`](feedback-app/browser) | Optional Chrome/Edge tab-context extension and native messaging |
| [`prototypes/guided-review`](prototypes/guided-review) | Separately built handover, exploration and spoken-navigation prototype |
| [`examples/review-demo`](examples/review-demo) | Generated sample review, transcript and visual evidence |
| [`evals`](evals) | Role evaluation harness, generated cases, rubrics and historical aggregates |
| [`docs`](docs) | Architecture, evaluation findings and screenshots |

The primary app does not depend on Playwright or the guided-review prototype. Private experiment inputs, recordings and the earlier job-runtime exploration are kept outside the published source tree.

## Build and test

**Windows (PowerShell):**

```powershell
.\build.ps1                    # Main native app
.\build.ps1 -Release           # Release build
.\test.ps1                     # Main native and Python checks
.\test.ps1 -Target Evals       # Offline evaluation-harness checks

.\setup.ps1 -Target Guided     # Optional browser dependencies
.\test.ps1 -Target Guided      # Optional prototype checks
```

**macOS (bash/zsh):**

```bash
bash build-macos.sh            # Rebuild and sign .pulse/build/Pulse.app
bash build-macos.sh --release  # Release build
bash test-macos.sh             # Main native, Python and eval checks
```

`cargo test` selects the feedback app; `cargo test --workspace` checks both native packages on Windows (the optional guided prototype is Windows-only). Live provider tests are opt-in. The guide suite also exercises Chromium against a local test server; `setup.ps1 -Target Guided` installs that browser. CI runs these suites without credentials or a microphone. See [CONTRIBUTING.md](CONTRIBUTING.md), [AGENTS.md](AGENTS.md) and [macOS status](docs/macos-port-status.md).

## Status and limitations

This is a working research prototype, not a production release. The native flow and offline contracts are implemented, but:

- Useful question timing and answer preservation still need stronger live validation. Later outcomes can be mistaken for revisions to earlier expectations.
- Accessibility/DOM support exists, but the recorded evaluation corpus contains little semantic capture data.
- Model/provider availability and latency vary. The Codex role policy is provisional and may require reevaluation as its model catalog changes.
- Markdown exports currently reference session-local images. Portable, annotation-preserving handoff needs more work.
- Meeting system audio, live dispatch to implementation agents and small-model fine-tuning are **future work**.

The optional guide explores the next loop: an implementation agent supplies a handover, Pulse prepares review scenarios, and feedback is attributed to the relevant change. It remains separate from the main deliverable.

## Data and dependencies

Reviews and settings live locally under ignored `.pulse/`; keys belong in ignored `feedback-app/.env`. During a live review, audio is streamed to the speech provider and selected narration/images go to the configured model connection. Local storage does not imply offline inference. The application does not persist raw microphone audio.

The repository includes font and vendored-library licenses in their original locations. See [third-party notices](THIRD_PARTY_NOTICES.md).
