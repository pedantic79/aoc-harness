# Solve both parts with one solver

Implemented in `aoc-harness` 0.8.0 and `aoc-harness-macros` 0.5.0.

Part 2 often continues from part 1's work: the same search, simulation, or
flood fill, followed by more. Separate solvers repeat that work or move it into
the generator. `#[aoc(dayN, both)]` registers one solver that returns both
answers:

```rust
#[aoc(day5, both)]
fn solve(grid: &Grid) -> (usize, u64) {
    let seen = flood(grid);
    (seen.len(), extend(&seen))
}
```

## Registration

- `both` takes the part position. The optional name and the options
  `default`, `generator`, `bench_input`, and `input` work as for one part.
- The return value, after unwrapping one outer `Result` or `Option`, is a
  2-tuple. Each element implements `Display + 'static`, and the two types may
  differ. A tuple alias works. `output = "value"` is rejected, since the tuple
  must be split.
- The runtime represents the solver with `Solution::part == BOTH` (0) and
  returns its answers in `Invocation::answers`, part 1 first.

## Identity and defaults

A `both` registration takes its name in part 1 and in part 2. It collides with
a separate solver of either part that has the same name, unnamed included, and
the error suggests naming one of them.

Default selection runs per part as before (explicit `default`, then the
unnamed solver, then the only one), with a `both` solver counted as a candidate
of each part. A `default` on it applies to both parts. When both parts select
the same `both` solver, it runs once and reports two answers. When it wins one
part only, it runs for that part and its other answer is discarded.

`Registry::select` returns `Selected` values: the solution and the parts it
reports. Results are ordered by day, first reported part, and name.

## Generators

A `both` solver matches only generators that serve every part:
`(day, _, name)`, then `(day)`. `generator = alpha` matches `(day, _, alpha)`.
`#[aoc_generator(day, both)]` is rejected because `(day)` covers it. Input
sharing is unchanged.

## Reports

| Situation | Behavior |
| --- | --- |
| Human `run` | One line per reported part, then one timing block labelled `runner (parts 1+2)` |
| `--part N` | Reports part N only; the timing covers both parts' work |
| `--solution all` | Runs each `both` variant once and compares its answers with every variant of each part |
| JSON `results` | One row per reported part with `"combined": true`; the first row carries the timings and the rest report 0, so rows add up to the totals |
| JSON `failure` | The first selected part, with `"combined": true` |
| Messages | `day 5 parts 1+2 [fused] solver: ...` |
| `list` | `day 5 parts 1+2 [fused]`, with `(selected default for part 2)` when it is the default for one part only |
| Benchmarks and profiles | `solver/day5/both/fused` and `end-to-end/day5/both/fused`; `--part` includes them |
| Describe protocol | One entry per reported part, `part` 1 or 2, plus `combined`, so earlier CLIs still accept the plan |

For example, with `fused` as the default for both parts:

```text
Day 5 - Part 1: 4361
Day 5 - Part 2: 467835
	generator: 182.4µs,
	runner (parts 1+2): 1.317ms
```

## Compatibility

`Solution`, `Invocation`, `ExecutionPlan`, `Registry::select`, and
`share_input` change shape, so the runtime moves to 0.8.0. The macros generate
code for that runtime and move to 0.5.0, which keeps `cargo update` from
pairing them with runtime 0.7. The CLI needs no behavior change; it updates
its runtime dependency.
