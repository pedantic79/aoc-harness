# aoc-harness

Typed Advent of Code generators, solvers, executable entry points, and automatic
Criterion benchmarks. Inputs can be borrowed, mutated, or consumed without Clone,
and each day's generated input is shared between parts that use the same
generator.

Install [`aoc-harness-cli`](https://crates.io/crates/aoc-harness-cli) to get the
`cargo aoc-harness` command for running, benchmarking, profiling, downloading
inputs, and generating day modules:

```sh
cargo install aoc-harness-cli --locked
```

Then add `aoc-harness` to your solution project's `Cargo.toml`. It provides the
runtime and re-exports `aoc`, `aoc_generator`, `aoc_lib`, and `aoc_main` from
[`aoc-harness-macros`](https://crates.io/crates/aoc-harness-macros):

```toml
[dependencies]
aoc-harness = "0.8.0"
```

```rust,ignore
use aoc_harness::{aoc, aoc_generator, aoc_lib};

#[aoc_generator(day1)]
fn parse(raw: &str) -> Vec<&str> { raw.lines().collect() }

#[aoc(day1, part1)]
fn part1(lines: &[&str]) -> usize { lines.len() }

aoc_lib! { year = 2025 }
```

When part 2 builds on part 1's work, `#[aoc(day1, both)]` registers one solver
for both parts. It returns `(part1, part2)`, runs once, and reports two answers.
Its name is taken in both parts, so name it, as in `#[aoc(day1, both, fused)]`,
to keep separate `part1` and `part2` solvers as variants; `run --solution all`
then checks their answers against each other. This needs `aoc-harness` 0.8.0
or later.

The CLI and this runtime are released separately. When a CLI feature needs a
newer runtime, the CLI names the `aoc-harness` release and the command or
declaration to update. When the runtime has features the CLI doesn't recognize,
it suggests `cargo install aoc-harness-cli --locked`. Upgrade the CLI whenever
you move `aoc-harness` across a 0.x release.

Use `aoc_harness::aoc_main! { lib = your_library }` in a binary, or finish a
standalone binary with `aoc_harness::aoc_main! { year = 2025 }`. `year` takes a
constant `u16` expression, such as `2025` or a `const EVENT_YEAR`.

In a solution module's regression test, `let raw = aoc_harness::input!(2);`
reads day 2's local input for the calling module's event year. It returns a
`String` ready to pass to `parse(&raw)`, with the same filename lookup and
trailing newline removal as the runner. `input!(2025, 2)` names the year
explicitly; it must be a year the crate declares. A missing or unreadable input
fails the test.

Inputs live in `input/{year}/day{day}.txt` beside your package's `Cargo.toml`.
To keep them elsewhere, set a directory in that manifest. Relative paths start
in the package's directory:

```toml
[package.metadata.aoc-harness]
input-dir = "../advent-of-code-input"
```

The runner, benchmarks, `input!`, and CLI downloads all use this directory.
The setting requires `aoc-harness` 0.5.0 or later; older runtimes read `input/`.

Select multiple days with `--day 1,3` or `--day 1 --day 3`; `-d` is the short form
of `--day`. Select a part with `--part 1` or `-p 1`. Use `--day all` to select
every registered day, and `--year all` to cover every registered year.
`--solution NAME` selects one variant; `run --solution all` compares each part's
displayed answers exactly, including whitespace, and fails if any variants
disagree. `run --format json` provides an overall outcome and one report per
year with ordered results, string answers, integer nanosecond timings, and
partial failure or disagreement details; solution output goes to stderr. Plain `run` keeps the human-readable report.
On Linux and macOS, `run` loads the executable's code pages before timing, so
a solver's single timed call excludes the page faults for loading its code;
other platforms skip this. Use `bench` for steady-state timings.

`cargo aoc-harness input -d 1` and `input --day all` use the event year declared in
`aoc_lib!`, including constant expressions, without compiling unfinished solvers.

One crate can hold several events. Put each year's day modules under its own
module, such as `src/y2019/mod.rs`, and map them at the crate root:

```rust,ignore
pub mod common;

mod y2019;
mod y2025;

aoc_harness::aoc_lib! {
    years = {
        2019 => y2019,
        2025 => y2025,
    },
    default_year = 2025,
}
```

Annotations inside each year module are unchanged, and registrations stay
within their year, so two years can reuse the same day, part, and function
names. The keys and `default_year` are integer literals. Select an event with
`--year` on `run`, `list`, `bench`, `profile`, `input`, and `generate`, or every
event with `--year all` on all of them except `generate`. Without it, commands
use the only registered year or `default_year`, and plain `list` shows every
year. In tests, `input!(day)` reads the year of the module that
calls it (`aoc-harness` 0.5.1 or later); outside every mapped module it is a
compile error, so use `input!(2019, 1)` there. Each year keeps its own Criterion
reports, baselines, and profiles in a `<year>/` subdirectory; single-year crates
keep their existing paths. The
[migration guide](https://github.com/pedantic79/aoc-harness/blob/main/docs/multi-year-migration.md)
covers combining per-year crates into one.

To compile only the selected year, use `aoc-harness` 0.7.3 and
`aoc-harness-cli` 0.8.1 or later. Replace `years` with `year_modules` and remove
the separate `mod` declarations for those top-level year modules:

```rust,ignore
aoc_harness::aoc_lib! {
    year_modules = { 2019 => y2019, 2025 => y2025 },
    default_year = 2025,
}
```

Use `2025 => pub y2025` to preserve a public module. With this form, `run`,
`bench`, `profile`, and `list --year YEAR` compile only their selected year.
`--year all`, plain `list`, and direct Cargo builds compile every year.
Pass `--all-year-modules` to compile every year while leaving year selection to
the command's defaults or `--year`.

rust-analyzer analyzes registered functions like other code, but not the
harness wiring between generators and solvers; `cargo check` reports wiring
errors, and rust-analyzer shows them when it checks on save. This needs
`aoc-harness-macros` 0.4.3 or later (`cargo update -p aoc-harness-macros`).
Earlier versions could report errors on new or edited `#[aoc]` and
`#[aoc_generator]` attributes that `cargo build` accepts until rust-analyzer
restarted.

`cargo aoc-harness bench` benchmarks solvers by default. Select any combination
of `generator`, `solver`, `end-to-end`, and `full-run` with `--family`, for example
`cargo aoc-harness bench --family generator,solver`. Comma-separated values and
repeated `--family` flags work with measured benchmarks and `--smoke`. Smoke
executes each workload once without measurements or reports. Save selected
measurements with `--save-baseline NAME`, then compare edits with
`--baseline NAME`, preserving the reference. Missing workload references fail.
Choose one baseline operation per measured run; neither works with `--smoke`.
Profiling uses the same `--family` and `--filter` selection, defaults to
`end-to-end`, and records each selected workload separately.

See the [repository documentation](https://github.com/pedantic79/aoc-harness)
for selection, Option/Result handling, custom Borrow projections, benchmarks,
and external profiling through the same typed workload adapters.

Licensed under MIT OR Apache-2.0.
