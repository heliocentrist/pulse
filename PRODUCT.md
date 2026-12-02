# Product scope

## Main deliverable: feedback companion

The user chooses a screen, window or browser tab and talks through what they see.
Pulse listens, keeps speech aligned with visual evidence, offers concise topic cues
and occasional clarifications, and produces useful notes for follow-up work.

The core flow is **start → choose target → talk and optionally draw → inspect the
live brief/transcript → finish → review/export the final report**. Starting, pausing,
finishing and beginning a new review stay explicit. The compact native companion,
F8 drawing, screenshot receipt, readable evidence viewer, durable Q&A and final-report
quality are product work, not experiments.

The installed baseline retains the compact visual observer, 960px model-image
policy, separate fast topics/completed-speech dialogue, a periodic append-only
organizer, and final synthesis from the complete narration with selected evidence
retrieval. Its current model policy remains provisional; restructuring does not
claim to fix the known dialogue consistency or latency limits.

## Optional next direction: guided reviews

An implementation agent supplies a handover. Pulse explores its preview, prepares
scenarios, lets the user select changes, guides a spoken review and returns feedback
attributed to those changes. Spoken next/back/named-flow navigation belongs here.

This is a separately built/tested prototype. It is not an obligatory step in the
feedback product, and main-app users do not need a handover, browser exploration,
Playwright, or an implementation-agent connection.

## Evaluation and research

The public role harness, generated corpus, rubric and aggregate results are in `evals/`.
The findings and their limitations are documented in `docs/evaluation.md`. Original
private recordings, raw prompts and superseded runtime experiments stay local.

## Proposed next directions

Live handoff to an implementation agent, revision-aware development sessions,
meeting system audio and fine-tuned small models are exploration targets. They
are not shipped capabilities of the main companion. The next product milestone
is a reliable review-to-implementation loop with preserved intent and evidence.
