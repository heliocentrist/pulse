# Evaluation notes

The architecture was developed through saved-session replays, generated edge cases, offline contracts and direct native UI checks. This page summarizes useful findings without publishing private narration, screenshots, prompts or raw provider logs.

All figures below describe historical November 2026 experiments. They are neither current-provider price promises nor production latency guarantees. Raw recordings are intentionally excluded, so the historical corpus cannot be reproduced from this public repository alone. The code and generated contract fixtures can be inspected and tested independently.

## Prompt caching: preserve accepted history

A paired comparison held 19 recorded organizer batches, initial visual candidates, image resolution, models and privacy settings fixed. Each arm evolved through the native applier. The append-only version persisted accepted deltas and immutable evidence rather than rewriting the whole prompt each turn.

| Organizer metric | Previous structure | Accepted append-only history |
| --- | ---: | ---: |
| Calls | 19 | 19 |
| Recorded API cost | $0.79689 | $0.38944 |
| Input tokens, including cached reads | 377,361 | 921,378 |
| Cached-input share | 9.35% | 90.29% |
| Median API time | 4.422 s | 4.296 s |

The lesson was economic rather than a latency win: more total input tokens can cost less when the prefix is stable and cached. Quality was not perfect in either arm. The finding supports accepted append-only history, not a universal saving or the old cleanup implementation used elsewhere in that experiment.

## Event consolidation: less duplication helps, but isn't sufficient

Across 18 fixed organizer batches from three reviews, consolidation reduced event JSON by 49.3%, input tokens by 35.0% and organizer-only API cost by 29.8%. It did not demonstrate a latency improvement. Representation changes still needed checks for retained intent and evidence.

## Final report: synthesize from source instead of repeatedly repairing a draft

In one recorded ending, a five-call cleanup/summary sequence recorded $0.165695 and 42.532 s; a two-call direct report recorded $0.025463 and 10.812 s. The simpler report used full narration, Q&A, preliminary topics and selected screenshot retrieval.

That run had warm-cache and single-recording limitations. It motivated a simpler failure surface, not a claim that two calls always suffice. The current retrieval loop can make additional bounded calls, and referenced screenshots must be inspected before acceptance.

## Model routing

The Codex role evaluation compared four profiles on one approved real recording plus generated edge cases. It covered topic labels, dialogue, visual grounding, organization and reports, including repeat and independent/manual checks.

The installed provisional profiles were Sol/low for topics, dialogue and vision; Astra/medium for organizer/report. Model names are configuration under evaluation, not an instruction to choose the account's current default or a claim that these remain the best available models.

Selected successful-call p95 values were 4.56 s for topics, 9.72 s for dialogue, 6.09 s for vision and 12.50 s for organizer. These exclude failed calls and do not include the full microphone-to-screen path. Only two reports per candidate were evaluated.

Material failures remained:

- A later outcome could overwrite an earlier answered expectation, even with valid quotations and a good average rubric score.
- One organizer batch omitted a scope choice that final synthesis later recovered.
- Plausible visual captions could accompany incorrect region coordinates.
- Topic freshness could fail even when the eventual label was semantically reasonable.

These findings are why the role policy is explicitly provisional. The full report should not be used to claim that the live dialogue gate has passed.

Codex returned subscription usage, not per-request USD charges. The recorded token totals consume account allowance; unknown dollar cost is not zero cost.

## Richer visual context was not automatically better

A later comparison used four recordings, 33 batches per strategy and 12 final reports. It compared a compact visual observer with a richer versioned scene map and a scene-map/crop variant. Speech batches, dispatch timestamps and visual candidates were fixed.

| Whole organizer service metric | Compact observer | Scene map | Scene map + crops |
| --- | ---: | ---: | ---: |
| Median | 23.5 s | 39.4 s | 39.9 s |
| p95 | 34.0 s | 46.9 s | 48.0 s |
| New image attachments | 134 | 128 | 133 |

The richer variants did not show a material final-report coverage gain. They generated more visual text, and the per-process Codex transport serialized model work. Only eight of the crop strategy's 89 newly considered frame plans used regional crops. A conservative pixel-difference box often grew too large around scrolling or distant changes.

Only 8 of 154 historical captures had UIA snapshots, and none had DOM snapshots. This corpus cannot establish the value of production-quality accessibility/DOM capture. The default therefore stays compact; more detailed scene maps are not imported by the main worker.

## What the repository checks prove

Offline tests cover source/revision checks, question history, accepted organizer deltas, bounded visual retrieval, image sizing, speech timing, target identities and separation of the optional prototype. Native tests also exercise ring limits, drawing commits, placement/animation state and lifecycle transitions.

They do not prove microphone quality, useful interruption timing, capture reliability in every application or a correct final interpretation. Live tests are explicit and opt-in. The generated UI demo is a rendering fixture, not evidence that a model produced its content.

## Next evaluation

Use a fresh review with window changes, a short-lived menu, F8 drawing, an ambiguous request, an answer and a later revision. Score:

- retention of explicit requests, rationale, uncertainty and corrections;
- question usefulness, missed clarifications and unnecessary interruptions;
- correct distinction between desired behavior and a reported outcome;
- evidence relevance and preservation of annotations;
- end-of-speech-to-visible-bubble p50/p95;
- total worker/token usage, including observers and failed attempts;
- whether a builder can act on the resulting package without another explanation.

Hold out whole sessions/products when comparing or tuning models. Do not let future speech leak into a live question or topic test, and do not replace hard-failure analysis with an average score.
