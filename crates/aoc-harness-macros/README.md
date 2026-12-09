# aoc-harness-macros

This package implements the `aoc`, `aoc_generator`, `aoc_lib`, and `aoc_main`
procedural macros for [`aoc-harness`](https://crates.io/crates/aoc-harness).

Install [`aoc-harness-cli`](https://crates.io/crates/aoc-harness-cli) to get the
`cargo aoc-harness` command for running, benchmarking, profiling, downloading
inputs, and generating day modules:

```sh
cargo install aoc-harness-cli --locked
```

Then add `aoc-harness` to your solution project's `Cargo.toml`. It provides the
runtime, includes this macros package automatically, and re-exports all four
macros:

```toml
[dependencies]
aoc-harness = "0.8.0"
```

Import the macros through `aoc_harness` in your solution code:

```rust,ignore
use aoc_harness::{aoc, aoc_generator, aoc_lib, aoc_main};
```

Each solver uses the most specific matching generator. For
`#[aoc(day1, part2, sorted)]`, the order is `#[aoc_generator(day1, part2, sorted)]`,
then `#[aoc_generator(day1, _, sorted)]`, then `#[aoc_generator(day1, part2)]`,
then `#[aoc_generator(day1)]`. The `_` part, accepted since
`aoc-harness-macros` 0.3.3, applies a named generator to both parts.

To share a generator between implementations with different names, add
`generator = alpha` to each `#[aoc]`; it names the generator registration, not
the Rust function. The solver then uses `(day1, part, alpha)` or
`(day1, _, alpha)` and fails to compile if neither exists, or if a generator is
also registered under the solver's own name. Stacking several
`#[aoc_generator]` attributes on one function also shares it. Both need
`aoc-harness-macros` 0.3.3 or later.

Since `aoc-harness-macros` 0.5.0 (with `aoc-harness` 0.8.0),
`#[aoc(day1, both)]` registers one solver for both parts. It returns
`(part1, part2)`, after unwrapping one outer `Result` or `Option`, and each
answer implements `Display + 'static`. Its name is taken in part 1 and part 2,
so it can't share a name with a separate solver of either part, and it uses
only `(day1, _, name)` and `(day1)` generators. `#[aoc_generator]` doesn't
accept `both`; `(day1)` already serves both parts.

Registration discovery scans direct attributes in the selected library or binary
module tree. Since `aoc-harness-macros` 0.4.3, the generated wiring is hidden
from rust-analyzer, which caches the `aoc_lib!` and `aoc_main!` expansions until
their own tokens change; earlier versions could report errors on attributes
that `cargo build` accepts until rust-analyzer restarted. rust-analyzer still
analyzes registered functions, and `cargo check` reports wiring errors such as
a missing generator or a mismatched solver argument.

Generated adapters preserve borrowed lifetimes and ownership modes.
Since `aoc-harness-macros` 0.4.0 (with `aoc-harness` 0.7.0), solvers of a day that
use the same generator registration share one generated value: `&T` solvers
borrow it, and a `T` or `&mut T` solver takes it only when no later solver of
the day uses that registration. `bench_input = "fresh"` solvers, and solvers
whose reference argument names its borrow lifetime and reuses it inside the
type (`&'a Grid<'a>`), bounds a lifetime, or contains a type macro, parse
their own input.
The `year` given to `aoc_lib!` or `aoc_main!` must be a constant `u16`
expression; registrations are scoped to their event year at compile time.
Literals and `const` items such as `year = EVENT_YEAR` work; an expression that
can only be evaluated at run time doesn't compile.

`aoc_lib! { years = { 2019 => y2019, 2025 => y2025 }, default_year = 2025 }`
registers several events in one crate. `cargo aoc-harness --year 2019` selects
one, and `--year all` covers each.
`#[aoc]` and `#[aoc_generator]` are written the same way inside each year
module; they take the year from the module they are in, so two years can reuse
the same day, part, and function names. The keys and `default_year` are integer
literals, 2015 or later. Duplicate years, mapped modules that repeat or nest,
an unregistered `default_year`, combining `year` with `years`, and registrations
outside every mapped module are compile errors. Standalone `aoc_main!` binaries
support one year.

Since `aoc-harness-macros` 0.4.2 (with `aoc-harness` 0.7.3), the
`year_modules = { 2019 => y2019, 2025 => y2025 }` form declares the top-level
modules and finds their sources beside the library root. Remove separate
declarations for these modules and use `2025 => pub y2025` for a public one.
With `aoc-harness-cli` 0.8.1 or later, the macro scans and compiles only the
selected year for `run`, `bench`, `profile`, and `list --year YEAR`.
`--all-year-modules`, `--year all`, plain `list`, and direct Cargo builds include
all year modules. `--all-year-modules` only affects compilation.

See the [repository documentation](https://github.com/pedantic79/aoc-harness).
Licensed under MIT OR Apache-2.0.
