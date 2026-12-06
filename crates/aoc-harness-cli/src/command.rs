use super::profiling::{ProfileOptions, Profiler};
use super::BuildOptions;
use aoc_harness::Selector;
use clap::{Arg, ArgAction, Command, CommandFactory, FromArgMatches};
use std::{ffi::OsString, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Run,
    List,
    Bench,
    Profile,
    Input,
    Generate,
    Credentials,
}

impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::List => "list",
            Self::Bench => "bench",
            Self::Profile => "profile",
            Self::Input => "input",
            Self::Generate => "generate",
            Self::Credentials => "credentials",
        }
    }
}

/// When `run`, `bench`, and `profile` fetch missing default inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Download {
    /// Fetch missing inputs when online and the runtime can describe them.
    Missing,
    /// `--download`: report every input and fail if fetching is impossible.
    Always,
    /// `--no-download`, `--input`, or a command that reads no inputs.
    Never,
}

pub(crate) struct Request {
    pub build: BuildOptions,
    pub action: Action,
    pub runtime: Vec<OsString>,
    pub year: Option<u16>,
    pub all_years: bool,
    pub days: Vec<u8>,
    pub all_days: bool,
    pub json: bool,
    pub day_template: Option<PathBuf>,
    pub dry_run: bool,
    pub download: Download,
    pub session_file: Option<PathBuf>,
    pub open: bool,
    pub smoke: bool,
    pub profiling: Option<ProfileOptions>,
}

fn flag(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .action(ArgAction::SetTrue)
        .help(help)
}

fn value(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name).long(name).help(help)
}

fn action_command(action: Action) -> Command {
    let name = action.name();
    if action == Action::Credentials {
        return Command::new(name)
            .about("Inspect the user-managed session source without printing its value")
            .subcommand_required(true)
            .arg(
                value(
                    "session-file",
                    "Read this file instead of the environment or home file",
                )
                .global(true)
                .value_parser(clap::value_parser!(PathBuf)),
            )
            .subcommand(
                Command::new("status").about("Validate the selected session locally; no HTTP"),
            );
    }
    let about = match action {
        Action::Run => "Run solutions for the latest registered day by default",
        Action::List => "List every registered day and mark default variants",
        Action::Bench => {
            "Benchmark the latest registered day, including variants; defaults to solvers"
        }
        Action::Profile => "Profile workloads from the latest registered day by default",
        Action::Input => "Download inputs for an aoc_lib! event year without compiling solutions",
        Action::Generate => "Create day modules offline without compiling solutions",
        _ => unreachable!(),
    };
    let execution = matches!(
        action,
        Action::Run | Action::List | Action::Bench | Action::Profile
    );
    let year = if action == Action::Generate {
        value(
            "year",
            "Registered event year; defaults to the only year or aoc_lib!'s default_year",
        )
        .value_name("YEAR")
        .value_parser(aoc_harness::parse_year)
    } else {
        value(
            "year",
            if action == Action::List {
                "Registered event year, or all; defaults to the only or default_year, and list shows every year"
            } else {
                "Registered event year, or all; defaults to the only year or aoc_lib!'s default_year"
            },
        )
        .value_name("YEAR|all")
        .value_parser(aoc_harness::parse_year_selector)
    };
    let day = if action == Action::Generate {
        value(
            "day",
            "Days 1-25, numeric or dayN, comma-separated or repeated",
        )
        .value_name("DAYS")
        .value_parser(aoc_harness::parse_day)
    } else {
        value(
            "day",
            "Days 1-25, numeric or dayN, comma-separated or repeated, or all",
        )
        .value_name("DAYS|all")
        .value_parser(aoc_harness::parse_day_selector)
    };
    let mut command = BuildOptions::command().name(name)
        .bin_name(format!("cargo aoc-harness {name}"))
        .about(about).version(env!("CARGO_PKG_VERSION"))
        .mut_arg("color", |arg| arg.hide(action != Action::Bench))
        .after_help(format!("Examples:\n  cargo aoc-harness {name} --day 4\n  cargo aoc-harness {name} --day 1,3\n  cargo aoc-harness {name} --year all --day all\n\nAll options may appear before or after the command."))
        .next_help_heading("Selection options")
        .arg(year)
        .arg(day.short('d').value_delimiter(',').action(ArgAction::Append));
    if execution {
        command = command
            .arg(
                flag(
                    "all-year-modules",
                    "Compile every year module and keep the usual year selection for this command",
                )
                .help_heading("Build options"),
            )
            .arg(
                value("part", "Part 1 or 2, numeric or partN")
                    .short('p')
                    .requires("day")
                    .value_parser(aoc_harness::parse_part),
            )
            .arg(
                value(
                    "solution",
                    if action == Action::Run {
                        "Named solution (needs --day and --part), or all to run every variant and fail if displayed answers disagree"
                    } else {
                        "Named solution (needs --day and --part), or all for every variant"
                    },
                )
                .value_name("NAME|all"),
            );
    }
    if action == Action::Run {
        command = command
            .after_help("Examples:\n  cargo aoc-harness run --day 4\n  cargo aoc-harness run --day 1 --solution all\n  cargo aoc-harness run --day all --format json\n  cargo aoc-harness run --year all --day all\n\n--solution all compares displayed answers exactly, including whitespace.\nDisagreements cause a nonzero exit after execution completes.\nJSON stdout contains one report; build, download, and solution output goes to stderr.\nAll options may appear before or after the command.")
            .arg(
                value(
                    "format",
                    "Output format; JSON preserves answer text and reports integer nanoseconds",
                )
                .value_parser(clap::value_parser!(aoc_harness::RunFormat))
                .default_value("human"),
            );
    }
    if matches!(action, Action::Run | Action::Bench | Action::Profile) {
        command = command
            .arg(flag(
                "debug-info",
                "Include debug symbols without changing optimization or stripping them",
            ))
            .arg(
                value("input", "Alternate input for exactly one selected day")
                    .short('i')
                    .value_parser(clap::value_parser!(PathBuf))
                    .requires("day")
                    .conflicts_with("download"),
            )
            .arg(flag(
                "download",
                "Report every default input and fail if missing ones cannot be fetched",
            ))
            .arg(
                flag(
                    "no-download",
                    "Never fetch missing default inputs (fetched by default unless offline)",
                )
                .conflicts_with("download"),
            )
            .arg(
                value("session-file", "Override the shared session source")
                    .value_parser(clap::value_parser!(PathBuf))
                    .conflicts_with("no-download"),
            );
    }
    if action == Action::Input {
        command = command
            .after_help("Examples:\n  cargo aoc-harness input --day 1\n  cargo aoc-harness input --day all\n  cargo aoc-harness input --year 2019 --day all\n  cargo aoc-harness input --year all --day all\n\nThe selected package's aoc_lib! declaration supplies the event year: --year selects one\nof its registered years, or all of them, defaulting to the only year or default_year.\n--day all selects every released day of each selected event.\nWithout --day, today's day is selected only during that event's release window.\nWith --year all, years where no selected day is available are skipped.\nAll options may appear before or after the command.")
            .arg(
                value("session-file", "Override the shared session source")
                    .value_parser(clap::value_parser!(PathBuf)),
            );
    }
    if action == Action::Generate {
        command = command
            .mut_arg("day", |arg| arg.required(true))
            .arg(
                value(
                    "day-template",
                    "Override the day template (supports @DAY@ and @YEAR@, defaults to the package's templates/day.rs when present)",
                )
                .long("template")
                .value_name("PATH")
                .value_parser(clap::value_parser!(PathBuf)),
            )
            .arg(flag(
                "dry-run",
                "Print proposed paths and a diff without writing",
            ));
    }
    if matches!(action, Action::Bench | Action::Profile) {
        command = command
            .next_help_heading("Workload options")
            .arg(
                value("family", "Workload families, comma-separated or repeated")
                    .value_parser(clap::value_parser!(aoc_harness::ProfileFamily))
                    .value_delimiter(',')
                    .action(ArgAction::Append)
                    .default_value(if action == Action::Bench {
                        "solver"
                    } else {
                        "end-to-end"
                    }),
            )
            .arg(value(
                "filter",
                "Regex narrowing the selected workload families",
            ));
    }
    if action == Action::Bench {
        command = command
            .after_help("Examples:\n  cargo aoc-harness bench --day 4\n  cargo aoc-harness bench --day 1,3 --family generator,solver\n  cargo aoc-harness bench --day all --family full-run\n  cargo aoc-harness bench --day 4 --save-baseline before\n  cargo aoc-harness bench --day 4 --baseline before\n\nUse comma-separated values or repeat --family to select multiple families.\nChoose one baseline operation per measured run; neither works with --smoke.\nBaseline names are single directory components excluding base, new, change, report, and profile.\nAll options may appear before or after the command.")
            .next_help_heading("Benchmark options")
            .arg(
                value("sample-size", "Samples per benchmark (at least 10)")
                    .value_parser(clap::value_parser!(u64).range(10..)),
            )
            .arg(value("warm-up-time", "Warmup seconds").value_parser(seconds))
            .arg(value("measurement-time", "Measurement seconds").value_parser(seconds))
            .arg(flag(
                "smoke",
                "Execute each selected workload once; no measurements or reports",
            ))
            .arg(value("save-baseline", "Save selected measurements as NAME, replacing those references")
                .value_name("NAME").value_parser(aoc_harness::parse_baseline_name)
                .conflicts_with_all(["baseline", "smoke"]))
            .arg(value("baseline", "Compare with NAME without changing it; fail for missing workloads")
                .value_name("NAME").value_parser(aoc_harness::parse_baseline_name)
                .conflicts_with_all(["save-baseline", "smoke"]))
            .arg(
                flag("open", "Open the successful measured HTML report")
                    .short('o')
                    .conflicts_with("smoke"),
            );
    }
    if action == Action::Profile {
        command = command
            .after_help("Examples:\n  cargo aoc-harness profile --day 4 --part 2\n  cargo aoc-harness profile --day 4 --family generator,solver --profiler flamegraph\n  cargo aoc-harness profile --day all --family full-run\n\nUse comma-separated values or repeat --family to select multiple families.\nEach workload gets its own recording; --duration applies to each workload.\nAll options may appear before or after the command.")
            .next_help_heading("Profiling options")
            .arg(
                value(
                    "profiler",
                    "External profiler to launch; install it separately",
                )
                .value_parser(clap::value_parser!(Profiler))
                .default_value("samply"),
            )
            .arg(
                value(
                    "duration",
                    "Approximate seconds per workload; an active solver call finishes normally",
                )
                .value_parser(aoc_harness::profile_seconds)
                .default_value("10"),
            )
            .arg(
                value(
                    "output",
                    "Recording path, or directory for multiple workloads; defaults under target/aoc-harness/profiles",
                )
                .short('o')
                .value_parser(clap::value_parser!(PathBuf)),
            )
            .arg(value(
                "template",
                "xctrace recording template (default: Time Profiler)",
            ));
    }
    command
}

fn seconds(value: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 1e-9 && *v <= 86400.)
        .ok_or_else(|| "expected seconds between 0.000000001 and 86400".into())
}

const ACTIONS: [Action; 7] = [
    Action::Run,
    Action::List,
    Action::Bench,
    Action::Profile,
    Action::Input,
    Action::Generate,
    Action::Credentials,
];

// Use the same clap schema to identify option values while moving a command to
// the front. This preserves before/after options and values named "run" or "bench".
pub(crate) fn parse(mut args: Vec<OsString>) -> Result<Request, clap::Error> {
    let schemas: Vec<_> = ACTIONS.into_iter().map(action_command).collect();
    let mut takes_value = std::collections::HashSet::new();
    for schema in &schemas {
        for arg in schema.get_arguments() {
            if arg.get_action().takes_values() {
                if let Some(long) = arg.get_long() {
                    takes_value.insert(format!("--{long}"));
                }
                if let Some(aliases) = arg.get_visible_aliases() {
                    for alias in aliases {
                        takes_value.insert(format!("--{alias}"));
                    }
                }
                if let Some(short) = arg.get_short() {
                    takes_value.insert(format!("-{short}"));
                }
            }
        }
    }
    let mut action = Action::Run;
    let mut position = None;
    let mut skip = false;
    for (index, arg) in args.iter().enumerate() {
        if skip {
            skip = false;
            continue;
        }
        let text = arg.to_string_lossy();
        if takes_value.contains(text.as_ref()) {
            skip = true;
            continue;
        }
        if let Some(found) = ACTIONS.iter().find(|a| a.name() == text) {
            action = *found;
            position = Some(index);
            break;
        }
    }
    if args.first().is_some_and(|a| a == "help") {
        if let Some(index) = position {
            args.remove(index);
        }
        args.remove(0);
        args.push("--help".into());
    } else if let Some(index) = position {
        args.remove(index);
    }
    let overview = position.is_none() && args.iter().any(|a| a == "--help" || a == "-h");
    let mut schema = action_command(action);
    if position.is_none() {
        schema = schema.name("aoc-harness").bin_name("cargo aoc-harness");
    }
    if overview {
        schema = schema.name("aoc-harness").bin_name("cargo aoc-harness")
            .after_help("Omit the command to run the latest registered day. All options may appear before or after the command.");
        for command in schemas {
            schema = schema.subcommand(command);
        }
    }
    let matches =
        schema.try_get_matches_from(std::iter::once(OsString::from("aoc-harness")).chain(args))?;
    let get_flag = |name| {
        matches
            .try_get_one::<bool>(name)
            .ok()
            .flatten()
            .copied()
            .unwrap_or(false)
    };
    let get_path = |name| matches.try_get_one::<PathBuf>(name).ok().flatten().cloned();
    let conflict =
        |message: &str| clap::Error::raw(clap::error::ErrorKind::ArgumentConflict, message);

    let selected_days: Vec<Selector<u8>> = match matches.try_get_many::<Selector<u8>>("day") {
        Ok(days) => days.into_iter().flatten().copied().collect(),
        Err(_) => matches
            .try_get_many::<u8>("day")
            .ok()
            .flatten()
            .into_iter()
            .flatten()
            .map(|day| Selector::One(*day))
            .collect(),
    };
    let all_days = selected_days.contains(&Selector::All);
    if all_days && selected_days.len() > 1 {
        return Err(conflict("--day all cannot be combined with specific days"));
    }
    let mut days: Vec<u8> = selected_days
        .iter()
        .filter_map(|day| match day {
            Selector::One(day) => Some(*day),
            Selector::All => None,
        })
        .collect();
    days.sort_unstable();
    days.dedup();

    let (year, all_years) = match matches.try_get_one::<Selector<u16>>("year") {
        Ok(Some(Selector::All)) => (None, true),
        Ok(Some(Selector::One(year))) => (Some(*year), false),
        Ok(None) => (None, false),
        Err(_) => (
            matches.try_get_one::<u16>("year").ok().flatten().copied(),
            false,
        ),
    };

    let solution = matches.try_get_one::<String>("solution").ok().flatten();
    let part = matches.try_get_one::<u8>("part").ok().flatten();
    if solution.is_some_and(|name| name != "all") && part.is_none() {
        return Err(clap::Error::raw(
            clap::error::ErrorKind::MissingRequiredArgument,
            "--solution <NAME> requires --day and --part; use --solution all to select every variant",
        ));
    }
    let mut build = if action == Action::Credentials {
        BuildOptions::default()
    } else {
        BuildOptions::from_arg_matches(&matches)?
    };
    if build.profile.is_empty() {
        build.profile = "release".into();
    }
    build.debug_info = action == Action::Profile || get_flag("debug-info");
    build.all_year_modules = get_flag("all-year-modules");
    let mut session_file = get_path("session-file");
    if let Some(("status", status)) = matches.subcommand() {
        session_file = status.get_one::<PathBuf>("session-file").cloned();
    }
    let mut runtime: Vec<OsString> = vec![action.name().into()];
    // Forward only when given, so runtimes predating years-v1 keep working.
    if all_years {
        runtime.extend(["--year".into(), "all".into()]);
    } else if let Some(year) = year {
        runtime.push("--year".into());
        runtime.push(year.to_string().into());
    }
    if all_days {
        runtime.extend(["--day".into(), "all".into()]);
    } else if !days.is_empty() {
        runtime.push("--day".into());
        runtime.push(
            days.iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(",")
                .into(),
        );
    }
    if get_flag("smoke") {
        runtime.push("--smoke".into());
    }
    if let Some(part) = part {
        runtime.push("--part".into());
        runtime.push(part.to_string().into());
    }
    for name in [
        "sample-size",
        "warm-up-time",
        "measurement-time",
        "solution",
        "filter",
        "input",
        "duration",
        "save-baseline",
        "baseline",
    ] {
        if let Some(values) = matches.try_get_raw(name).ok().flatten() {
            runtime.push(format!("--{name}").into());
            if action == Action::Profile && name == "input" {
                let path = get_path("input").unwrap();
                let path = if path.is_absolute() {
                    path
                } else {
                    std::env::current_dir()
                        .map_err(|e| clap::Error::raw(clap::error::ErrorKind::Io, e.to_string()))?
                        .join(path)
                };
                runtime.push(path.into_os_string());
            } else {
                runtime.extend(values.map(OsString::from));
            }
        }
    }
    if matches
        .try_get_one::<aoc_harness::RunFormat>("format")
        .ok()
        .flatten()
        == Some(&aoc_harness::RunFormat::Json)
    {
        runtime.extend([OsString::from("--format"), OsString::from("json")]);
    }
    if let Some(values) = matches.try_get_raw("family").ok().flatten() {
        for value in values {
            runtime.push("--family".into());
            runtime.push(value.into());
        }
    }

    if let Some(filter) = matches.try_get_one::<String>("filter").ok().flatten() {
        // Validate syntax before any Cargo build, source writes, or HTTP.
        regex::Regex::new(filter).map_err(|e| {
            clap::Error::raw(
                clap::error::ErrorKind::ValueValidation,
                format!("benchmark filter: {e}"),
            )
        })?;
    }
    if get_path("input").is_some() && days.len() != 1 {
        return Err(conflict("--input requires exactly one selected day"));
    }
    if get_path("input").is_some() && all_years {
        return Err(conflict("--input cannot be combined with --year all"));
    }
    let profiling = if action == Action::Profile {
        let profiler = *matches.get_one::<Profiler>("profiler").unwrap();
        let template = matches.get_one::<String>("template").cloned();
        if template.is_some() && profiler != Profiler::Xctrace {
            return Err(clap::Error::raw(
                clap::error::ErrorKind::ArgumentConflict,
                "--template requires --profiler xctrace",
            ));
        }
        Some(ProfileOptions {
            profiler,
            output: get_path("output"),
            template,
        })
    } else {
        None
    };

    Ok(Request {
        build,
        action,
        runtime,
        year,
        all_years,
        days,
        all_days,
        json: matches
            .try_get_one::<aoc_harness::RunFormat>("format")
            .ok()
            .flatten()
            == Some(&aoc_harness::RunFormat::Json),
        day_template: get_path("day-template"),
        dry_run: get_flag("dry-run"),
        download: if get_flag("download") {
            Download::Always
        } else if matches!(action, Action::Run | Action::Bench | Action::Profile)
            && !get_flag("no-download")
            && get_path("input").is_none()
        {
            Download::Missing
        } else {
            Download::Never
        },
        session_file,
        open: get_flag("open"),
        smoke: get_flag("smoke"),
        profiling,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_aliases_lower_to_older_runtime_numeric_arguments() {
        let request = parse(
            ["-d", "day4", "run", "-p", "part2", "-i", "bench"]
                .map(OsString::from)
                .to_vec(),
        )
        .unwrap();

        assert_eq!(
            request.runtime,
            ["run", "--day", "4", "--part", "2", "--input", "bench"].map(OsString::from)
        );
    }

    #[test]
    fn p_selects_parts_while_package_uses_its_long_flag() {
        for action in ["run", "list", "bench", "profile"] {
            let request = parse(
                ["-p", "part2", action, "-d", "1", "--package", "solutions"]
                    .map(OsString::from)
                    .to_vec(),
            )
            .unwrap();

            assert_eq!(request.build.package.as_deref(), Some("solutions"));
            assert!(request
                .runtime
                .windows(2)
                .any(|pair| pair == ["--part", "2"]));

            let result = parse(
                [action, "-p", "solutions", "-d", "1"]
                    .map(OsString::from)
                    .to_vec(),
            );

            assert!(result.is_err());
        }

        for action in ["input", "generate"] {
            let result = parse([action, "-p", "solutions"].map(OsString::from).to_vec());

            assert!(result.is_err());
        }
    }

    #[test]
    fn day_selects_multiple_days_without_a_days_alias() {
        for action in ["run", "list", "bench", "profile", "input", "generate"] {
            for args in [
                vec![action, "--day", "3,1,3"],
                vec!["--day", "3", action, "--day", "day1"],
                vec![action, "-d", "1,3"],
            ] {
                let request = parse(args.into_iter().map(OsString::from).collect()).unwrap();

                assert_eq!(request.days, [1, 3]);
                assert!(request
                    .runtime
                    .windows(2)
                    .any(|pair| pair == ["--day", "1,3"]));
            }

            let error = parse([action, "--days", "1,3"].map(OsString::from).to_vec())
                .err()
                .unwrap();

            assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);
        }
    }

    #[test]
    fn year_selects_a_registered_event_for_every_project_command() {
        let parse_args = |args: &[&str]| parse(args.iter().map(OsString::from).collect());

        for action in ["run", "list", "bench", "profile", "input", "generate"] {
            for args in [
                vec![action, "--year", "2019", "--day", "1"],
                vec!["--year", "2019", action, "--day", "1"],
                vec![action, "--year=2019", "--day", "1"],
            ] {
                let request = parse_args(&args).unwrap();

                assert_eq!(request.year, Some(2019), "{args:?}");
                assert_eq!(
                    request.runtime[..3],
                    [action, "--year", "2019"].map(OsString::from),
                    "{args:?}"
                );
            }

            let request = parse_args(&[action, "--day", "1"]).unwrap();

            assert_eq!(request.year, None);
            assert!(!request.runtime.iter().any(|arg| arg == "--year"));
            for year in ["2014", "twenty", ""] {
                let error = parse_args(&[action, "--day", "1", "--year", year])
                    .err()
                    .unwrap();

                assert_eq!(
                    error.kind(),
                    clap::error::ErrorKind::ValueValidation,
                    "{action} {year}"
                );
            }
        }

        let implicit = parse_args(&["--year", "2019"]).unwrap();
        let credentials = parse_args(&["credentials", "status", "--year", "2019"]);

        assert_eq!(
            implicit.runtime,
            ["run", "--year", "2019"].map(OsString::from)
        );
        assert!(credentials.is_err());
    }

    #[test]
    fn executing_commands_fetch_missing_inputs_by_default() {
        let download = |args: &[&str]| {
            parse(args.iter().map(OsString::from).collect())
                .unwrap()
                .download
        };

        for action in ["run", "bench", "profile"] {
            assert_eq!(download(&[action]), Download::Missing, "{action}");
            assert_eq!(download(&[action, "--download"]), Download::Always);
            assert_eq!(download(&[action, "--no-download"]), Download::Never);
            assert_eq!(
                download(&[action, "--day", "1", "--input", "x"]),
                Download::Never
            );
        }
        for action in ["list", "input", "generate"] {
            let args: &[&str] = if action == "generate" {
                &[action, "--day", "1"]
            } else {
                &[action]
            };

            assert_eq!(download(args), Download::Never, "{action}");
        }
    }

    #[test]
    fn all_selects_every_year_day_and_variant_for_project_commands() {
        let parse_args = |args: &[&str]| parse(args.iter().map(OsString::from).collect());

        for action in ["run", "list", "bench", "profile"] {
            let request = parse_args(&[
                action,
                "--year",
                "all",
                "--day",
                "all",
                "--part",
                "2",
                "--solution",
                "all",
            ])
            .unwrap();

            assert!(request.all_years && request.all_days);
            assert_eq!(request.year, None);
            assert!(request.days.is_empty());
            assert_eq!(
                request.runtime[..5],
                [action, "--year", "all", "--day", "all"].map(OsString::from)
            );
            assert!(request
                .runtime
                .windows(2)
                .any(|pair| pair == ["--solution", "all"]));
        }

        let input = parse_args(&["input", "--year", "all", "--day", "all"]).unwrap();

        assert!(input.all_years && input.all_days);
        for args in [
            vec!["run", "--day", "all,3"],
            vec!["run", "--day", "all", "--day", "3"],
            vec!["run", "--solution", "fast"],
            vec!["run", "--day", "1", "--solution", "fast"],
            vec!["run", "--day", "all", "--input", "input.txt"],
            vec!["run", "--year", "all", "--day", "1", "--input", "input.txt"],
            vec!["run", "--year", "every"],
            vec!["run", "--all-days"],
            vec!["run", "--all-solutions"],
            vec!["input", "--all"],
            vec!["input", "--solution", "all"],
            vec!["generate", "--day", "all"],
            vec!["generate", "--year", "all", "--day", "1"],
        ] {
            assert!(parse_args(&args).is_err(), "unexpectedly accepted {args:?}");
        }
    }

    #[test]
    fn benchmarks_and_profiling_share_multi_family_selection_with_distinct_defaults() {
        let parse_args = |args: &[&str]| parse(args.iter().map(OsString::from).collect());

        for (action, default) in [("bench", "solver"), ("profile", "end-to-end")] {
            let request = parse_args(&[action]).unwrap();

            assert!(request
                .runtime
                .windows(2)
                .any(|pair| pair == ["--family", default]));

            let request = parse_args(&[
                "--family",
                "generator,solver",
                action,
                "--family",
                "end-to-end,full-run",
            ])
            .unwrap();
            let families: Vec<_> = request
                .runtime
                .windows(2)
                .filter(|pair| pair[0] == "--family")
                .map(|pair| pair[1].to_str().unwrap())
                .collect();

            assert_eq!(families, ["generator", "solver", "end-to-end", "full-run"]);

            for family in ["unknown", "", "solver,"] {
                assert!(parse_args(&[action, "--family", family]).is_err());
            }
        }
    }

    #[test]
    fn profiling_defaults_to_ten_seconds_with_symbols_and_accepts_overrides() {
        let parse_args = |args: &[&str]| parse(args.iter().map(OsString::from).collect());

        let request = parse_args(&["profile", "--day", "4", "--part", "2"]).unwrap();
        let overridden = parse_args(&[
            "--duration",
            "30",
            "profile",
            "--profiler",
            "flamegraph",
            "--family",
            "solver",
            "--profile",
            "dev",
        ])
        .unwrap();

        assert!(request.build.debug_info);
        assert_eq!(request.build.profile, "release");
        assert_eq!(request.profiling.unwrap().profiler, Profiler::Samply);
        assert!(request
            .runtime
            .windows(2)
            .any(|pair| pair == ["--duration", "10"]));
        assert!(request
            .runtime
            .windows(2)
            .any(|pair| pair == ["--family", "end-to-end"]));
        assert_eq!(overridden.profiling.unwrap().profiler, Profiler::Flamegraph);
        assert_eq!(overridden.build.profile, "dev");
        assert!(overridden
            .runtime
            .windows(2)
            .any(|pair| pair == ["--duration", "30"]));
        assert!(overridden
            .runtime
            .windows(2)
            .any(|pair| pair == ["--family", "solver"]));

        for args in [
            vec!["profile", "--duration", "0"],
            vec!["profile", "--duration", "NaN"],
            vec!["profile", "--duration", "inf"],
            vec!["profile", "--duration", "86401"],
            vec!["profile", "--template", "CPU Counters"],
            vec!["profile", "--filter", "["],
            vec!["run", "--duration", "10"],
            vec!["profile", "--profiler", "unknown"],
        ] {
            assert!(parse_args(&args).is_err(), "unexpectedly accepted {args:?}");
        }
    }
}

#[cfg(test)]
mod report_and_baseline_tests {
    use super::*;

    #[test]
    fn baseline_operations_validate_names_and_conflicts_before_building() {
        for operation in ["--save-baseline", "--baseline"] {
            for name in [
                "",
                ".",
                "..",
                "../before",
                "a/b",
                "a\\b",
                "/tmp",
                "base",
                "NEW",
                "change",
                "report",
                "profile",
            ] {
                let error = parse(["bench", operation, name].map(OsString::from).to_vec())
                    .err()
                    .unwrap();

                assert_eq!(
                    error.kind(),
                    clap::error::ErrorKind::ValueValidation,
                    "{operation} {name:?}"
                );
            }
            let error = parse(
                ["bench", operation, "before", "--smoke"]
                    .map(OsString::from)
                    .to_vec(),
            )
            .err()
            .unwrap();

            assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);

            let request =
                parse([operation, "before", "bench"].map(OsString::from).to_vec()).unwrap();

            assert!(request
                .runtime
                .windows(2)
                .any(|pair| pair == [operation, "before"]));
        }
        let error = parse(
            ["bench", "--save-baseline", "before", "--baseline", "other"]
                .map(OsString::from)
                .to_vec(),
        )
        .err()
        .unwrap();

        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn report_options_apply_only_to_runs() {
        let request = parse(["--format", "json", "run"].map(OsString::from).to_vec()).unwrap();

        assert!(request.json);
        assert!(request
            .runtime
            .windows(2)
            .any(|pair| pair == ["--format", "json"]));
        for args in [
            vec!["bench", "--format", "json"],
            vec!["list", "--format", "json"],
            vec!["run", "--baseline", "before"],
            vec!["profile", "--save-baseline", "before"],
        ] {
            let error = parse(args.iter().map(OsString::from).collect())
                .err()
                .unwrap();

            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::UnknownArgument,
                "{args:?}"
            );
        }
    }
}
