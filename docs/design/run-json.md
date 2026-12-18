# JSON output for `run`

Implemented.

`cargo aoc-harness run --format json` will emit one JSON report on standard
output. Plain `run` keeps its human-readable output. The first consumer is the
[2025 validation script](../../scripts/validate_2025.py), which currently parses
terminal output with a regular expression that accepts only unsigned numeric
answers from unnamed implementations.

## Report contents

The report wraps one report per event year:

```json
{ "outcome": "success", "years": [ { "year": 2025, "outcome": "success", "results": [], "totals": {}, "failure": null, "disagreements": [] } ] }
```

A single-year run reports that year alone in `years`; `--year all` reports each
covered year in ascending order. The top-level `outcome` is `failed` when any year
failed, otherwise `disagreement` when any year disagreed, otherwise `success`. A
failed solution stops the run, so later years are absent; a disagreement does not.
Runtimes before `aoc-harness` 0.6.0 emit the single-year report without the wrapper.

Each year's report:

- Include the event year and an ordered result for each completed implementation.
  Each result identifies the day, part, and variant and includes the displayed
  answer as a string. Preserve whitespace and line breaks, including in answers
  that look like numbers. A solver for both parts has one result per reported
  part; see [Solve both parts with one solver](both-parts.md#reports).
- Report per-result generator and solver durations and run totals in integer
  nanoseconds. Format each answer once, as soon as its solver finishes, and
  leave that time out of the full-run total. Serialize the report after the
  run. Since `aoc-harness` 0.7.0, `generator_shared` marks a result whose input
  was generated for an earlier solver of the same day; its `generator_ns` is 0, so
  totals count each generation once.
- Include the run outcome. On a generator or solver error, report the completed
  results and identify the failed implementation and phase. A panic is reported
  the same way with a `null` phase, because the runner cannot tell whether the
  generator or the solver panicked. With `--solution all`,
  include any [variant disagreements](variant-agreement.md). The exit status follows
  the same rules as the human-readable run.
- Keep build messages, download progress, and output printed by solution code
  separate from the JSON report so a script can parse stdout directly.

## Validation

Update the compatibility script to read actual answers from the report by day
and part. Exercise a named variant, a negative answer, a multiline answer,
and a partial run. A solver that prints a diagnostic should still produce a
parseable report.
