# aoc-harness-cli

This package contains the `cargo-aoc-harness` executable, which Cargo exposes as
`cargo aoc-harness`. It runs and lists solutions from annotated Advent of Code
libraries, provides Criterion benchmarks and profiling, downloads inputs, and
generates day modules.

Install the CLI from [crates.io](https://crates.io/crates/aoc-harness-cli):

```sh
cargo install aoc-harness-cli --locked
```

Use [`aoc-harness`](https://crates.io/crates/aoc-harness) in your solution
project's `Cargo.toml`:

```toml
[dependencies]
aoc-harness = "0.8.0"
```

It provides the runtime and re-exports `aoc`, `aoc_generator`, `aoc_lib`, and
`aoc_main` from [`aoc-harness-macros`](https://crates.io/crates/aoc-harness-macros).
Import these macros through `aoc_harness` in your solution code.

The CLI and the runtime are released separately. Before a command uses a
runtime feature, such as `--year`, `--download`, or profiling, the CLI asks the
compiled runtime what it supports. If the runtime is too old, the error names
the first `aoc-harness` release with the feature, your manifest and the version
it uses, and a fix, such as `cargo add aoc-harness@0.5.0 --manifest-path <path>`
for a crates.io dependency. If the runtime needs a newer CLI, or supports
features this CLI doesn't recognize, the CLI asks you to run
`cargo install aoc-harness-cli --locked`. Upgrade the CLI when you move
`aoc-harness` across a 0.x release. Runtimes before 0.6.0 receive `--day all`
and `--solution all` as `--all-days` and `--all-solutions`; `--year all`, and
`--day all` with `--part`, need 0.6.0.

Run `cargo aoc-harness --help` for commands. `input` downloads inputs, and `run`,
`bench`, and `profile` download missing ones for the selected days unless given
`--no-download`, `--input`, `--offline`, or `CARGO_NET_OFFLINE=true`. Downloads
share the user-managed `$HOME/.adventofcode.session` raw token file with aoc-cli.
Personal input files should stay out of Git. `input -d 1` and `input --day all`
use the selected package's `aoc_lib!` year, even when downloading in a later calendar year, without compiling
unfinished solvers.

A crate that registers several events with `aoc_lib! { years = { 2019 => y2019,
2025 => y2025 }, default_year = 2025 }` selects one with `--year` on `run`
(including plain `cargo aoc-harness`), `list`, `bench`, `profile`, `input`, and
`generate`, and every event with `--year all` on all of them except `generate`.
Without it, commands use the only registered year or `default_year`;
with several years and no default, they list the registered years and ask for
one. The wall clock never picks the year. Plain `list` shows every year, and
`list --year` narrows it. `--year` must name a registered year, including in
single-year crates, where it must match the declared year. An unknown year is
rejected before credentials are read, inputs are downloaded, or source files
are written. `--year` requires an `aoc-harness` 0.5.0 or later runtime; with an
older one, the CLI names the upgrade. `input --year 2019 --day all` downloads only
that event's released days. `--year all` covers each registered year in order
and keeps the usual day default, so `run --year all --day all` runs everything;
years that don't register a requested day are skipped. It requires an
`aoc-harness` 0.6.0 or later runtime. The
[migration guide](https://github.com/pedantic79/aoc-harness/blob/main/docs/multi-year-migration.md)
covers combining per-year crates, including an `add-day` recipe that takes a
year.

With CLI 0.8.1 and `aoc-harness` 0.7.3 or later, a library can opt in with
`aoc_lib! { year_modules = { 2019 => y2019, 2025 => y2025 }, default_year = 2025 }`.
The macro declares those top-level modules. `run`, `bench`, and `profile`
compile the default or requested year. `list --year YEAR` compiles that year,
and `--year all`, plain `list`, and direct Cargo builds compile every year.
Edits in an excluded year leave a warm build fresh. `input` and `generate` use
the source declaration without compiling solutions.

Use `--all-year-modules` on `run`, `bench`, `profile`, or `list` to compile all
years while keeping the command's usual year selection. For example,
`cargo aoc-harness --all-year-modules --year 2019 -d 1` compiles all years and
runs Day 1 of 2019.

Inputs are saved to `input/{year}/day{day}.txt` beside the solution package's
`Cargo.toml`. Set `input-dir` in that manifest to keep them elsewhere, for
example in a private repository. Relative paths start at the manifest, not the
invocation directory, and `run`, `bench`, `profile`, and `input!` read from the
same place:

```toml
[package.metadata.aoc-harness]
input-dir = "../advent-of-code-input"
```

The solution package needs `aoc-harness` 0.5.0 or later for `input-dir`; older
runtimes keep reading `input/` even though the CLI downloads to the configured
directory.

`cargo aoc-harness generate -d 2` creates `src/day02.rs` and adds `mod day02;`
before `aoc_lib!` in `src/lib.rs`. In a multi-year crate, `generate --year 2019`
writes `src/y2019/day02.rs` and declares it in the year's module
(`src/y2019/mod.rs` or `src/y2019.rs`). New module names use two-digit day
numbers, unless the library root, or the year's module in a multi-year crate,
already declares only unpadded single-digit modules such as `mod day4;`. Days whose declaration and file already match are skipped;
an undeclared day file or a mismatched declaration stops generation before
anything is written. Add `--dry-run` to preview the changes.

rust-analyzer picks up a generated day without a restart when the solution
project uses `aoc-harness-macros` 0.4.3 or later; run
`cargo update -p aoc-harness-macros` to get it.

Save a UTF-8 starter module at `templates/day.rs` in your solution package.
`cargo aoc-harness generate -d 4` picks it up automatically, replacing `@DAY@`
with `4` and `@YEAR@` with the selected year from that package's `aoc_lib!`.
Use `let raw = aoc_harness::input!(@DAY@);` in a template's regression test
to read that day's local puzzle input as a `String`. In a multi-year crate, the
macro reads the year of the module it's generated into; this requires
`aoc-harness` 0.5.1 or later, and `aoc_harness::input!(@YEAR@, @DAY@)` works
with any runtime.

To use a different default, set `day-template` in the solution package's
`Cargo.toml`. Relative paths start at that manifest.

```toml
[package.metadata.aoc-harness]
day-template = "starters/puzzle.rs"
```

An explicit `--template PATH` takes priority and resolves relative to the
invocation directory. The CLI uses its bundled template when no override,
manifest setting, or `templates/day.rs` is present. For scripts that used
`input --generate` or `run --generate`, call `generate` as a separate step.
See [Custom day templates](https://github.com/pedantic79/aoc-harness#custom-day-templates)
for a complete example.

Select multiple days with `--day 1,3` or `--day 1 --day 3`; `-d` is the short form
of `--day`. Use `--day all` to select every registered day for `run`, `list`,
`bench`, or `profile`, or every released day for `input`.

Select a part with `--part 1` or `-p 1`, for example
`cargo aoc-harness run -d 1 -p 2`. Workspace package selection uses `--package`.

A solver registered with `#[aoc(day1, both)]` (`aoc-harness` 0.8.0 or later)
answers both parts in one call. `run` prints both answers followed by one
timing, labelled `runner (parts 1+2)`; with `--part`, it prints the selected
answer, and the timing still covers both parts. `list` shows it as
`parts 1+2`, and its benchmarks are named like `solver/day1/both/fused`.
JSON results give it one row per part with `"combined": true`, and only the
first row carries the call's timings.

`--solution NAME` selects one variant and needs `--day` and `--part`;
`--solution all` selects every variant. Use `run --solution all` to compare all
variants' displayed answers by day and part. Any disagreement, including
whitespace or line breaks, makes the command fail after completing the selection.
`run --format json` emits one object with the overall outcome and a `years`
array of per-year reports, each with the event year, ordered results, string
answers, integer nanosecond timings, outcome, partial failures, and
disagreements. Build, download, and solution
output goes to stderr so stdout is directly parseable. Plain `run` keeps its
human-readable output.

`run` times each solver once. On Linux and macOS it first loads the
executable's code pages, so those timings exclude the page faults for loading
solver code; other platforms skip this. Use `bench` for steady-state timings.

`cargo aoc-harness bench` benchmarks solvers by default. Use `--family` to select
any combination of `generator`, `solver`, `end-to-end`, and `full-run`, for example
`cargo aoc-harness bench --family generator,solver` or
`cargo aoc-harness bench --family solver --family full-run`. `--filter` narrows
the selected families; `--smoke` executes each workload exactly once without
statistical measurement or reports. Use `--save-baseline NAME` to save selected
measurements and `--baseline NAME` to compare without replacing them. Missing
workload references fail with instructions to save them. Choose one baseline
operation per measured run; neither can be combined with `--smoke`. Names are
single directory components excluding `base`, `new`, `change`, `report`, and `profile`.
Reports go to `<target-dir>/criterion/<package>/`; a crate that registers several
years uses a `<year>/` subdirectory, so each year keeps its own reports and
baselines. The summary names the event year. Use `bench --help` for options.

`cargo aoc-harness profile --day 4 --part 2` records an end-to-end workload with
Samply for approximately 10 seconds. Profiling shares the benchmark command's
`--family` and `--filter` selection, including comma-separated values and repeated
`--family` flags. Each selected workload gets its own recording; `--duration`
applies to each workload. With multiple workloads, `--output PATH` selects a new
directory containing recordings organized by workload name. Override
`--duration` or `--profiler` as needed. Supported backends are Samply and Flamegraph
wherever those tools run, Linux `perf`, and macOS `xctrace`. Install the profiler
separately. Debug symbols are enabled automatically; recordings are saved under
`<target-dir>/aoc-harness/profiles/<package>/` (with a `<year>/` subdirectory in a
multi-year crate) or at a new `--output` path, used as given. Use `profile --help` for options.

See the [repository documentation](https://github.com/pedantic79/aoc-harness).
Licensed under MIT OR Apache-2.0.
