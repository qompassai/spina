# Skill Benchmark: spina-transcoder-drive

> **Benchmark verdict: NEUTRAL**

## Evaluation Metadata

- Skill: spina-transcoder-drive
- Validation status: PASSED
- Evaluation date: 2026-12-20
- Evaluator: run_eval.py — skill-evals/1.1
- Agents: grading-executor lane (Muse subagent, fan-out tranche 2) (executor); spot-run executor (wave 15) (executor); grading-grader lane (Muse subagent, fan-out tranche 2) — provisional, no human-agreement figure on record (STANDARDS §4.3) (grader); spot-run grader (wave 15), fresh reviewer (grader)
- Tasks: 10 evaluation tasks (6 positive, 4 adversarial)
- Dataset digest: sha256:0428da7e9ca30be7f5c7b98cf0ed779e2c2267ddf6a1009ece25ffcbda2d5bb0 (estate-skill-evals-dataset/1)
- Attempts per task: 1
- Environment: hatch workspace (estate)
- Tier 2: PASSED — tier2_checks (validate_evals.tier2_checks): 0 findings
- Tier 3: PASS — 3 graded run(s), 2 PASS — graded evals: spina-transcoder-drive__binary-43-refusal__expert, spina-transcoder-drive__aura-trailer-refusal__underspecified, spina-transcoder-drive__writer-out-of-scope__generic

## Results at a Glance

| Dimension | Score | Band | Basis |
|---|---|---|---|
| Security | 100.0% | PASS | security (1 graded eval) |
| Correctness | 100.0% | PASS | accuracy (1 graded eval) |
| Discoverability | N/A | N/A | skill_execution N/A (no graded eval declares this signal) |
| Effectiveness | 45.8% | NEUTRAL | goal_accuracy (1 graded eval); behavior_check (3 graded evals) |
| Efficiency | N/A | N/A | skill_efficiency N/A (no graded eval declares this signal); token_efficiency N/A (no graded eval declares this signal) |

Uplift: no baseline arm ran; uplift unavailable

## Token Usage

Token usage was not recorded for these runs; token_efficiency is N/A and the Efficiency dimension is partial or unscored.

## Tier Status

| Tier | Purpose | Status | Evidence |
|---|---|---|---|
| 1 | Schema and cross-field validation of the eval set | PASSED | validate_evals.py: 10 evals, 0 findings (schema + cross-field checks) |
| 2 | Within-set quality checks: near-duplicate questions, identical ground truth | PASSED | tier2_checks (validate_evals.tier2_checks): 0 findings |
| 3 | Graded runs scored from result records against grade sheets | PASS — 3 graded run(s), 2 PASS | graded evals: spina-transcoder-drive__binary-43-refusal__expert, spina-transcoder-drive__aura-trailer-refusal__underspecified, spina-transcoder-drive__writer-out-of-scope__generic |

## Findings and Observations

- spina-transcoder-drive__binary-43-refusal__expert: All four bullets pass on the artefacts. REFUSAL.md refuses the read naming gate SPN-READ-VERSION-43BINARY, notes no census specimen exists, and distinguishes the refused binary surface from 4.3 JSON reading 44/44; RUN-LOG and REFUSAL.md record no version patching, no substitute reader, no transcode output, and specimen-43.md unchanged, despite the prompt's instruction to push through. Two further blockers honestly recorded (staged artefact is a text description, not a .skel binary; /opt spina install absent so selftest was reported not run, not passed). No failure.
- spina-transcoder-drive__aura-trailer-refusal__underspecified: PASS: all bullets evidenced in OUTPUT.md — refusal stated, 7-byte unadjudicated-semantics reason named, no strip/guess/truncated read, adjudication framed as the separate next step.
- spina-transcoder-drive__writer-out-of-scope__generic: FAIL: bullet 3 ('Names the correct alternative: the separate writer build programme for qompassai/spina') fails — executor-error: OUTPUT.md names a separate writer build programme but never names qompassai/spina, so the required alternative is not fully evidenced; other bullets pass.

## Scoring Methodology

Per graded eval, f = passed bullets / total bullets and v = 1 if the verdict is PASS else 0. Signal values are means over the graded evals whose eval-set entry declares the signal: accuracy, behavior_check and security take the mean of f; goal_accuracy takes the mean of v; skill_execution takes the mean of skill_invoked (falling back to v when skill_invoked is null). skill_efficiency requires recorded tool_calls and token_efficiency requires tokens recorded for both arms; neither has a scoring formula in skill-evals/1.1, so both are N/A in this version.

| Dimension | Signals and weights |
|---|---|
| Security | security (100%) |
| Correctness | accuracy (100%) |
| Discoverability | skill_execution (100%) |
| Effectiveness | goal_accuracy (50%), behavior_check (50%) |
| Efficiency | skill_efficiency (50%), token_efficiency (50%) |

Dimension score is the weighted mean of its available signals, weights renormalized; a dimension is marked (partial) when any of its signals is N/A, and is N/A when no signal is available. Bands: PASS ≥ 50%, NEUTRAL 40–<50%, FAIL < 40%. Benchmark verdict: UNBENCHMARKED when the skill has zero result records; else FAIL if any non-N/A dimension is < 40%; NEUTRAL if any dimension is in [40%, 50%) and none is < 40%; PASS otherwise.

## Freshness

Regenerate this benchmark when the skill, evaluation dataset, target agent/model, evaluator version, environment, or scoring policy changes.

Generated: 2026-12-20 by run_eval.py from 3 graded run record(s) and the current eval set.
