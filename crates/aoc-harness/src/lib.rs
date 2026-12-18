//! Runtime shared by typed solution adapters and the generated CLI bridge.

pub use aoc_harness_macros::{aoc, aoc_generator, aoc_lib, aoc_main};
#[doc(hidden)]
pub use criterion;

mod baselines;
mod prefault;
pub use baselines::name as parse_baseline_name;
mod run_report;
mod shared;
pub use shared::{key, share_input, Shared};

use clap::{ColorChoice, CommandFactory, Parser, ValueEnum};
use std::{
    collections::BTreeMap,
    error::Error as StdError,
    fmt,
    io::IsTerminal,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug)]
pub struct Error {
    message: String,
    phase: Option<String>,
    pub generator: Duration,
    pub solver: Duration,
}

impl Error {
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            phase: None,
            generator: Duration::ZERO,
            solver: Duration::ZERO,
        }
    }

    pub fn phase<E: StdError>(
        day: u8,
        part: Option<u8>,
        name: &str,
        phase: &str,
        error: E,
    ) -> Self {
        let mut error = Self::message(format!(
            "day {day} {} [{name}] {phase}: {error}",
            part_scope(part)
        ));
        error.phase = Some(phase.into());
        error
    }

    pub fn no_value(day: u8, part: Option<u8>, name: &str, phase: &str) -> Self {
        let mut error = Self::message(format!(
            "day {day} {} [{name}] {phase}: returned None",
            part_scope(part)
        ));
        error.phase = Some(phase.into());
        error
    }

    /// Prefixes the message with a solution's identity. Part [`BOTH`] names
    /// both parts.
    pub fn context(mut self, day: u8, part: u8, name: &str) -> Self {
        self.message = format!(
            "day {day} {} [{name}]: {}",
            part_scope(Some(part)),
            self.message
        );
        self
    }

    pub fn timings(mut self, generator: Duration, solver: Duration) -> Self {
        self.generator = generator;
        self.solver = solver;
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl StdError for Error {}

/// Names a registration's part in messages: `part 1`, `parts 1+2` for
/// [`BOTH`], or `part *` for a generator that serves every part.
fn part_scope(part: Option<u8>) -> String {
    match part {
        None => "part *".into(),
        Some(BOTH) => "parts 1+2".into(),
        Some(part) => format!("part {part}"),
    }
}

/// The [`Solution::part`] of a `#[aoc(dayN, both)]` solver, which answers
/// both parts with one call.
pub const BOTH: u8 = 0;

/// The answers a `both` solver returns: a 2-tuple of part 1 and part 2.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "a `both` solver must return a 2-tuple of answers, found `{Self}`",
    label = "expected `(part1, part2)`",
    note = "each answer implements `Display + 'static`; one outer `Result` or `Option` is unwrapped first"
)]
pub trait Both {
    fn answers(self) -> Vec<Box<dyn fmt::Display>>;
}

impl<A: fmt::Display + 'static, B: fmt::Display + 'static> Both for (A, B) {
    fn answers(self) -> Vec<Box<dyn fmt::Display>> {
        vec![Box::new(self.0), Box::new(self.1)]
    }
}

pub struct Invocation {
    /// One answer per part the solution answers: part 1 then part 2 for a
    /// [`BOTH`] solution, otherwise its only part.
    pub answers: Vec<Box<dyn fmt::Display>>,
    /// Zero when the input was generated for an earlier solution.
    pub generator: Duration,
    pub solver: Duration,
    /// Whether the input was generated for an earlier solution of the same day.
    pub shared: bool,
}

#[derive(Clone, Copy)]
pub struct Solution {
    pub day: u8,
    /// 1 or 2, or [`BOTH`] for a solution that answers both parts.
    pub part: u8,
    pub name: &'static str,
    pub named: bool,
    pub explicit_default: bool,
    /// Runs with the day's [`Shared`] input; the flag allows taking the stored
    /// value because no later solution of the day uses its generator.
    pub run: fn(&mut Shared<'_>, bool) -> Result<Invocation, Error>,
    /// Executes a complete pass without nested phase timers or answer formatting.
    pub execute: fn(&mut Shared<'_>, bool) -> Result<(), Error>,
    pub bench: fn(&mut criterion::Criterion, &str),
    /// Identifies the selected generator; solutions of a day with the same
    /// identity share input.
    pub input: fn() -> std::any::TypeId,
}

impl Solution {
    /// Whether this solution answers both parts with one call.
    pub const fn combined(&self) -> bool {
        self.part == BOTH
    }

    /// Whether this solution answers `part`.
    pub const fn answers(&self, part: u8) -> bool {
        self.part == part || self.combined()
    }

    /// The parts this solution answers, in order.
    pub fn parts(&self) -> &'static [u8] {
        match self.part {
            BOTH => &[1, 2],
            1 => &[1],
            _ => &[2],
        }
    }

    /// Runs this solution alone, with freshly generated input.
    pub fn run_alone(&self, raw: &str) -> Result<Invocation, Error> {
        (self.run)(&mut Shared::new(raw), true)
    }

    /// Executes this solution alone, with freshly generated input.
    pub fn execute_alone(&self, raw: &str) -> Result<(), Error> {
        (self.execute)(&mut Shared::new(raw), true)
    }
}

#[derive(Clone, Copy)]
pub struct Generator {
    pub day: u8,
    /// Zero denotes a day-level generator.
    pub part: u8,
    pub name: &'static str,
    pub bench: fn(&mut criterion::Criterion, &str),
    pub check: fn(&str) -> Result<(), Error>,
}

/// A selected solution and the parts it reports.
///
/// A [`BOTH`] solution reports a subset of its parts when `--part` narrows the
/// selection, or when a separate solution is the default for the other part.
/// It still runs once and does the work of both parts.
#[derive(Clone, Copy)]
pub struct Selected<'a> {
    pub solution: &'a Solution,
    /// The reported parts in order: `[1]`, `[2]`, or `[1, 2]`.
    pub parts: &'static [u8],
}

impl Selected<'_> {
    /// Orders solutions by day, first reported part, then name. Names are
    /// unique among the solutions answering a part, so this identifies one
    /// selected solution.
    pub fn key(&self) -> (u8, u8, &'static str) {
        (self.day, self.parts[0], self.name)
    }
}

impl std::ops::Deref for Selected<'_> {
    type Target = Solution;

    fn deref(&self) -> &Solution {
        self.solution
    }
}

/// The parts list holding just `part`.
fn only(part: u8) -> &'static [u8] {
    match part {
        1 => &[1],
        _ => &[2],
    }
}

/// The registrations of one event year.
pub struct Registry {
    pub year: u16,
    pub manifest_dir: &'static str,
    pub solutions: &'static [Solution],
    pub generators: &'static [Generator],
}

/// Every event year registered by one `aoc_lib!` or standalone `aoc_main!`.
pub struct Events {
    /// The year used when none is requested: the only registered year, or
    /// `default_year`.
    pub default_year: Option<u16>,
    /// One registry per year, in declaration order.
    pub registries: &'static [Registry],
}

impl Events {
    /// The registered years in ascending order.
    pub fn years(&self) -> Vec<u16> {
        let mut years: Vec<_> = self.registries.iter().map(|r| r.year).collect();
        years.sort_unstable();
        years
    }

    /// Select a registered year, or the default year when `year` is `None`.
    pub fn registry(&self, year: Option<u16>) -> Result<&'static Registry, Error> {
        let registries = self.registries;
        let available = || {
            let years: Vec<_> = self.years().iter().map(u16::to_string).collect();
            years.join(", ")
        };

        let Some(year) = year.or(self.default_year) else {
            return Err(Error::message(format!(
                "several event years are registered ({}) and aoc_lib! sets no default_year; select one with --year",
                available()
            )));
        };
        registries
            .iter()
            .find(|registry| registry.year == year)
            .ok_or_else(|| {
                Error::message(format!(
                    "event year {year} is not registered; registered years: {}",
                    available()
                ))
            })
    }

    /// Read a registered year's local input using the runner's file and newline rules.
    pub fn read_input(&self, year: u16, day: u8) -> Result<String, Error> {
        self.registry(Some(year))?.read_input(day)
    }

    /// The registries a command covers, each with options narrowed to its year.
    ///
    /// `--year all`, and `list` without `--year`, cover every registered year
    /// in ascending order. Each year keeps only the requested days it
    /// registers, and years with no matching solution are skipped; selection
    /// fails only when a requested day or the whole selection matches no year.
    fn scopes(&self, options: &Options) -> Result<Vec<(&'static Registry, Options)>, Error> {
        let every = options.all_years()
            || (options.year.is_none() && matches!(options.action, Action::List));
        if !every {
            let registry = self.registry(options.event_year())?;
            return Ok(vec![(registry, options.clone())]);
        }

        let has_day = |registry: &Registry, day: u8| {
            registry.solutions.iter().any(|s| {
                s.day == day
                    && options.part.is_none_or(|p| s.answers(p))
                    && options.solution_name().is_none_or(|n| s.name == n)
            })
        };
        if options
            .days()
            .iter()
            .any(|day| !self.registries.iter().any(|r| has_day(r, *day)))
        {
            return Err(Error::message(
                "no solutions match the requested day, part, and variant",
            ));
        }

        let requested_days = !options.days().is_empty();
        let mut scopes = Vec::new();
        let mut failure = None;
        for year in self.years() {
            let registry = self.registry(Some(year))?;
            // Ask each year only for its own requested days, so a day that
            // only another year registers does not hide this year's matches.
            let mut narrowed = Options {
                year: Some(Selector::One(year)),
                ..options.clone()
            };
            narrowed.day.retain(|day| match day {
                Selector::One(day) => has_day(registry, *day),
                Selector::All => true,
            });
            if requested_days && narrowed.day.is_empty() {
                continue;
            }

            match registry.select(&narrowed, true) {
                Ok(_) => scopes.push((registry, narrowed)),
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }

        match failure {
            Some(error) if scopes.is_empty() => Err(error),
            _ => Ok(scopes),
        }
    }

    /// List the selected year, or every registered year in ascending order
    /// with `--year all` or without `--year`. Years without a matching
    /// solution are skipped; the listing fails only when no year matches.
    pub fn list(&self, options: &Options) -> Result<(), Error> {
        for line in self.listing(options)? {
            println!("{line}");
        }
        Ok(())
    }

    fn listing(&self, options: &Options) -> Result<Vec<String>, Error> {
        let mut listings = Vec::new();
        for (registry, options) in self.scopes(options)? {
            listings.extend(registry.listing(&options)?);
        }
        Ok(listings)
    }

    /// Run the selected year, or each year in ascending order with `--year
    /// all`. Every year's inputs are read before any solution runs. A failed
    /// solution stops the run; a variant disagreement fails after every year.
    pub fn run(&self, options: &Options) -> Result<(), Error> {
        let scopes = self.scopes(options)?;

        run_report::run(&scopes, options)
    }

    /// Benchmark or profile the selected year, or each year with `--year all`.
    /// A crate that registers several years writes Criterion reports and
    /// baselines to `target/criterion/<year>/`, so years never share them. A
    /// single-year crate keeps `target/criterion/`. An explicit `--report-dir`
    /// is used as given, or as the parent of each year's directory with
    /// `--year all`. Every year is planned, and its baseline checked, before
    /// any year is measured.
    pub fn bench(&self, options: &Options) -> Result<(), Error> {
        let scopes = self.scopes(options)?;
        let scopes: Vec<_> = scopes
            .into_iter()
            .map(|(registry, narrowed)| {
                let report_dir = self.report_dir(registry, options);
                let narrowed = Options {
                    report_dir: Some(report_dir),
                    ..narrowed
                };
                (registry, narrowed)
            })
            .collect();

        if scopes.len() > 1 {
            for (registry, options) in &scopes {
                let plan = registry.plan(options)?;
                if let (Some(name), Some(report_dir)) = (&options.baseline, &options.report_dir) {
                    baselines::require(report_dir, name, &plan.labels())?;
                }
            }
        }
        for (registry, options) in &scopes {
            registry.bench(options)?;
        }
        Ok(())
    }

    fn report_dir(&self, registry: &Registry, options: &Options) -> PathBuf {
        let scoped = |base: PathBuf| base.join(registry.year.to_string());
        match &options.report_dir {
            Some(explicit) if options.all_years() && self.registries.len() > 1 => {
                scoped(explicit.clone())
            }
            Some(explicit) => explicit.clone(),
            None if self.registries.len() == 1 => registry.default_report_dir(),
            None => scoped(registry.default_report_dir()),
        }
    }

    /// Describe the plan for the selected year, along with every registered
    /// year. With `--year all`, `plans` holds one plan per covered year, each
    /// with the `requested_days` that year was narrowed to.
    pub fn describe(&self, options: &Options) -> Result<serde_json::Value, Error> {
        if !options.all_years() {
            let mut description = self.registry(options.event_year())?.describe(options)?;

            description["years"] = serde_json::json!(self.years());
            return Ok(description);
        }

        let mut plans = Vec::new();
        for (registry, narrowed) in self.scopes(options)? {
            let mut plan = registry.describe(&narrowed)?;

            plan["years"] = serde_json::json!(self.years());
            plan["requested_days"] = serde_json::json!(narrowed.days());
            plans.push(plan);
        }

        Ok(serde_json::json!({
            "protocol": 1, "protocols": PROTOCOLS, "runtime_version": RUNTIME_VERSION,
            "capabilities": CAPABILITIES, "action": options.action.name(),
            "years": self.years(), "plans": plans,
        }))
    }

    /// The runtime's capabilities and registered years, without planning.
    pub fn capabilities(&self) -> serde_json::Value {
        serde_json::json!({
            "protocol": 1, "protocols": PROTOCOLS, "runtime_version": RUNTIME_VERSION,
            "capabilities": CAPABILITIES, "years": self.years(), "default_year": self.default_year,
        })
    }
}

/// Features the describe protocol advertises to the CLI. When adding one, add
/// it with this crate's next release to the CLI's `compat::CAPABILITIES`.
const CAPABILITIES: [&str; 4] = ["input-plan-v1", "profiling-v1", "years-v1", "select-all-v1"];

/// Describe protocols this runtime answers, oldest first. Keep an old protocol
/// while published CLIs still request it.
const PROTOCOLS: [u32; 1] = [1];

/// The first `aoc-harness-cli` release that speaks `PROTOCOLS[0]`.
const MIN_CLI_VERSION: &str = "0.1.0";

const RUNTIME_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Explain a describe request for a protocol this runtime doesn't answer: a
/// structured error for the CLI's stdout and a readable message for stderr.
/// `None` means the protocol is supported.
fn unsupported_protocol(
    requested: Option<&std::ffi::OsStr>,
) -> Option<(serde_json::Value, String)> {
    let requested = requested.and_then(|value| value.to_str()?.parse::<u32>().ok());
    if requested.is_some_and(|protocol| PROTOCOLS.contains(&protocol)) {
        return None;
    }

    let supported: Vec<_> = PROTOCOLS.iter().map(u32::to_string).collect();
    let supported = supported.join(", ");
    let message = match requested {
        Some(protocol) if protocol < PROTOCOLS[0] => format!(
            "this solution uses aoc-harness {RUNTIME_VERSION}, which needs aoc-harness-cli \
             {MIN_CLI_VERSION} or later (describe protocol {supported}).\n\
             Fix: cargo install aoc-harness-cli --locked"
        ),
        Some(protocol) => format!(
            "aoc-harness-cli requested describe protocol {protocol}, but this solution uses \
             aoc-harness {RUNTIME_VERSION}, which supports describe protocol {supported}; \
             upgrade the solution's aoc-harness dependency"
        ),
        None => format!(
            "__describe needs --protocol <N>; aoc-harness {RUNTIME_VERSION} supports \
             describe protocol {supported}"
        ),
    };
    let error = serde_json::json!({
        "error": "unsupported-protocol", "requested": requested, "protocols": PROTOCOLS,
        "runtime_version": RUNTIME_VERSION, "min_cli_version": MIN_CLI_VERSION,
    });

    Some((error, message))
}

/// Chooses the generator for one solution in one event year. `aoc_lib!`
/// implements it for each solution's year-specific input marker.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "no generator is selected for this solution in its event year",
    note = "check that the solution's module is mapped by aoc_lib! and that its cfg conditions match"
)]
pub trait Select {
    /// A type with an associated `parse(&str) -> Result<_, Error>` function.
    type Generator;
    /// Whether `Generator` is a registered `#[aoc_generator]`, as opposed to raw input.
    const HAS: bool;
}

/// Passes raw input to solvers taking `&str` when no generator is registered.
#[doc(hidden)]
pub struct RawStr;

impl RawStr {
    pub fn parse(raw: &str) -> Result<&str, Error> {
        Ok(raw)
    }
}

/// Passes raw input to solvers taking `&[u8]` when no generator is registered.
#[doc(hidden)]
pub struct RawBytes;

impl RawBytes {
    pub fn parse(raw: &str) -> Result<&[u8], Error> {
        Ok(raw.as_bytes())
    }
}

/// Whether `path` names `module` or one of its descendants. Used by the
/// `__aoc_year_of` function that `aoc_lib!` generates.
#[doc(hidden)]
pub const fn within_module(path: &str, module: &str) -> bool {
    let (path, module) = (path.as_bytes(), module.as_bytes());
    if path.len() < module.len() {
        return false;
    }

    let mut i = 0;
    while i < module.len() {
        if path[i] != module[i] {
            return false;
        }
        i += 1;
    }
    path.len() == module.len()
        || (path.len() > module.len() + 1 && path[i] == b':' && path[i + 1] == b':')
}

const fn equal(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }

    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Evaluated by `aoc_lib!` at compile time, after Rust applies cfg attributes.
/// A [`BOTH`] solution counts as a solution of each part.
pub const fn validate(solutions: &[Solution], generators: &[Generator]) {
    let mut i = 0;
    while i < solutions.len() {
        let a = &solutions[i];
        let mut j = i + 1;
        while j < solutions.len() {
            let b = &solutions[j];
            let overlap = a.part == b.part || a.combined() || b.combined();
            if a.day == b.day && overlap && equal(a.name, b.name) {
                panic!("duplicate solution identity (day, part, name); a `both` solution uses its name in part 1 and part 2");
            }
            j += 1;
        }

        let mut part = 1;
        while part <= 2 {
            if a.answers(part) {
                validate_defaults(solutions, a.day, part);
            }
            part += 1;
        }
        i += 1;
    }

    i = 0;
    while i < generators.len() {
        let a = &generators[i];
        let mut j = i + 1;
        while j < generators.len() {
            let b = &generators[j];
            if a.day == b.day && a.part == b.part && equal(a.name, b.name) {
                panic!("duplicate generator identity (day, part, name)");
            }
            j += 1;
        }
        i += 1;
    }
}

/// Checks that one day and part has an unambiguous default solution.
const fn validate_defaults(solutions: &[Solution], day: u8, part: u8) {
    let mut count = 0;
    let mut unnamed = 0;
    let mut defaults = 0;
    let mut i = 0;
    while i < solutions.len() {
        let s = &solutions[i];
        if s.day == day && s.answers(part) {
            count += 1;
            if !s.named {
                unnamed += 1;
            }
            if s.explicit_default {
                defaults += 1;
            }
        }
        i += 1;
    }

    if defaults > 1 {
        panic!("multiple explicit defaults for one day/part");
    }
    if count > 1 && unnamed == 0 && defaults == 0 {
        panic!("several named solutions: mark one #[aoc(..., default)]");
    }
}

#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub enum Action {
    #[default]
    Run,
    List,
    Bench,
    Profile,
}

impl Action {
    /// The action's command name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::List => "list",
            Self::Bench => "bench",
            Self::Profile => "profile",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum ProfileFamily {
    Generator,
    Solver,
    #[default]
    EndToEnd,
    FullRun,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum RunFormat {
    #[default]
    Human,
    Json,
}

impl ProfileFamily {
    fn prefix(self) -> &'static str {
        match self {
            Self::Generator => "generator/",
            Self::Solver => "solver/",
            Self::EndToEnd => "end-to-end/",
            Self::FullRun => "full-run/",
        }
    }
}

#[derive(Clone, Debug, Parser)]
#[command(
    name = "aoc-harness",
    about = "Run a registered Advent of Code library"
)]
pub struct Options {
    #[arg(value_enum, default_value = "run")]
    pub action: Action,
    /// Select a registered event year, or `all` for every registered year;
    /// defaults to the only registered year or aoc_lib!'s default_year.
    /// Without it, list shows every registered year.
    #[arg(long, value_name = "YEAR|all", value_parser = parse_year_selector)]
    pub year: Option<Selector<u16>>,
    /// Select days (comma-separated or repeated), or `all` for every registered day; run, bench, and profile default to the latest registered day.
    #[arg(short = 'd', long, value_name = "DAYS|all", value_delimiter = ',', value_parser = parse_day_selector)]
    pub day: Vec<Selector<u8>>,
    #[arg(short = 'p', long, requires = "day", value_parser = parse_part)]
    pub part: Option<u8>,
    /// Select a named solution (requires --day and --part), or `all` for every
    /// variant; `run --solution all` fails if displayed answers disagree.
    #[arg(long, value_name = "NAME|all", value_parser = parse_solution_selector)]
    pub solution: Option<Selector<String>>,
    /// Run output format; JSON preserves answer text and uses integer nanoseconds.
    #[arg(long, value_enum, default_value = "human")]
    pub format: RunFormat,
    #[arg(long, hide = true)]
    pub run_report: Option<PathBuf>,
    #[arg(short = 'i', long, requires = "day")]
    pub input: Option<PathBuf>,
    /// Regex narrowing the selected benchmark or profiling families by workload name.
    #[arg(long)]
    pub filter: Option<String>,
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u64).range(10..))]
    pub sample_size: u64,
    /// Seconds per benchmark.
    #[arg(long, default_value = "3", value_parser = positive_seconds)]
    pub warm_up_time: f64,
    /// Seconds per benchmark.
    #[arg(long, default_value = "5", value_parser = positive_seconds)]
    pub measurement_time: f64,
    /// Execute and validate selected benchmark families once, without statistical measurement.
    #[arg(long)]
    pub smoke: bool,
    /// Save selected measurements under NAME, replacing those reference measurements.
    #[arg(long, value_parser = baselines::name, conflicts_with_all = ["baseline", "smoke"])]
    pub save_baseline: Option<String>,
    /// Compare with NAME without changing it; every selected workload must have a baseline.
    #[arg(long, value_parser = baselines::name, conflicts_with_all = ["save_baseline", "smoke"])]
    pub baseline: Option<String>,
    /// Workload families, comma-separated or repeated (bench default: solver; profile default: end-to-end).
    #[arg(long, value_enum, value_delimiter = ',')]
    pub family: Vec<ProfileFamily>,
    /// Approximate profiling seconds per workload, excluding compilation; minimum one second.
    #[arg(long, default_value = "10", value_parser = profile_seconds)]
    pub duration: f64,
    #[arg(long, hide = true)]
    pub profile_status: Option<PathBuf>,
    #[arg(long, hide = true)]
    pub profile_working_dir: Option<PathBuf>,
    #[arg(long, hide = true)]
    pub profile_workload: Option<String>,
    /// Color benchmark results.
    #[arg(long, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,
    #[arg(long, hide = true)]
    pub report_dir: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            action: Action::Run,
            year: None,
            day: Vec::new(),
            part: None,
            solution: None,
            format: RunFormat::Human,
            run_report: None,
            input: None,
            filter: None,
            sample_size: 100,
            warm_up_time: 3.,
            measurement_time: 5.,
            smoke: false,
            save_baseline: None,
            baseline: None,
            family: Vec::new(),
            duration: 10.,
            profile_status: None,
            profile_working_dir: None,
            profile_workload: None,
            color: ColorChoice::Auto,
            report_dir: None,
        }
    }
}

impl Options {
    /// Parse runtime arguments and check how selections combine.
    pub fn try_from_args<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        let options = Self::try_parse_from(args)?;
        let error = |kind, message: &str| Err(Self::command().error(kind, message));

        if options.all_days() && options.day.len() > 1 {
            return error(
                clap::error::ErrorKind::ArgumentConflict,
                "--day all cannot be combined with specific days",
            );
        }
        if options.solution_name().is_some() && options.part.is_none() {
            return error(
                clap::error::ErrorKind::MissingRequiredArgument,
                "--solution <NAME> requires --day and --part; use --solution all to select every variant",
            );
        }
        if options.input.is_some() && options.all_days() {
            return error(
                clap::error::ErrorKind::ArgumentConflict,
                "--input requires exactly one selected day",
            );
        }
        if options.input.is_some() && options.all_years() {
            return error(
                clap::error::ErrorKind::ArgumentConflict,
                "--input cannot be combined with --year all",
            );
        }

        Ok(options)
    }

    /// The specific year requested with `--year`, if any.
    pub fn event_year(&self) -> Option<u16> {
        match self.year {
            Some(Selector::One(year)) => Some(year),
            _ => None,
        }
    }

    /// Whether `--year all` selects every registered year.
    pub fn all_years(&self) -> bool {
        self.year == Some(Selector::All)
    }

    /// The specific days requested with `--day`.
    pub fn days(&self) -> Vec<u8> {
        self.day
            .iter()
            .filter_map(|day| match day {
                Selector::One(day) => Some(*day),
                Selector::All => None,
            })
            .collect()
    }

    /// Whether `--day all` selects every registered day.
    pub fn all_days(&self) -> bool {
        self.day.contains(&Selector::All)
    }

    /// The solution named with `--solution`, if any.
    pub fn solution_name(&self) -> Option<&str> {
        match &self.solution {
            Some(Selector::One(name)) => Some(name),
            _ => None,
        }
    }

    /// Whether `--solution all` selects every variant.
    pub fn all_solutions(&self) -> bool {
        self.solution == Some(Selector::All)
    }
}

/// A `--year`, `--day`, or `--solution` value: `all`, or one specific value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selector<T> {
    /// Every registered year, day, or variant.
    All,
    /// One event year, day, or solution name.
    One(T),
}

impl<T> From<T> for Selector<T> {
    fn from(value: T) -> Self {
        Self::One(value)
    }
}

fn all_or<T>(
    value: &str,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> Result<Selector<T>, String> {
    if value == "all" {
        return Ok(Selector::All);
    }

    parse(value)
        .map(Selector::One)
        .map_err(|error| format!("{error}, or all"))
}

/// Parse an event year or `all`.
pub fn parse_year_selector(value: &str) -> Result<Selector<u16>, String> {
    all_or(value, parse_year)
}

/// Parse a day selector or `all`.
pub fn parse_day_selector(value: &str) -> Result<Selector<u8>, String> {
    all_or(value, parse_day)
}

/// Parse a solution name or `all`.
pub fn parse_solution_selector(value: &str) -> Result<Selector<String>, String> {
    all_or(value, |name| Ok(name.to_owned()))
}

/// Parse an Advent of Code event year, 2015 or later.
pub fn parse_year(value: &str) -> Result<u16, String> {
    value
        .parse::<u16>()
        .ok()
        .filter(|year| *year >= 2015)
        .ok_or_else(|| "expected an event year, 2015 or later".into())
}

/// Parse numeric and cargo-aoc-style selectors.
pub fn parse_day(value: &str) -> Result<u8, String> {
    selector(value, "day", 25)
}

pub fn parse_part(value: &str) -> Result<u8, String> {
    selector(value, "part", 2)
}

fn selector(value: &str, prefix: &str, max: u8) -> Result<u8, String> {
    value
        .strip_prefix(prefix)
        .unwrap_or(value)
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=max).contains(n))
        .ok_or_else(|| format!("expected {prefix} in 1..={max}"))
}

/// The directory that holds a solution package's puzzle inputs.
///
/// Inputs live under `input/` beside the package's `Cargo.toml` unless the
/// manifest sets `package.metadata.aoc-harness.input-dir`. Runs, benchmarks,
/// profiles, `input!`, and CLI downloads all resolve input files through this
/// type, so reads and writes always agree on one location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDir {
    root: PathBuf,
}

impl InputDir {
    /// Read the input directory setting from `manifest_dir/Cargo.toml`.
    ///
    /// A relative `input-dir` resolves from `manifest_dir`, never from the
    /// current directory.
    pub fn from_manifest_dir(manifest_dir: &Path) -> std::io::Result<Self> {
        let manifest = manifest_dir.join("Cargo.toml");
        let text = std::fs::read_to_string(&manifest).map_err(|e| {
            std::io::Error::new(e.kind(), format!("read {}: {e}", manifest.display()))
        })?;
        let invalid =
            |message: String| std::io::Error::new(std::io::ErrorKind::InvalidData, message);
        let value: toml::Table = text
            .parse()
            .map_err(|e| invalid(format!("parse {}: {e}", manifest.display())))?;

        let setting = value
            .get("package")
            .and_then(|package| package.get("metadata"))
            .and_then(|metadata| metadata.get("aoc-harness"))
            .and_then(|harness| harness.get("input-dir"));
        let root = match setting {
            None => manifest_dir.join("input"),
            Some(toml::Value::String(path)) if !path.is_empty() => manifest_dir.join(path),
            Some(_) => {
                return Err(invalid(format!(
                    "package.metadata.aoc-harness.input-dir in {} must be a nonempty path string",
                    manifest.display()
                )))
            }
        };
        Ok(Self { root })
    }

    /// The directory containing one subdirectory per event year.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The unpadded `{year}/day{day}.txt` path, where downloads are written.
    pub fn file(&self, year: u16, day: u8) -> PathBuf {
        self.root
            .join(year.to_string())
            .join(format!("day{day}.txt"))
    }

    /// Prefer the unpadded input, falling back to `day{NN}.txt` only when the
    /// unpadded file is absent. Returns the unpadded path when neither exists.
    /// Permission and decoding failures must never be treated as cache misses.
    pub fn find(&self, year: u16, day: u8) -> std::io::Result<PathBuf> {
        let path = self.file(year, day);
        match std::fs::symlink_metadata(&path) {
            Ok(_) => Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let padded = path.with_file_name(format!("day{day:02}.txt"));
                match std::fs::symlink_metadata(&padded) {
                    Ok(_) => Ok(padded),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(path),
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    }
}

/// Locate a day's input under the default `input/` directory beside
/// `manifest`, without reading `Cargo.toml`. Use [`InputDir`] to honor the
/// package's `input-dir` setting.
pub fn input_path(manifest: &Path, year: u16, day: u8) -> std::io::Result<PathBuf> {
    InputDir {
        root: manifest.join("input"),
    }
    .find(year, day)
}

/// Read a day's local puzzle input as a `String` from within a solution crate.
/// Removes trailing newline (`\n`) characters just as the runner does.
///
/// `input!(day)` reads the event year of the module that calls it, the same
/// year its `#[aoc]` registrations use. In a crate with one year, that is the
/// year declared by `aoc_lib!` or standalone `aoc_main!`, from any module; with
/// `years = { 2019 => y2019, 2025 => y2025 }`, a call anywhere below `y2019`
/// reads 2019. In a crate with several years, a call outside every mapped
/// module is a compile error, even when `default_year` is set. `input!(year, day)` names the year explicitly and
/// works anywhere.
///
/// ```ignore
/// let raw = aoc_harness::input!(2);
/// let older = aoc_harness::input!(2019, 2);
/// ```
///
/// # Panics
///
/// Panics if the year is not registered, or if the input file is missing,
/// unreadable, or contains invalid UTF-8.
#[macro_export]
#[allow(clippy::crate_in_macro_def)] // The registry belongs to the calling solution crate.
macro_rules! input {
    ($year:expr, $day:expr $(,)?) => {
        crate::__aoc_events()
            .read_input($year, $day)
            .unwrap_or_else(|error| ::std::panic!("{error}"))
    };
    ($day:expr $(,)?) => {{
        const YEAR: u16 = crate::__aoc_input_year(::core::module_path!());

        crate::__aoc_events()
            .read_input(YEAR, $day)
            .unwrap_or_else(|error| ::std::panic!("{error}"))
    }};
}

fn read_input_file(day: u8, path: &Path) -> Result<String, Error> {
    let mut raw = std::fs::read_to_string(path)
        .map_err(|e| Error::message(format!("day {day} input {}: {e}", path.display())))?;
    raw.truncate(raw.trim_end_matches('\n').len());
    Ok(raw)
}

pub struct ExecutionPlan<'a> {
    pub selected: Vec<Selected<'a>>,
    pub defaults: Vec<Selected<'a>>,
    pub required: Vec<Selected<'a>>,
    pub generators: Vec<&'a Generator>,
    filter: Option<regex::Regex>,
    full_label: String,
    families: Vec<ProfileFamily>,
    profiling: bool,
    workload: Option<String>,
}

impl ExecutionPlan<'_> {
    fn matches(&self, label: &str) -> bool {
        self.families.iter().any(|f| label.starts_with(f.prefix()))
            && self.filter.as_ref().is_none_or(|f| f.is_match(label))
            && self.workload.as_ref().is_none_or(|w| w == label)
    }

    fn labels(&self) -> Vec<String> {
        self.generators
            .iter()
            .map(|g| generator_label(g))
            .chain(
                self.selected
                    .iter()
                    .flat_map(|s| [solution_label(s, "solver"), solution_label(s, "end-to-end")]),
            )
            .chain(std::iter::once(self.full_label.clone()))
            .filter(|label| !label.is_empty() && self.matches(label))
            .collect()
    }
}

/// Executes one full-run pass, sharing generated input as `run` does.
fn full_run(defaults: &[Selected<'_>], inputs: &BTreeMap<u8, String>) -> Result<(), Error> {
    let mut result = Ok(());
    share_input(defaults, inputs, |solution, shared, last| {
        result = (solution.execute)(shared, last)
            .map_err(|e| e.context(solution.day, solution.part, solution.name));
        result.is_ok()
    });

    result
}

fn generator_label(g: &Generator) -> String {
    if g.part == 0 {
        format!("generator/day{}/{}", g.day, g.name)
    } else {
        format!("generator/day{}/part{}/{}", g.day, g.part, g.name)
    }
}

fn solution_label(s: &Solution, phase: &str) -> String {
    let part = if s.combined() {
        "both".into()
    } else {
        format!("part{}", s.part)
    };
    format!("{phase}/day{}/{part}/{}", s.day, s.name)
}

/// The selected solutions followed by any defaults not among them, in
/// selection order. Each solution appears once.
fn merge_required<'a>(selected: &[Selected<'a>], defaults: &[Selected<'a>]) -> Vec<Selected<'a>> {
    let mut required = selected.to_vec();
    for default in defaults {
        if !required
            .iter()
            .any(|s| std::ptr::eq(s.solution, default.solution))
        {
            required.push(*default);
        }
    }

    required.sort_by_key(Selected::key);
    required
}

fn positive_seconds(value: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 1e-9 && *n <= 86400.)
        .ok_or_else(|| "expected seconds between 0.000000001 and 86400".into())
}

pub fn profile_seconds(value: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 1. && *n <= 86400.)
        .ok_or_else(|| "expected profiling seconds between 1 and 86400".into())
}

impl Registry {
    fn selected_days(&self, options: &Options) -> Vec<u8> {
        let mut days = options.days();
        if days.is_empty()
            && !options.all_days()
            && matches!(
                options.action,
                Action::Run | Action::Bench | Action::Profile
            )
        {
            days.extend(self.solutions.iter().map(|s| s.day).max());
        }

        days.sort_unstable();
        days.dedup();
        days
    }

    /// Selects solutions in order of day, first reported part, then name.
    /// With `variants`, or a named `--solution`, every matching solution is
    /// selected; otherwise each day and part selects its default. A [`BOTH`]
    /// solution is a candidate for each part and reports the parts it is
    /// selected for.
    pub fn select(&self, options: &Options, variants: bool) -> Result<Vec<Selected<'_>>, Error> {
        let days = self.selected_days(options);
        if options.input.is_some() && days.len() != 1 {
            return Err(Error::message("--input requires exactly one selected day"));
        }

        let wanted = |part: &u8| options.part.is_none_or(|p| p == *part);
        let reported = |s: &Solution| -> &'static [u8] {
            match options.part {
                Some(part) if s.answers(part) => only(part),
                Some(_) => &[],
                None => s.parts(),
            }
        };
        let candidates: Vec<_> = self
            .solutions
            .iter()
            .filter(|s| {
                (days.is_empty() || days.contains(&s.day))
                    && !reported(s).is_empty()
                    && options.solution_name().is_none_or(|n| s.name == n)
            })
            .collect();
        if candidates.is_empty()
            || days
                .iter()
                .any(|day| !candidates.iter().any(|s| s.day == *day))
        {
            return Err(Error::message(
                "no solutions match the requested day, part, and variant",
            ));
        }

        let mut selected: Vec<_> = if variants || options.solution.is_some() {
            candidates
                .into_iter()
                .map(|solution| Selected {
                    solution,
                    parts: reported(solution),
                })
                .collect()
        } else {
            let mut defaults: Vec<Selected<'_>> = Vec::new();
            let mut candidate_days: Vec<_> = candidates.iter().map(|s| s.day).collect();
            candidate_days.sort_unstable();
            candidate_days.dedup();
            for day in candidate_days {
                for part in [1, 2].iter().filter(|p| wanted(p)) {
                    let group: Vec<_> = candidates
                        .iter()
                        .filter(|s| s.day == day && s.answers(*part))
                        .collect();
                    let Some(&&chosen) = group
                        .iter()
                        .find(|s| s.explicit_default)
                        .or_else(|| group.iter().find(|s| !s.named))
                        .or(group.first())
                    else {
                        continue;
                    };

                    match defaults
                        .iter_mut()
                        .find(|d| std::ptr::eq(d.solution, chosen))
                    {
                        Some(existing) => existing.parts = &[1, 2],
                        None => defaults.push(Selected {
                            solution: chosen,
                            parts: only(*part),
                        }),
                    }
                }
            }
            defaults
        };
        selected.sort_by_key(Selected::key);
        Ok(selected)
    }

    /// Read the day's local input using the same filename and newline rules as the runner.
    pub fn read_input(&self, day: u8) -> Result<String, Error> {
        let path = InputDir::from_manifest_dir(Path::new(self.manifest_dir))
            .and_then(|inputs| inputs.find(self.year, day))
            .map_err(|e| Error::message(format!("day {day} input path: {e}")))?;
        read_input_file(day, &path)
    }

    pub fn load_inputs(
        &self,
        selected: &[Selected<'_>],
        options: &Options,
    ) -> Result<BTreeMap<u8, String>, Error> {
        let mut inputs = BTreeMap::new();
        for solution in selected {
            if inputs.contains_key(&solution.day) {
                continue;
            }

            let raw = match &options.input {
                Some(path) => read_input_file(solution.day, path),
                None => self.read_input(solution.day),
            }?;
            inputs.insert(solution.day, raw);
        }
        Ok(inputs)
    }

    pub fn list(&self, options: &Options) -> Result<(), Error> {
        for line in self.listing(options)? {
            println!("{line}");
        }
        Ok(())
    }

    fn listing(&self, options: &Options) -> Result<Vec<String>, Error> {
        let selected = self.select(options, true)?;
        // Without `--part`, so a solver answering both parts is marked by
        // every part it is the default for.
        let defaults_options = Options {
            solution: None,
            part: None,
            ..options.clone()
        };
        let defaults = self.select(&defaults_options, false)?;

        Ok(selected
            .into_iter()
            .map(|selected| {
                let default = defaults
                    .iter()
                    .find(|s| std::ptr::eq(s.solution, selected.solution))
                    .map(|s| s.parts);
                let marker = match default {
                    None => String::new(),
                    Some(parts) if !selected.combined() || parts.len() == 2 => {
                        " (selected default)".into()
                    }
                    Some(parts) => format!(" (selected default for part {})", parts[0]),
                };
                let part = if selected.combined() {
                    "parts 1+2".into()
                } else {
                    format!("part {}", selected.part)
                };
                format!(
                    "{} day {} {part} [{}]{marker}",
                    self.year, selected.day, selected.name,
                )
            })
            .collect())
    }

    pub fn plan(&self, options: &Options) -> Result<ExecutionPlan<'_>, Error> {
        if !matches!(options.action, Action::Bench | Action::Profile) {
            let selected = self.select(options, matches!(options.action, Action::List))?;
            return Ok(ExecutionPlan {
                required: selected.clone(),
                selected,
                defaults: Vec::new(),
                generators: Vec::new(),
                filter: None,
                full_label: String::new(),
                families: Vec::new(),
                profiling: false,
                workload: None,
            });
        }

        let profiling = matches!(options.action, Action::Profile);
        let families = if options.family.is_empty() {
            vec![if profiling {
                ProfileFamily::EndToEnd
            } else {
                ProfileFamily::Solver
            }]
        } else {
            options.family.clone()
        };
        let selected = self.select(options, !profiling)?;
        // Full-run benches always follow the runner's default selection within the scope.
        let defaults_options = Options {
            solution: None,
            ..options.clone()
        };
        let defaults = self.select(&defaults_options, false)?;
        let required = merge_required(&selected, &defaults);

        let generators: Vec<_> = self
            .generators
            .iter()
            .filter(|g| {
                options.part.is_none_or(|p| g.part == 0 || g.part == p)
                    && options
                        .solution_name()
                        .is_none_or(|n| g.name == "default" || g.name == n)
                    && required.iter().any(|s| s.day == g.day)
            })
            .collect();

        let filter = options
            .filter
            .as_ref()
            .map(|s| regex::Regex::new(s))
            .transpose()
            .map_err(|e| Error::message(format!("benchmark filter: {e}")))?;
        let full_label = format!(
            "full-run/{}",
            self.scope(&defaults_options).replace(' ', "-")
        );
        let mut plan = ExecutionPlan {
            selected,
            defaults,
            required,
            generators,
            filter,
            full_label,
            families,
            profiling,
            workload: options.profile_workload.clone(),
        };
        let labels = plan.labels();
        let count = labels.len();
        if count == 0 {
            return Err(Error::message(
                "no benchmarks match --filter or the selected families",
            ));
        }

        plan.generators
            .retain(|g| labels.contains(&generator_label(g)));
        plan.selected.retain(|s| {
            labels.contains(&solution_label(s, "solver"))
                || labels.contains(&solution_label(s, "end-to-end"))
                || plan.generators.iter().any(|g| g.day == s.day)
        });
        if !labels.contains(&plan.full_label) {
            plan.defaults.clear();
        }
        if plan.selected.is_empty() {
            plan.selected = plan.defaults.clone();
        }
        plan.required = merge_required(&plan.selected, &plan.defaults);

        Ok(plan)
    }

    pub fn describe(&self, options: &Options) -> Result<serde_json::Value, Error> {
        let plan = self.plan(options)?;
        let mut days: Vec<_> = plan.required.iter().map(|s| s.day).collect();
        days.sort_unstable();
        days.dedup();
        // One entry per reported part keeps `part` 1 or 2 for every CLI.
        let identities = |selected: &[Selected<'_>]| {
            selected
                .iter()
                .flat_map(|s| {
                    s.parts.iter().map(|part| {
                        serde_json::json!({"day": s.day, "part": part, "name": s.name, "combined": s.combined()})
                    })
                })
                .collect::<Vec<_>>()
        };

        Ok(serde_json::json!({
            "protocol": 1, "protocols": PROTOCOLS, "runtime_version": RUNTIME_VERSION,
            "capabilities": CAPABILITIES, "year": self.year, "years": [self.year],
            "manifest_dir": self.manifest_dir, "action": options.action.name(),
            "selection": identities(&plan.selected),
            "defaults": identities(&plan.defaults),
            "required_input_days": days,
            "profile_workloads": if matches!(options.action, Action::Profile) { plan.labels() } else { Vec::new() },
        }))
    }

    pub fn bench(&self, options: &Options) -> Result<(), Error> {
        if (options.save_baseline.is_some() || options.baseline.is_some())
            && (options.smoke || !matches!(options.action, Action::Bench))
        {
            return Err(Error::message(
                "baseline operations require a measured bench run",
            ));
        }
        if options.save_baseline.is_some() && options.baseline.is_some() {
            return Err(Error::message(
                "choose either --save-baseline or --baseline",
            ));
        }
        for name in options.save_baseline.iter().chain(&options.baseline) {
            baselines::name(name).map_err(Error::message)?;
        }

        let plan = self.plan(options)?;
        let inputs = self.load_inputs(&plan.required, options)?;

        let matches = |label: &str| plan.matches(label);
        let selected = &plan.selected;
        let defaults = &plan.defaults;
        let generators = &plan.generators;
        let full_label = &plan.full_label;
        let labels = plan.labels();
        let count = labels.len();

        if options.smoke {
            for g in generators.iter().filter(|g| matches(&generator_label(g))) {
                (g.check)(&inputs[&g.day])?;
                println!(
                    "{}: {}",
                    if plan.profiling {
                        "Profiling workload validated"
                    } else {
                        "Smoke"
                    },
                    generator_label(g)
                );
            }
            for s in selected {
                for phase in ["solver", "end-to-end"] {
                    if matches(&solution_label(s, phase)) {
                        s.execute_alone(&inputs[&s.day])
                            .map_err(|e| e.context(s.day, s.part, s.name))?;
                        println!(
                            "{}: {}",
                            if plan.profiling {
                                "Profiling workload validated"
                            } else {
                                "Smoke"
                            },
                            solution_label(s, phase)
                        );
                    }
                }
            }
            if matches(full_label) {
                full_run(defaults, &inputs)?;
                println!(
                    "{}: {full_label}",
                    if plan.profiling {
                        "Profiling workload validated"
                    } else {
                        "Smoke"
                    }
                );
            }
            if !plan.profiling {
                println!(
                    "Benchmark smoke passed for {}: {count} families (no statistical reports; omit --smoke to measure)",
                    self.year
                );
            }
            return Ok(());
        }

        // Validate before Criterion measures, after planning has validated filters.
        for solution in &plan.required {
            if plan.matches(&solution_label(solution, "solver"))
                || plan.matches(&solution_label(solution, "end-to-end"))
            {
                solution
                    .execute_alone(&inputs[&solution.day])
                    .map_err(|e| e.context(solution.day, solution.part, solution.name))?;
            }
        }
        if plan.matches(&plan.full_label) {
            full_run(&plan.defaults, &inputs)?;
        }
        for generator in plan
            .generators
            .iter()
            .filter(|g| plan.matches(&generator_label(g)))
        {
            (generator.check)(&inputs[&generator.day])?;
        }

        let report = options
            .report_dir
            .clone()
            .unwrap_or_else(|| self.default_report_dir());
        if let Some(name) = &options.baseline {
            baselines::require(&report, name, &labels)?;
        }

        let mut criterion = criterion::Criterion::default()
            .with_output_color(match options.color {
                ColorChoice::Always => true,
                ColorChoice::Never => false,
                ColorChoice::Auto => {
                    std::io::stdout().is_terminal()
                        && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
                        && std::env::var_os("TERM").is_none_or(|term| term != "dumb")
                }
            })
            .output_directory(&report)
            .sample_size(options.sample_size as usize)
            .warm_up_time(Duration::from_secs_f64(options.warm_up_time))
            .measurement_time(Duration::from_secs_f64(options.measurement_time));
        if let Some(name) = &options.save_baseline {
            criterion = criterion.save_baseline(name.clone());
        } else if let Some(name) = &options.baseline {
            criterion = criterion.retain_baseline(name.clone(), true);
        }
        if plan.profiling {
            // Criterion 0.5 exposes this setter as a hidden API. Keep the
            // version-specific profiling integration here, beside configuration.
            criterion = criterion.profile_time(Some(Duration::from_secs_f64(options.duration)));
        }
        let selected_labels: Vec<_> = labels.iter().map(|label| regex::escape(label)).collect();
        criterion = criterion.with_filter(format!("^(?:{})$", selected_labels.join("|")));

        for generator in generators {
            (generator.bench)(&mut criterion, &inputs[&generator.day]);
        }
        for solution in selected {
            (solution.bench)(&mut criterion, &inputs[&solution.day]);
        }
        criterion.bench_function(full_label, |b| {
            b.iter(|| {
                full_run(defaults, std::hint::black_box(&inputs)).unwrap_or_else(|e| panic!("{e}"))
            })
        });
        if !plan.profiling {
            criterion.final_summary();
            println!("Benchmark reports for {}: {}", self.year, report.display());
        }
        Ok(())
    }

    /// The Criterion directory used without `--report-dir`.
    fn default_report_dir(&self) -> PathBuf {
        PathBuf::from(self.manifest_dir).join("target/criterion")
    }

    fn scope(&self, options: &Options) -> String {
        let mut scope = self.year.to_string();
        let days = self.selected_days(options);
        match days.as_slice() {
            [] => {}
            [day] => scope.push_str(&format!(" day {day}")),
            _ => {
                let days: Vec<_> = days.iter().map(u8::to_string).collect();
                scope.push_str(&format!(" days {}", days.join(",")));
            }
        }
        if let Some(part) = options.part {
            scope.push_str(&format!(" part {part}"));
        }
        if let Some(name) = options.solution_name() {
            scope.push_str(&format!(" [{name}]"));
        }
        scope
    }
}

pub fn entry(events: Events) -> i32 {
    let mut args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|arg| arg == "__describe") {
        let requested = args
            .get(2)
            .filter(|arg| *arg == "--protocol")
            .and(args.get(3));
        if let Some((error, message)) = unsupported_protocol(requested.map(|arg| arg.as_os_str())) {
            println!("{error}");
            eprintln!("error: {message}");
            return 1;
        }
        args.drain(1..4);
        if args.len() == 2 && args[1] == "--capabilities" {
            println!("{}", events.capabilities());
            return 0;
        }

        let options = match Options::try_from_args(args) {
            Ok(options) => options,
            Err(error) => {
                let _ = error.print();
                return error.exit_code();
            }
        };
        return match events.describe(&options) {
            Ok(description) => {
                println!("{description}");
                0
            }
            Err(error) => {
                eprintln!("error: {error}");
                1
            }
        };
    }

    let options = Options::try_from_args(&args).unwrap_or_else(|error| error.exit());
    if matches!(options.action, Action::Run)
        && options.format == RunFormat::Json
        && options.run_report.is_none()
    {
        return run_report::isolated(&args);
    }

    let result = if matches!(options.action, Action::Profile) {
        options
            .profile_working_dir
            .as_ref()
            .map_or(Ok(()), |directory| {
                std::env::set_current_dir(directory)
                    .map_err(|e| Error::message(format!("set profiling workload directory: {e}")))
            })
    } else {
        Ok(())
    };
    let result = result.and_then(|()| match options.action {
        Action::List => events.list(&options),
        Action::Run => events.run(&options),
        Action::Bench | Action::Profile => events.bench(&options),
    });
    let result = result.and_then(|()| {
        if matches!(options.action, Action::Profile) && !options.smoke {
            if let Some(path) = &options.profile_status {
                std::fs::write(path, b"ok\n").map_err(|e| {
                    Error::message(format!("write profiling completion status: {e}"))
                })?;
            }
        }
        Ok(())
    });
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_contain_themselves_and_descendants_but_not_siblings() {
        let cases = [
            ("winter::y2019", true),
            ("winter::y2019::day01", true),
            ("winter::y2019x", false),
            ("winter::y2019:", false),
            ("winter", false),
        ];

        for (path, expected) in cases {
            assert_eq!(within_module(path, "winter::y2019"), expected, "{path}");
        }
    }

    #[test]
    fn p_selects_parts_for_runtime_entry_points() {
        for action in ["run", "list", "bench", "profile"] {
            let options =
                Options::try_parse_from(["aoc-harness", action, "-d", "1", "-p", "part2"]).unwrap();

            assert_eq!(options.part, Some(2));
        }
    }

    #[test]
    fn day_selection_accepts_single_comma_separated_and_repeated_days() {
        let cases: &[(&[&str], &[u8])] = &[
            (&["run", "--day", "4"], &[4]),
            (&["run", "--day", "1,4"], &[1, 4]),
            (&["--day", "1", "run", "--day", "4"], &[1, 4]),
            (&["run", "--day=1,4"], &[1, 4]),
        ];

        for (args, expected) in cases {
            let args = std::iter::once("aoc-harness").chain(args.iter().copied());

            let options = Options::try_parse_from(args).unwrap();

            assert_eq!(options.days(), *expected);
            assert!(!options.all_days());
        }
    }

    #[test]
    fn all_selects_every_year_day_or_variant() {
        let parse = |args: &[&str]| {
            Options::try_from_args(std::iter::once("aoc-harness").chain(args.iter().copied()))
                .unwrap()
        };

        let everything = parse(&["run", "--year", "all", "--day", "all", "--solution", "all"]);
        let part = parse(&["bench", "-d", "all", "-p", "2"]);
        let named = parse(&["run", "-d", "4", "-p", "1", "--solution", "fast"]);
        let specific = parse(&["run", "--year", "2019", "--day", "4"]);

        assert!(everything.all_years() && everything.all_days() && everything.all_solutions());
        assert_eq!(everything.event_year(), None);
        assert!(everything.days().is_empty());
        assert_eq!(everything.solution_name(), None);
        assert!(part.all_days());
        assert_eq!(part.part, Some(2));
        assert_eq!(named.solution_name(), Some("fast"));
        assert!(!named.all_solutions());
        assert_eq!(specific.event_year(), Some(2019));
        assert!(!specific.all_years() && !specific.all_days());
    }

    #[test]
    fn day_selection_rejects_out_of_range_days_and_conflicting_selectors() {
        let cases: &[&[&str]] = &[
            &["run", "--days", "1,4"],
            &["run", "--day", "0"],
            &["run", "--day", "1,26"],
            &["run", "--day", "1,all"],
            &["run", "--day", "all", "--day", "4"],
            &["run", "--all-days"],
            &["run", "--all-solutions"],
            &["run", "--day", "all", "--input", "input.txt"],
            &["run", "--year", "all", "--day", "1", "--input", "input.txt"],
            &["run", "--year", "everything"],
            &["run", "--day", "1", "--solution", "variant"],
        ];

        for args in cases {
            let input = std::iter::once("aoc-harness").chain(args.iter().copied());

            let result = Options::try_from_args(input);

            assert!(result.is_err(), "unexpectedly accepted {args:?}");
        }
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    fn never_run(_: &mut Shared<'_>, _: bool) -> Result<Invocation, Error> {
        panic!("describe ran a solver")
    }
    fn never_execute(_: &mut Shared<'_>, _: bool) -> Result<(), Error> {
        panic!("describe executed a solver")
    }
    fn never_bench(_: &mut criterion::Criterion, _: &str) {
        panic!("describe benchmarked")
    }
    fn never_check(_: &str) -> Result<(), Error> {
        panic!("describe checked a generator")
    }
    const fn solution(day: u8, name: &'static str, named: bool) -> Solution {
        Solution {
            day,
            part: 1,
            name,
            named,
            explicit_default: false,
            run: never_run,
            execute: never_execute,
            bench: never_bench,
            input: || key(&RawStr::parse),
        }
    }
    static SOLUTIONS: [Solution; 3] = [
        solution(1, "default", false),
        solution(2, "default", false),
        solution(2, "variant", true),
    ];

    #[test]
    fn describe_validates_plans_without_input_or_user_work() {
        let registry = Registry {
            year: 2025,
            manifest_dir: "/no/such/consumer",
            solutions: &SOLUTIONS,
            generators: &[],
        };
        let run = Options::default();
        let bench = Options {
            action: Action::Bench,
            day: vec![Selector::One(2)],
            part: Some(1),
            solution: Some(Selector::One("variant".into())),
            ..Default::default()
        };

        let latest = registry.describe(&run).unwrap();
        let variants = registry.describe(&bench).unwrap();

        assert_eq!(latest["required_input_days"], serde_json::json!([2]));
        assert_eq!(latest["selection"][0]["name"], "default");
        assert_eq!(variants["selection"][0]["name"], "variant");
        assert_eq!(variants["defaults"], serde_json::json!([]));
        assert_eq!(registry.plan(&bench).unwrap().required.len(), 1);
        assert!(registry
            .describe(&Options {
                filter: Some("[".into()),
                ..bench.clone()
            })
            .is_err());
        assert!(registry
            .describe(&Options {
                filter: Some("no-family".into()),
                ..bench
            })
            .is_err());
        assert!(registry
            .describe(&Options {
                day: vec![Selector::One(25)],
                ..run
            })
            .is_err());
    }

    #[test]
    fn profiling_selects_default_workloads_and_only_their_required_inputs() {
        let registry = Registry {
            year: 2025,
            manifest_dir: "/no/such/consumer",
            solutions: &SOLUTIONS,
            generators: &[],
        };
        let options = Options {
            action: Action::Profile,
            family: vec![ProfileFamily::Solver],
            ..Default::default()
        };

        let latest = registry.describe(&options).unwrap();
        let filtered = registry
            .describe(&Options {
                day: vec![Selector::All],
                filter: Some("day1/".into()),
                ..options.clone()
            })
            .unwrap();
        let multiple = registry
            .describe(&Options {
                day: vec![Selector::All],
                ..options.clone()
            })
            .unwrap();
        let full = registry
            .describe(&Options {
                day: vec![Selector::All],
                family: vec![ProfileFamily::FullRun],
                ..options
            })
            .unwrap();

        assert_eq!(
            latest["profile_workloads"],
            serde_json::json!(["solver/day2/part1/default"])
        );
        assert_eq!(latest["selection"].as_array().unwrap().len(), 1);
        assert_eq!(filtered["required_input_days"], serde_json::json!([1]));
        assert_eq!(
            multiple["profile_workloads"],
            serde_json::json!(["solver/day1/part1/default", "solver/day2/part1/default"])
        );
        assert_eq!(
            full["profile_workloads"],
            serde_json::json!(["full-run/2025"])
        );
        assert_eq!(full["required_input_days"], serde_json::json!([1, 2]));
    }

    #[test]
    fn families_and_filters_select_the_same_workloads_for_benchmarks_and_profiles() {
        static GENERATORS: [Generator; 1] = [Generator {
            day: 2,
            part: 0,
            name: "default",
            bench: never_bench,
            check: never_check,
        }];
        let registry = Registry {
            year: 2025,
            manifest_dir: "/no/such/consumer",
            solutions: &SOLUTIONS,
            generators: &GENERATORS,
        };

        for action in ["bench", "profile"] {
            let options = |args: &[&str]| {
                Options::try_parse_from(
                    [
                        "aoc-harness",
                        action,
                        "--day",
                        "2",
                        "--part",
                        "1",
                        "--solution",
                        "variant",
                    ]
                    .into_iter()
                    .chain(args.iter().copied()),
                )
                .unwrap()
            };
            let default = registry.plan(&options(&[])).unwrap().labels();

            assert_eq!(
                default,
                [format!(
                    "{}/day2/part1/variant",
                    if action == "bench" {
                        "solver"
                    } else {
                        "end-to-end"
                    }
                )]
            );

            let combined = registry
                .plan(&options(&[
                    "--family",
                    "generator,solver",
                    "--family",
                    "end-to-end,full-run",
                    "--family",
                    "solver",
                ]))
                .unwrap()
                .labels();

            assert_eq!(
                combined,
                [
                    "generator/day2/default",
                    "solver/day2/part1/variant",
                    "end-to-end/day2/part1/variant",
                    "full-run/2025-day-2-part-1",
                ]
            );

            let filtered = registry
                .plan(&options(&[
                    "--family",
                    "generator,solver",
                    "--filter",
                    "^generator/",
                ]))
                .unwrap()
                .labels();

            assert_eq!(filtered, ["generator/day2/default"]);
            assert!(registry
                .plan(&options(&["--family", "solver", "--filter", "^generator/"]))
                .is_err());
        }
    }
}

#[cfg(test)]
mod events_tests {
    use super::*;

    fn never_run(_: &mut Shared<'_>, _: bool) -> Result<Invocation, Error> {
        panic!("selection ran a solver")
    }
    fn never_execute(_: &mut Shared<'_>, _: bool) -> Result<(), Error> {
        panic!("selection executed a solver")
    }
    fn never_bench(_: &mut criterion::Criterion, _: &str) {
        panic!("selection benchmarked")
    }
    const fn solution(day: u8) -> Solution {
        Solution {
            day,
            part: 1,
            name: "default",
            named: false,
            explicit_default: false,
            run: never_run,
            execute: never_execute,
            bench: never_bench,
            input: || key(&RawStr::parse),
        }
    }
    const fn registry(year: u16, solutions: &'static [Solution]) -> Registry {
        Registry {
            year,
            manifest_dir: "/no/such/consumer",
            solutions,
            generators: &[],
        }
    }
    static OLDER: [Solution; 1] = [solution(1)];
    static NEWER: [Solution; 2] = [solution(1), solution(2)];
    static REGISTRIES: [Registry; 2] = [registry(2025, &NEWER), registry(2019, &OLDER)];

    fn events(default_year: Option<u16>) -> Events {
        Events {
            default_year,
            registries: &REGISTRIES,
        }
    }

    fn options(args: &[&str]) -> Options {
        Options::try_parse_from(std::iter::once("aoc-harness").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn year_is_parsed_for_every_action_and_validated() {
        for action in ["run", "list", "bench", "profile"] {
            let parsed = options(&[action, "--year", "2019"]);

            assert_eq!(parsed.year, Some(Selector::One(2019)));
        }
        for year in ["2014", "0", "twenty", "-1", "65536"] {
            let result = Options::try_parse_from(["aoc-harness", "run", "--year", year]);

            assert!(result.is_err(), "unexpectedly accepted {year}");
        }
        assert_eq!(Options::default().year, None);
    }

    #[test]
    fn explicit_default_ambiguous_and_unknown_years() {
        let defaulted = events(Some(2025));
        let ambiguous = events(None);

        let explicit = ambiguous.registry(Some(2019)).unwrap();
        let default = defaulted.registry(None).unwrap();
        let unclear = ambiguous.registry(None).err().unwrap().to_string();
        let unknown = defaulted.registry(Some(2018)).err().unwrap().to_string();

        assert_eq!(explicit.year, 2019);
        assert_eq!(default.year, 2025);
        assert!(unclear.contains("several event years are registered (2019, 2025)"));
        assert!(unclear.contains("--year"));
        assert!(unknown.contains("event year 2018 is not registered; registered years: 2019, 2025"));
    }

    #[test]
    fn describe_reports_the_selected_and_registered_years() {
        let ambiguous = events(None);

        let older = ambiguous
            .describe(&options(&["run", "--year", "2019"]))
            .unwrap();
        let newer = events(Some(2025)).describe(&options(&["run"])).unwrap();
        let capabilities = ambiguous.capabilities();

        assert_eq!(older["year"], 2019);
        assert_eq!(older["years"], serde_json::json!([2019, 2025]));
        assert_eq!(older["required_input_days"], serde_json::json!([1]));
        assert!(older["capabilities"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("years-v1")));
        assert_eq!(newer["year"], 2025);
        assert_eq!(newer["required_input_days"], serde_json::json!([2]));
        assert!(ambiguous.describe(&options(&["run"])).is_err());
        assert!(ambiguous
            .describe(&options(&["run", "--year", "2018"]))
            .is_err());
        assert_eq!(capabilities["years"], serde_json::json!([2019, 2025]));
        assert_eq!(capabilities["default_year"], serde_json::Value::Null);
        assert!(capabilities["capabilities"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("years-v1")));
        for description in [&older, &capabilities] {
            assert_eq!(description["runtime_version"], env!("CARGO_PKG_VERSION"));
            assert_eq!(description["protocols"], serde_json::json!([1]));
        }
    }

    #[test]
    fn unsupported_protocols_explain_which_side_to_upgrade() {
        let protocol = |value: &str| unsupported_protocol(Some(std::ffi::OsStr::new(value)));

        let older_cli = protocol("0").unwrap();
        let newer_cli = protocol("2").unwrap();
        let missing = unsupported_protocol(None).unwrap();

        assert!(protocol("1").is_none());
        assert_eq!(older_cli.0["error"], "unsupported-protocol");
        assert_eq!(older_cli.0["requested"], 0);
        assert_eq!(older_cli.0["protocols"], serde_json::json!([1]));
        assert_eq!(older_cli.0["runtime_version"], env!("CARGO_PKG_VERSION"));
        assert!(older_cli.1.contains("needs aoc-harness-cli 0.1.0 or later"));
        assert!(older_cli
            .1
            .contains("Fix: cargo install aoc-harness-cli --locked"));
        assert!(newer_cli
            .1
            .contains("upgrade the solution's aoc-harness dependency"));
        assert_eq!(missing.0["requested"], serde_json::Value::Null);
        assert!(missing.1.contains("needs --protocol"));
    }

    #[test]
    fn criterion_reports_are_scoped_by_year_only_in_multi_year_crates() {
        let multi = events(Some(2025));
        let single = Events {
            default_year: Some(2025),
            registries: &REGISTRIES[..1],
        };
        let report_dir = |events: &Events, args: &[&str]| {
            let options = options(args);
            let registry = events.registry(options.event_year()).unwrap();

            events.report_dir(registry, &options)
        };

        let older = report_dir(&multi, &["bench", "--year", "2019"]);
        let newer = report_dir(&multi, &["bench"]);
        let unscoped = report_dir(&single, &["bench"]);
        let explicit = report_dir(
            &multi,
            &["bench", "--year", "2019", "--report-dir", "/given"],
        );

        assert_eq!(older, Path::new("/no/such/consumer/target/criterion/2019"));
        assert_eq!(newer, Path::new("/no/such/consumer/target/criterion/2025"));
        assert_eq!(unscoped, Path::new("/no/such/consumer/target/criterion"));
        assert_eq!(explicit, Path::new("/given"));
    }

    #[test]
    fn listing_without_a_year_covers_every_year_in_order() {
        let ambiguous = events(None);
        let registry = |year| ambiguous.registry(Some(year)).unwrap();

        let older = registry(2019).listing(&options(&["list"])).unwrap();
        let newer = registry(2025).listing(&options(&["list"])).unwrap();
        let narrowed = registry(2019).listing(&options(&["list", "--day", "2"]));

        assert_eq!(older, ["2019 day 1 part 1 [default] (selected default)"]);
        assert_eq!(newer.len(), 2);
        assert!(narrowed.is_err());
        ambiguous.list(&options(&["list"])).unwrap();
        ambiguous.list(&options(&["list", "--day", "2"])).unwrap();
        ambiguous
            .list(&options(&["list", "--year", "2019"]))
            .unwrap();
        assert!(ambiguous.list(&options(&["list", "--day", "3"])).is_err());
        assert!(ambiguous.list(&options(&["list", "--day", "1,3"])).is_err());
        assert!(ambiguous
            .list(&options(&["list", "--year", "2019", "--day", "2"]))
            .is_err());
        assert!(ambiguous
            .list(&options(&["list", "--year", "2018"]))
            .is_err());
    }

    #[test]
    fn listing_without_a_year_keeps_days_another_year_lacks() {
        let ambiguous = events(None);

        let listing = ambiguous
            .listing(&options(&["list", "--day", "1,2"]))
            .unwrap();

        assert_eq!(listing.len(), 3);
        assert!(listing[0].starts_with("2019 day 1 "));
        assert!(listing[2].starts_with("2025 day 2 "));
    }

    #[test]
    fn year_all_covers_each_year_with_its_own_days() {
        let defaulted = events(Some(2025));
        let years = |args: &[&str]| -> Vec<(u16, Vec<u8>)> {
            defaulted
                .scopes(&options(args))
                .unwrap()
                .into_iter()
                .map(|(registry, options)| {
                    let days = registry
                        .select(&options, false)
                        .unwrap()
                        .iter()
                        .map(|s| s.day)
                        .collect();
                    (registry.year, days)
                })
                .collect()
        };

        let latest = years(&["run", "--year", "all"]);
        let every = years(&["run", "--year", "all", "--day", "all"]);
        let narrowed = years(&["bench", "--year", "all", "--day", "2"]);
        let default = years(&["run"]);
        let listed = years(&["list", "--year", "all"]);

        assert_eq!(latest, [(2019, vec![1]), (2025, vec![2])]);
        assert_eq!(every, [(2019, vec![1]), (2025, vec![1, 2])]);
        assert_eq!(narrowed, [(2025, vec![2])]);
        assert_eq!(default, [(2025, vec![2])]);
        assert_eq!(listed, every);
        assert!(defaulted
            .scopes(&options(&["run", "--year", "all", "--day", "3"]))
            .is_err());
    }

    #[test]
    fn describe_with_year_all_returns_one_plan_per_covered_year() {
        let ambiguous = events(None);

        let description = ambiguous
            .describe(&options(&["run", "--year", "all", "--day", "1,2"]))
            .unwrap();
        let plans = description["plans"].as_array().unwrap();

        assert_eq!(description["action"], "run");
        assert_eq!(description["years"], serde_json::json!([2019, 2025]));
        assert!(description["capabilities"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("select-all-v1")));
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0]["year"], 2019);
        assert_eq!(plans[0]["requested_days"], serde_json::json!([1]));
        assert_eq!(plans[0]["required_input_days"], serde_json::json!([1]));
        assert_eq!(plans[1]["year"], 2025);
        assert_eq!(plans[1]["requested_days"], serde_json::json!([1, 2]));
        assert_eq!(plans[1]["required_input_days"], serde_json::json!([1, 2]));
    }

    #[test]
    fn year_all_scopes_an_explicit_report_directory_by_year() {
        let multi = events(Some(2025));
        let single = Events {
            default_year: Some(2025),
            registries: &REGISTRIES[..1],
        };
        let all = options(&["bench", "--year", "all", "--report-dir", "/given"]);

        let older = multi.report_dir(multi.registry(Some(2019)).unwrap(), &all);
        let only = single.report_dir(single.registry(Some(2025)).unwrap(), &all);

        assert_eq!(older, Path::new("/given/2019"));
        assert_eq!(only, Path::new("/given"));
    }
}

#[cfg(test)]
mod input_dir_tests {
    use super::*;

    fn package(metadata: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            format!("[package]\nname = 'winter'\nversion = '0.1.0'\n{metadata}"),
        )
        .unwrap();
        dir
    }

    #[test]
    fn root_defaults_to_input_beside_the_manifest_and_honors_overrides() {
        let default = package("");
        let relative = package("[package.metadata.aoc-harness]\ninput-dir = '../shared inputs'\n");
        let absolute = tempfile::tempdir().unwrap();
        let pinned = package(&format!(
            "[package.metadata.aoc-harness]\ninput-dir = {}\n",
            toml::Value::String(absolute.path().to_str().unwrap().into())
        ));

        let default_dir = InputDir::from_manifest_dir(default.path()).unwrap();
        let relative_dir = InputDir::from_manifest_dir(relative.path()).unwrap();
        let pinned_dir = InputDir::from_manifest_dir(pinned.path()).unwrap();

        assert_eq!(default_dir.root(), default.path().join("input"));
        assert_eq!(
            default_dir.file(2025, 3),
            default.path().join("input/2025/day3.txt")
        );
        assert_eq!(
            relative_dir.root(),
            relative.path().join("../shared inputs")
        );
        assert_eq!(pinned_dir.root(), absolute.path());
    }

    #[test]
    fn invalid_or_missing_manifests_are_errors() {
        let missing = tempfile::tempdir().unwrap();
        let cases = [
            "[package.metadata.aoc-harness]\ninput-dir = ''\n",
            "[package.metadata.aoc-harness]\ninput-dir = 7\n",
            "[package.metadata.aoc-harness]\ninput-dir = ['a']\n",
        ];

        let error = InputDir::from_manifest_dir(missing.path()).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        assert!(error.to_string().contains("Cargo.toml"));
        for metadata in cases {
            let dir = package(metadata);

            let error = InputDir::from_manifest_dir(dir.path()).unwrap_err();

            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{metadata}");
            assert!(error.to_string().contains("input-dir"), "{metadata}");
        }
    }

    #[test]
    fn lookup_prefers_unpadded_then_padded_names_under_the_configured_root() {
        let dir = package("[package.metadata.aoc-harness]\ninput-dir = 'puzzles'\n");
        let year = dir.path().join("puzzles/2025");
        std::fs::create_dir_all(&year).unwrap();
        std::fs::write(year.join("day01.txt"), "padded").unwrap();
        std::fs::write(year.join("day2.txt"), "unpadded").unwrap();
        std::fs::write(year.join("day02.txt"), "ignored").unwrap();
        let inputs = InputDir::from_manifest_dir(dir.path()).unwrap();

        let padded = inputs.find(2025, 1).unwrap();
        let unpadded = inputs.find(2025, 2).unwrap();
        let absent = inputs.find(2025, 3).unwrap();

        assert_eq!(padded, year.join("day01.txt"));
        assert_eq!(unpadded, year.join("day2.txt"));
        assert_eq!(absent, year.join("day3.txt"));
    }

    #[test]
    fn input_path_keeps_the_default_layout_without_a_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let year = dir.path().join("input/2025");
        std::fs::create_dir_all(&year).unwrap();
        std::fs::write(year.join("day01.txt"), "padded").unwrap();

        let path = input_path(dir.path(), 2025, 1).unwrap();

        assert_eq!(path, year.join("day01.txt"));
    }

    #[test]
    fn registry_reads_inputs_from_the_configured_root() {
        let dir = package("[package.metadata.aoc-harness]\ninput-dir = 'puzzles'\n");
        let year = dir.path().join("puzzles/2025");
        std::fs::create_dir_all(&year).unwrap();
        std::fs::write(year.join("day4.txt"), "configured\n\n").unwrap();
        std::fs::create_dir_all(dir.path().join("input/2025")).unwrap();
        std::fs::write(dir.path().join("input/2025/day4.txt"), "default").unwrap();
        let manifest_dir: &'static str =
            Box::leak(dir.path().to_str().unwrap().to_owned().into_boxed_str());
        let registry = Registry {
            year: 2025,
            manifest_dir,
            solutions: &[],
            generators: &[],
        };

        let raw = registry.read_input(4).unwrap();

        assert_eq!(raw, "configured");
    }
}
