use crate::{share_input, Error, Invocation, Options, Registry, RunFormat, Selected, Solution};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    panic::AssertUnwindSafe,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// One reported answer. A solution reporting several parts completes one row
/// per part; the first row carries the invocation's timings and the others
/// record zero, so rows add up to the totals.
struct Completed<'a> {
    solution: &'a Solution,
    part: u8,
    answer: String,
    generator: Duration,
    solver: Duration,
    shared: bool,
}

fn disagreements(results: &[Completed<'_>]) -> Vec<Value> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for result in results {
        groups
            .entry((result.solution.day, result.part))
            .or_default()
            .push(result);
    }

    groups.into_iter().filter_map(|((day, part), group)| {
        group.iter().any(|r| r.answer != group[0].answer).then(|| json!({
            "day": day, "part": part,
            "variants": group.iter().map(|r| json!({"variant": r.solution.name, "answer": r.answer})).collect::<Vec<_>>()
        }))
    }).collect()
}

/// One year's completed run: its report, and the error that ends it.
struct YearRun {
    report: Value,
    error: Option<Error>,
    failed: bool,
}

/// Run each scoped year in order and report every year together.
pub(crate) fn run(scopes: &[(&Registry, Options)], options: &Options) -> Result<(), Error> {
    let mut prepared = Vec::with_capacity(scopes.len());
    for (registry, options) in scopes {
        let plan = registry.plan(options)?;
        let inputs = registry.load_inputs(&plan.selected, options)?;
        prepared.push((*registry, options, plan.selected, inputs));
    }

    // Each solver runs once, so a first call into code that has never
    // executed would time the OS mapping its page rather than the solver.
    crate::prefault::executable_code();

    let mut reports = Vec::with_capacity(prepared.len());
    let mut error = None;
    for (index, (registry, options, selected, inputs)) in prepared.into_iter().enumerate() {
        if index > 0 && options.format == RunFormat::Human {
            println!();
        }

        let year = registry.run_year(options, &selected, &inputs);
        reports.push(year.report);
        if let Some(year_error) = year.error {
            error.get_or_insert(year_error);
        }
        if year.failed {
            break;
        }
    }

    if options.format == RunFormat::Json {
        let outcome = ["failed", "disagreement"]
            .into_iter()
            .find(|outcome| reports.iter().any(|r| r["outcome"] == *outcome))
            .unwrap_or("success");
        let report = json!({ "outcome": outcome, "years": reports });
        let text = serde_json::to_string(&report)
            .map_err(|e| Error::message(format!("serialize run report: {e}")))?;

        if let Some(path) = &options.run_report {
            std::fs::write(path, format!("{text}\n"))
                .map_err(|e| Error::message(format!("write run report: {e}")))?;
        } else {
            println!("{text}");
        }
    }

    error.map_or(Ok(()), Err)
}

impl Registry {
    /// Run one year's selected solutions, printing its human report when
    /// requested and returning its JSON report.
    fn run_year(
        &self,
        options: &Options,
        selected: &[Selected<'_>],
        inputs: &BTreeMap<u8, String>,
    ) -> YearRun {
        let human = options.format == RunFormat::Human;
        let mut results = Vec::with_capacity(selected.len());
        let mut failure = None;
        let mut generator = Duration::ZERO;
        let mut solver = Duration::ZERO;
        let mut reporting = Duration::ZERO;

        if human {
            println!("AOC {}\n", self.year);
        }

        // Each answer is printed as soon as it is known, so a slow later part
        // never hides an earlier one. Display may be expensive or have side
        // effects: format exactly once, use that string everywhere, and keep
        // formatting and printing out of the full-run total.
        let start = Instant::now();
        share_input(selected, inputs, |solution, shared, last| {
            match caught(|| (solution.run)(shared, last)) {
                Ok(invocation) => {
                    let pause = Instant::now();
                    let Invocation {
                        answers,
                        generator: generated,
                        solver: solved,
                        shared,
                    } = invocation;

                    let first = results.len();
                    for (index, &part) in solution.parts.iter().enumerate() {
                        let answer = if solution.combined() {
                            &answers[usize::from(part) - 1]
                        } else {
                            &answers[0]
                        };
                        let timed = index == 0;
                        results.push(Completed {
                            solution: solution.solution,
                            part,
                            answer: answer.to_string(),
                            generator: if timed { generated } else { Duration::ZERO },
                            solver: if timed { solved } else { Duration::ZERO },
                            shared,
                        });
                    }
                    drop(answers);

                    if human {
                        print_invocation(&results[first..]);
                    }
                    reporting += pause.elapsed();

                    generator += generated;
                    solver += solved;
                    true
                }
                Err(error) => {
                    generator += error.generator;
                    solver += error.solver;
                    failure = Some((
                        solution,
                        error.context(solution.day, solution.part, solution.name),
                    ));
                    false
                }
            }
        });
        let elapsed = start.elapsed().saturating_sub(reporting);

        let disagreements = if options.all_solutions() {
            disagreements(&results)
        } else {
            Vec::new()
        };
        let outcome = if failure.is_some() {
            "failed"
        } else if !disagreements.is_empty() {
            "disagreement"
        } else {
            "success"
        };

        let report = json!({
            "year": self.year, "outcome": outcome,
            "results": results.iter().map(|r| json!({
                "day": r.solution.day, "part": r.part, "variant": r.solution.name,
                "combined": r.solution.combined(), "answer": r.answer, "generator_ns": r.generator.as_nanos(), "generator_shared": r.shared,
                "solver_ns": r.solver.as_nanos(),
            })).collect::<Vec<_>>(),
            "totals": { "generator_ns": generator.as_nanos(), "solver_ns": solver.as_nanos(), "total_ns": elapsed.as_nanos() },
            "failure": failure.as_ref().map(|(s, e)| json!({
                "day": s.day, "part": s.parts[0], "variant": s.name, "combined": s.combined(),
                "phase": e.phase, "message": e.to_string(),
            })),
            "disagreements": disagreements,
        });

        if human {
            let scope = self.scope(options);
            let status = if failure.is_some() {
                "Partial run"
            } else if options.all_solutions() {
                "Comparison run"
            } else {
                "Full run"
            };
            println!("{status} ({scope}, {} selected):\n\tgenerator: {generator:?},\n\trunner: {solver:?},\n\ttotal: {elapsed:?}", selected.len());
            for group in &disagreements {
                println!(
                    "Variant disagreement: day {} part {}",
                    group["day"], group["part"]
                );
                for variant in group["variants"].as_array().unwrap() {
                    println!(
                        "  [{}]: {:?}",
                        variant["variant"].as_str().unwrap(),
                        variant["answer"].as_str().unwrap()
                    );
                }
            }
        }

        let failed = failure.is_some();
        let error = match failure {
            Some((_, error)) => Some(error),
            None if !disagreements.is_empty() => Some(Error::message("variant answers disagree")),
            None => None,
        };
        YearRun {
            report,
            error,
            failed,
        }
    }
}

/// Prints one invocation's answers, then its timings. A solution that answers
/// both parts is timed once, even when it reports only one of them.
fn print_invocation(rows: &[Completed<'_>]) {
    let first = &rows[0];
    let solution = first.solution;
    let variant = if solution.named {
        format!(" - {}", solution.name)
    } else {
        String::new()
    };
    let generator = if first.shared {
        "shared".to_owned()
    } else {
        format!("{:?}", first.generator)
    };
    let runner = if solution.combined() {
        "runner (parts 1+2)"
    } else {
        "runner"
    };

    for row in rows {
        println!(
            "Day {} - Part {}{variant}: {}",
            solution.day, row.part, row.answer
        );
    }
    println!(
        "\tgenerator: {generator},\n\t{runner}: {:?}\n",
        first.solver
    );
}

/// Runs one solution, turning a panic, such as `todo!()` in an unfinished
/// part, into an error so the results completed before it are still reported.
/// The panic hook has already printed the message and location to stderr.
/// The run stops after a failure, so no state the panic interrupted is reused.
fn caught(run: impl FnOnce() -> Result<Invocation, Error>) -> Result<Invocation, Error> {
    std::panic::catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|payload| {
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string payload");

        Err(Error::message(format!("panicked: {message}")))
    })
}

// A separate process lets all solution output (including native writes and
// Display implementations) stream to stderr while stdout contains only JSON.
pub(crate) fn isolated(args: &[OsString]) -> i32 {
    let run = || -> Result<i32, Box<dyn std::error::Error>> {
        let report = tempfile::NamedTempFile::new()?;
        let status = Command::new(std::env::current_exe()?)
            .args(&args[1..])
            .arg("--run-report")
            .arg(report.path())
            .stdout(Stdio::from(std::io::stderr()))
            .status()?;
        let bytes = std::fs::read(report.path())?;
        if !bytes.is_empty() {
            use std::io::Write;
            std::io::stdout().lock().write_all(&bytes)?;
        }
        Ok(status.code().unwrap_or(1))
    };

    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: JSON run: {error}");
            1
        }
    }
}
