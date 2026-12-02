# Evaluation lab

This directory exposes the role-evaluation machinery, the actual role rubrics,
portable generated cases and qualified historical aggregates. It complements the
offline application contracts; it does not turn CI into a paid model benchmark.

## Start without an account or API calls

After `./setup.ps1`, construct the generated five-role corpus:

```powershell
.\.venv\Scripts\python.exe evals/role_eval.py generated .pulse/evals/studio
.\.venv\Scripts\python.exe -m pytest evals/tests -q
```

The generated phase copies the public Studio fixture, hashes it and constructs
15 cases: three topic, six dialogue, two visual, two organizer and two independent
report attempts. Cases explicitly cover topic switches, corrections, appropriate
silence, a missing replacement price, a revised answer and an outcome that must
not replace an earlier expectation. Their authored checks are guidance for the
judge/human reviewer, not extra hints supplied to the candidate model.

## Live candidate execution is separate

The harness uses the production prompts, schemas, validators, report retrieval
and signed-in Codex transport. Candidate model IDs are explicit. It uses account
allowance and sends the selected corpus to the signed-in connection. Choose
models that are actually available to that account; historical names below are
configuration examples, not current availability guarantees.

```powershell
# Pick one available model for a small first run:
.\.venv\Scripts\python.exe evals/role_eval.py generated .pulse/evals/studio-sol --models gpt-6-sol
.\.venv\Scripts\python.exe evals/role_eval.py run .pulse/evals/studio-sol

# Judge only after candidate outputs exist. This also makes model calls:
.\.venv\Scripts\python.exe evals/role_eval.py judge .pulse/evals/studio-sol --judge-model gpt-6-astra
.\.venv\Scripts\python.exe evals/role_eval.py summarize .pulse/evals/studio-sol
```

Use `--models model-a,model-b` when preparing a run to compare candidates. The
manifest preserves that list for child workers and later phases. Outputs stay
under ignored `.pulse/evals/`, with first-pass failures separate from longer
quality retries. `--help` lists the historical phases, including native topic
freshness replay and selected consistency checks. The predeclared historical
`repeat`/`cross` subsets refer to the original recording IDs; they are not a
generic repeat suite for every new corpus.

An advanced `freeze` phase snapshots an existing full review's event logs and
accepted organizer history. It hashes the source and writes a separate immutable
input corpus. It needs the complete local recording artifacts; the public Studio
UI sample is intentionally not presented as one of those historical recordings.

## Rubric and failure policy

[`rubric.json`](rubric.json) defines a 0–4 scale, role-specific dimensions and
five consequential hard failures. Any such failure overrides a good mean score:

- invented requirement or choice;
- wrong question/answer linkage;
- contradiction of an explicit correction;
- misleading visual evidence;
- consequential feedback lost.

Topic judgments assess current focus and switching rather than exact title
wording. Dialogue judgments reward useful clarification and appropriate silence.
Visual judgments inspect pixels and coordinate grounding. Organizer/report
judgments inspect intent, rationale, corrections, Q&A and evidence relevance.

Candidate identity and timing are withheld from the judge, with deterministic
shuffling. Judge outputs need manual spot-checking; an independent judge and
repeat runs were used in the historical evaluation. A fixed-input replay does
not invent user responses to questions a candidate might have asked.

## Measurements

Each candidate records delivery status, wall-clock completion, per-stage calls,
input/output/reasoning tokens, cache reads and model reroutes. Reports include
bounded visual retrieval. First-pass delivery and retry-based semantic assessment
remain distinct. Successful-call latency and all-attempt latency are both kept.

The Codex account route reports `cost_usd=null`: subscription quota is not free
or an inferred API invoice. Older API experiments have separate dollar figures.
Do not compare them as if they were the same billing environment.

## Published results

| Artifact | What it contains |
| --- | --- |
| [`results/model-roles-20261107.json`](results/model-roles-20261107.json) | Historical role/model scores, first-pass completion, failures, latency and token/cache totals |
| [`results/model-roles-20261107.csv`](results/model-roles-20261107.csv) | The same original tabular model-role measurements |
| [`results/consistency-20261107.json`](results/consistency-20261107.json) | Aggregate finalist repeat measurements |
| [`results/experiments.json`](results/experiments.json) | Aggregate prompt/context/report comparisons and their provenance |
| [`results/provenance.json`](results/provenance.json) | Source artifact hashes and publication scope |

Read [the findings and limitations](../docs/evaluation.md) alongside these files.
Historical inputs, candidate outputs containing speech, judge rationales quoting
private evidence and real screenshots are not published. Aggregate model scores
are reproducible summaries of the historical measurements, not independently
rerunnable benchmarks without that corpus. No new live evaluation is implied by
the public generated suite or the CI badge.
