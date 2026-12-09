# aoc-harness conventions

Conventions for an agent that writes, runs, tests, benchmarks, or profiles
Advent of Code solutions with `aoc-harness`. Each section covers one feature:
the rules that shape the code you write and how to read what the harness
reports. Flags and their spellings live in `cargo aoc-harness <command> --help`;
the [README](../README.md) has the full user documentation.

## Project setup

- The solution project depends on `aoc-harness` only. It brings
  `aoc-harness-macros` along; the `cargo aoc-harness` command comes from the
  separately installed `aoc-harness-cli`.
- Import macros through the runtime: `use aoc_harness::{aoc, aoc_generator};`.
  Modules written by `generate` import `crate::__aoc_runtime::{aoc, aoc_generator}`,
  the same macros through `aoc_lib!`'s re-export; keep whichever the file has.
- The library root ends with one `aoc_harness::aoc_lib! { year = 2025 }`. `year`
  is a constant `u16` expression. Day modules are declared before it.
- Several events in one crate: each year is its own module, mapped with
  `aoc_lib! { years = { 2019 => y2019, 2025 => y2025 }, default_year = 2025 }`.
  Keys and `default_year` are integer literals. A registration belongs to the
  year whose module contains it, so years reuse day numbers and function names
  freely, and a generator serves only its own year's solvers.
- To compile only the selected year with `aoc-harness` 0.7.3 and
  `aoc-harness-cli` 0.8.1 or later, use `year_modules` in place of `years` and
  remove the separate year module declarations. Each entry names a top-level
  module, with optional visibility such as `2025 => pub y2025`. Put shared
  helpers outside the year modules. `run`, `bench`, `profile`, and
  `list --year YEAR` build one year. `--year all`, plain `list`, and plain
  Cargo commands such as `cargo test` build all years. Use `--all-year-modules` to
  compile the full archive while keeping the usual year selection for `run`,
  `bench`, `profile`, or `list`.
- A binary target uses `aoc_harness::aoc_main! { lib = crate_name }`, or
  `aoc_main! { year = 2025 }` for a standalone single-year binary.

## Registrations

`#[aoc]` (solvers) and `#[aoc_generator]` (generators) each create a
**registration**: an identity of day, part, and optional name.

- A registered function is safe, synchronous, takes exactly one argument,
  returns a value, and has no type or const parameters. Lifetime parameters
  are fine.
- Discovery scans direct attributes in the crate's module tree from
  `aoc_lib!`. Write the attribute directly on the function, with `#[cfg]` for
  conditional registration. Attributes produced by `cfg_attr`, another macro,
  `include!`, or a renamed import are invisible to the harness.
- Annotated functions stay ordinary Rust functions: tests call them directly.
- rust-analyzer checks the bodies and signatures of registered functions but
  not the harness wiring: generator selection, argument compatibility,
  duplicate identities. `cargo check` reports those. With
  `aoc-harness-macros` before 0.4.3, rust-analyzer can flag attributes that
  `cargo check` accepts; trust `cargo check`, and restarting rust-analyzer
  clears them.
- Duplicate identities, two explicit defaults for one part, and several named
  solvers with no unnamed one and no `default` all fail to compile.

## Answers and errors

- A solver's answer implements `Display + 'static`. The harness compares and
  reports the displayed string.
- One outer `Result<T, E>` (with `E: std::error::Error`) or `Option<T>` is
  unwrapped for generators and solvers. The return type's last path segment
  must be spelled `Result` or `Option`; `io::Result<T>` works, a custom alias
  does not. Add `output = "value"` when the wrapper is the answer or the
  parsed value itself.
- `Err` or `None` stops the command with an error naming day, part, variant,
  and phase (`generator` or `solver`). Results completed before it are kept.
  Returning `Err` is the idiomatic placeholder for an unfinished part; the
  bundled day template does exactly that.
- A panic, such as `todo!()`, during `run` is reported like an `Err`: earlier
  results are kept, the command exits with status 1, and the JSON `failure`
  has a `null` phase and the message `day D part P [variant]: panicked: ...`.
  The panic's source location is printed to stderr.

## Generators

- A generator takes `&str` or `&[u8]`. The harness passes the input file with
  trailing `\n` characters removed and all other whitespace kept, including
  `\r`.
- Output may borrow from the input (`Vec<&str>`, `Grid<'a>`) and needs neither
  `Clone` nor `'static`.
- Leave a generator's lifetimes unbounded: write `fn parse<'a>(raw: &'a str)`
  or elide them. A lifetime bound or where clause on a generator fails to
  compile, because shared values require the generator to accept any input
  lifetime.
- Each solver uses its most specific generator: `(day, part, name)`, then
  `(day, _, name)`, then `(day, part)`, then `(day)`. A name match outranks a
  part match, and unnamed solvers never use named generators. `_` is for
  generators only and is always followed by a name.
- `generator = alpha` on a solver selects the generator registered as `alpha`
  (the registration name, never the function name) and allows only
  `(day, part, alpha)` and `(day, _, alpha)`. A missing match fails to compile.
- With no matching generator, a solver taking `&str` or `&[u8]` receives the
  raw input; any other argument type fails to compile.

## Shared generator output

Within one run, solvers of the same day that resolve to the same generator
registration **share** one generated value. Solvers run in order of day,
part, then registration name (`default` for unnamed ones).

- A `&T` solver borrows the shared value. The first one generates it.
- A `T` or `&mut T` solver takes the shared value when no later solver of the
  day uses that generator. Otherwise it gets **fresh** input generated just
  for it, so no solver sees another's mutations or moves.
- A solver marked `bench_input = "fresh"` always gets fresh input. Mark every
  solver that mutates through `&T` (via `Cell`, `RefCell`, atomics); without
  the mark, later solvers and benchmark iterations see that state.
- A solver whose reference argument names its borrow lifetime parses its own
  input when that lifetime also appears inside the type (`&'a Grid<'a>`), the
  solver has any lifetime bound or where clause, or the type contains a type
  macro. A shared value outlives the call, so such a borrow could not use it.
  Write elided lifetimes (`&Grid`) to share.
- Each stacked `#[aoc_generator]` attribute on one function is a separate
  registration, so solvers reaching the same function through different
  registrations get separate values.
- A generator's side effects (printing, counters, caches) happen once per
  shared value. Keep generators pure, so the answers are independent of
  sharing.
- To share expensive work between parts, put it in the generator and take
  `&T` in both parts, or `&T` in part 1 and `T` in part 2. Taking ownership
  in part 1 and borrowing in part 2 generates twice.
- `full-run` benchmarks and profiles share like `run`; `end-to-end` workloads
  generate fresh input for their one solver.

## Solver arguments

- A solver takes `&T`, `&mut T`, or `T` of its generator's output. Deref
  coercions apply: `Vec<T>` output can be taken as `&[T]`.
- `input = "borrow"` passes the value through `Borrow<U>` or `BorrowMut<U>`
  for custom projections; it requires a reference argument and a generator.

## Variants and defaults

- A third positional argument names a **variant**:
  `#[aoc(day1, part2, sorted)]`. Variants of one part are alternative
  implementations of the same answer.
- Normal runs use the variant marked `default`, otherwise the unnamed one,
  otherwise the only one. `list` marks the selected defaults.
- `run --solution all` runs every variant and fails, after finishing, when
  any part's displayed answers differ, including whitespace. Agreement is
  consistency, not correctness: confirm answers with tests.
- `--solution NAME` needs `--day` and `--part`.

## Both parts in one solver

Needs `aoc-harness` 0.8.0 or later.

- `#[aoc(dayN, both)]` registers a solver that answers both parts. Use it when
  part 2 continues from part 1's work; keep separate `part1` and `part2`
  solvers when the parts are independent.
- It returns `(part1, part2)`, after unwrapping one outer `Result` or
  `Option`. Each answer implements `Display + 'static`. `output = "value"` is
  rejected. Tests destructure the call: `let (p1, p2) = solve(&parse(EXAMPLE));`.
- Its name, including the unnamed default, is taken in part 1 and part 2. An
  unnamed `both` solver beside an unnamed `part1` or `part2` solver fails to
  compile. To keep separate solvers as variants, name one side, as in
  `#[aoc(day5, both, fused)]`.
- Default selection considers it for each part. When it is the default for
  both, `run` calls it once and prints two answers, then one timing labelled
  `runner (parts 1+2)`. When a separate solver is the default for one part, it
  runs for the other part and its extra answer is discarded.
- `--part N` and `--solution all` include it; it reports only the selected
  parts, but its timing always covers both parts' work. `--solution all`
  compares its answers with every other variant of each part.
- It uses only generators that serve every part: `(dayN, _, name)`, then
  `(dayN)`. Part-specific generators never apply, and
  `#[aoc_generator(dayN, both)]` is rejected.
- `list` shows `parts 1+2`, with `(selected default for part N)` when it is the
  default for one part only. Benchmark labels use `both` in place of the part:
  `solver/dayN/both/NAME`.

## Inputs

- Inputs live at `input/{year}/day{day}.txt` beside the solution package's
  `Cargo.toml`, or under `input-dir` in `[package.metadata.aoc-harness]`
  (relative to that manifest). `day1.txt` is preferred over `day01.txt`.
- Puzzle inputs are personal: keep them out of Git and out of anything you
  publish.
- `run`, `bench`, and `profile` download missing inputs for the selected days
  before executing; with every input cached, nothing is contacted. Pass
  `--no-download` (or `--offline`, or `CARGO_NET_OFFLINE=true`) to never contact
  Advent of Code, and `--download` to list every input and fail if one can't be
  fetched. `input` downloads without compiling. The session token lives in `$HOME/.adventofcode.session`,
  `ADVENT_OF_CODE_SESSION`, or `--session-file`; `credentials status` checks
  it without printing it. Only the user can supply a token.
- `input` reads the event year from `aoc_lib!` without compiling solvers, so
  it works while a day is unfinished. `--day all` fetches released days only.
- `--input PATH` runs one selected day against another file, such as a puzzle
  example.

## Tests

- In a day module's tests, `aoc_harness::input!(2)` returns day 2's local
  input as a `String`, trimmed like the runner's. In a multi-year crate it
  reads the year of the calling module; at the crate root, name the year:
  `input!(2019, 2)`.
- Test an example by calling the generator and solver directly:
  `part1(&parse(EXAMPLE))`. Regression tests on the real input use `input!`.
- Template tests start `#[ignore]`d with placeholder examples; fill in the
  example and answer, then remove `#[ignore]`.

## Generating days

- `generate --day N` writes the day module and declares it before `aoc_lib!`
  (or in the year module with `--year`), following the existing padded or
  unpadded module naming. It skips a day already declared with a matching
  file and stops, before writing anything, on an undeclared day file or a
  mismatched declaration. `--dry-run` previews.
- Templates resolve in order: `--template`, `day-template` in the package
  metadata, `templates/day.rs`, then the bundled template. `@DAY@` and
  `@YEAR@` expand everywhere in the file.

## Running

- `cargo aoc-harness` alone means `run`. Without `--day`, `run`, `bench`, and
  `profile` select the latest registered day; `--day all` selects every
  registered day. `run` and `bench` build in release mode.
- Human output reports `generator` and `runner` time per solver. `generator:
  shared` means the solver reused an earlier solver's value; the full-run
  totals count each generation once. Measure one generator's cost with
  `bench --family generator`.
- Human output prints each answer as soon as its solver finishes; the summary
  follows the last one. Formatting and printing answers is excluded from the
  full-run total.
- `run` times each solver once. On Linux and macOS it first reads every page
  of the executable's code, so timings exclude the page faults for loading
  that code. Other platforms skip this, so their first calls include those
  faults. Caches still start cold, so use `bench` for steady-state timings.
- `run --format json` prints only the report on stdout; build output and
  anything solutions print go to stderr. The object has an overall `outcome`
  and a `years` array of per-year reports, each with ordered `results`.
  Answers are strings. Each result carries `combined`, `generator_ns`,
  `generator_shared`, and `solver_ns`; `failure` and `disagreements` describe
  a failed or disagreeing run. The exit status matches the human report's.
- A `both` solver has one JSON row per reported part, each with
  `"combined": true`. The first row carries the call's timings and the others
  report 0, so rows add up to the totals. A failed `both` solver's `failure`
  names its first selected part, and messages say `parts 1+2`.

## Benchmarks

- `bench` measures the `solver` family by default and includes every variant
  in scope. `--family` selects any combination of `generator`, `solver`,
  `end-to-end`, and `full-run`, replacing the default; `full-run` always uses
  the default variants. `--filter` narrows by benchmark name.
- In `solver` benchmarks, `&T` solvers reuse one prepared value across
  iterations; `T`, `&mut T`, and `bench_input = "fresh"` solvers get fresh
  input per iteration, prepared outside the timed section.
- `--smoke` runs each selected workload once with no measurement: a fast check
  that benchmarks execute.
- Compare a change with `--save-baseline NAME` before it and `--baseline NAME`
  after, using the same selection. Comparing with a workload that has no saved
  measurement fails.

## Profiling

- `profile` records each selected workload separately, by default with Samply
  for about 10 seconds of `end-to-end` work per workload. The profiler is an
  external tool the user installs.
- Selection follows `bench`'s `--family` and `--filter`, but uses default
  variants unless `--solution` says otherwise. Recordings include process
  startup and input loading.

## CLI and runtime versions

The CLI and the `aoc-harness` runtime release separately. When a feature needs
a newer runtime or CLI, the CLI's error names the release and the command to
run. Follow it: `cargo add aoc-harness@<version>` crosses a 0.x release that
`cargo update` will not, and `cargo install aoc-harness-cli --locked` updates
the CLI.
