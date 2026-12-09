//! Synthetic, library-only consumer: no runner or benchmark targets.

use aoc_harness::{aoc, aoc_generator};

mod numbers {
    use super::*;
    use std::{cell::Cell, io};

    // Deliberately does not implement Clone.
    pub struct Numbers {
        values: Vec<i64>,
        visited: Cell<bool>,
    }

    #[aoc_generator(day1)]
    fn parse(raw: &str) -> Result<Numbers, std::num::ParseIntError> {
        let values = raw
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        Ok(Numbers {
            values,
            visited: Cell::new(false),
        })
    }

    #[aoc_generator(day1, part2)]
    fn twice(raw: &str) -> Result<Numbers, std::num::ParseIntError> {
        let mut numbers = parse(raw)?;
        for value in &mut numbers.values {
            *value *= 2;
        }
        Ok(numbers)
    }

    #[aoc_generator(day1, part2, mutable)]
    fn hundreds(raw: &str) -> Result<Numbers, std::num::ParseIntError> {
        let mut numbers = parse(raw)?;
        for value in &mut numbers.values {
            *value += 100;
        }
        Ok(numbers)
    }

    #[aoc(day1, part1)]
    fn borrowed(numbers: &Numbers) -> i64 {
        numbers.values.iter().sum()
    }

    #[aoc(day1, part1, cached, bench_input = "fresh")]
    fn interior_mutation(numbers: &Numbers) -> i64 {
        assert!(
            !numbers.visited.replace(true),
            "input reused after interior mutation"
        );
        numbers.values.iter().sum()
    }

    #[aoc(day1, part2)]
    fn unnamed(numbers: &Numbers) -> i64 {
        numbers.values.iter().sum()
    }

    #[aoc(day1, part2, owned, default)]
    fn consuming(numbers: Numbers) -> Result<i64, io::Error> {
        if numbers.values.contains(&-2) {
            return Err(io::Error::other("negative sentinel"));
        }
        Ok(numbers.values.into_iter().sum())
    }

    #[aoc(day1, part2, mutable)]
    fn mutate(numbers: &mut Numbers) -> i64 {
        assert!(!numbers.visited.replace(true), "mutated input reused");
        let sum = numbers.values.iter().sum();
        numbers.values.clear();
        sum
    }
}

mod raw {
    use super::*;

    #[aoc(day2, part1)]
    fn text(raw: &str) -> usize {
        raw.len()
    }

    #[aoc(day2, part2, bytes)]
    fn bytes(raw: &[u8]) -> usize {
        raw.len()
    }
}

mod borrowed_input {
    use super::*;

    #[aoc_generator(day3)]
    fn lines(raw: &str) -> Vec<&str> {
        raw.lines().collect()
    }

    #[cfg(feature = "bonus")]
    #[aoc_generator(day3, part1)]
    fn doubled_lines(raw: &str) -> Vec<&str> {
        raw.lines().chain(raw.lines()).collect()
    }

    #[aoc(day3, part1)]
    fn borrowed_slice(lines: &[&str]) -> usize {
        lines.len()
    }

    #[aoc(day3, part2)]
    fn mutable_slice(lines: &mut [&str]) -> usize {
        assert_eq!(lines[0], "alpha", "input reused after mutation");
        lines[0] = "changed";
        lines.len()
    }
}

#[cfg(feature = "bonus")]
mod bonus {
    use super::*;

    #[aoc(day5, part1, only)]
    fn only(raw: &str) -> usize {
        raw.len() + 100
    }
}

aoc_harness::aoc_lib! { year = 2025 }

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };

    static GENERATIONS: AtomicUsize = AtomicUsize::new(0);
    static CLEANUPS: AtomicUsize = AtomicUsize::new(0);

    struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            std::thread::sleep(Duration::from_millis(3));
            CLEANUPS.fetch_add(1, Ordering::SeqCst);
        }
    }

    pub struct State {
        text: String,
        _guard: Guard,
    }

    #[aoc_generator(day20)]
    fn slow_parse(raw: &str) -> State {
        GENERATIONS.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(2));
        State {
            text: raw.to_owned(),
            _guard: Guard,
        }
    }

    #[aoc(day20, part1)]
    fn owned(state: State) -> usize {
        state.text.len()
    }

    #[aoc(day20, part2)]
    fn mutable(state: &mut State) -> usize {
        assert_eq!(state.text, "fresh");
        state.text.clear();
        state.text.len()
    }

    static SHARED_GENERATIONS: AtomicUsize = AtomicUsize::new(0);

    mod shared_input {
        use super::*;

        #[aoc_generator(day21)]
        fn counted(raw: &str) -> Vec<&str> {
            SHARED_GENERATIONS.fetch_add(1, Ordering::SeqCst);
            raw.lines().collect()
        }

        #[aoc(day21, part1)]
        fn borrowed(lines: &[&str]) -> usize {
            lines.len()
        }

        #[aoc(day21, part1, fresh, bench_input = "fresh")]
        fn fresh(lines: &[&str]) -> usize {
            lines.len()
        }

        #[aoc(day21, part2)]
        fn owned(lines: Vec<&str>) -> usize {
            lines.len()
        }

        #[aoc(day21, part2, mutable)]
        fn mutable(lines: &mut Vec<&str>) -> usize {
            lines.push("extra");
            lines.len()
        }
    }

    mod tied_lifetimes {
        use super::*;
        use std::cell::Cell;

        // Invariant in 'a, so a solver tying 'a to its borrow can't use a
        // shared value and parses its own input.
        pub struct Grid<'a> {
            rows: Vec<Cell<&'a str>>,
        }

        #[aoc_generator(day19)]
        fn grid(raw: &str) -> Grid<'_> {
            Grid {
                rows: raw.lines().map(Cell::new).collect(),
            }
        }

        #[aoc(day19, part1)]
        fn rows<'a>(grid: &'a Grid<'a>) -> usize {
            grid.rows.len()
        }

        #[aoc(day19, part2)]
        fn first<'a>(grid: &'a Grid<'a>) -> &'static str {
            if grid.rows[0].get() == "a" {
                "a"
            } else {
                "other"
            }
        }
    }

    mod repeated_inner_lifetime {
        use super::*;

        #[aoc_generator(day18)]
        fn pairs(raw: &str) -> Vec<(&str, &str)> {
            raw.lines().filter_map(|l| l.split_once(' ')).collect()
        }

        // The outer borrow is elided, so the shared value can be borrowed.
        #[aoc(day18, part1)]
        fn left<'a>(pairs: &[(&'a str, &'a str)]) -> usize {
            pairs.len()
        }

        #[aoc(day18, part2)]
        fn right(pairs: Vec<(&str, &str)>) -> usize {
            pairs.len()
        }
    }

    #[test]
    fn repeated_inner_lifetimes_still_share() {
        let registry = __aoc_registry();
        let options = aoc_harness::Options {
            day: vec![18.into()],
            ..Default::default()
        };
        let selected = registry.select(&options, false).unwrap();
        let inputs = [(18, "a b\nc d".to_owned())].into();
        let mut results = Vec::new();

        aoc_harness::share_input(&selected, &inputs, |s, shared, last| {
            let invocation = (s.run)(shared, last).unwrap();
            results.push((invocation.answers[0].to_string(), invocation.shared));
            true
        });

        assert_eq!(results, [("2".into(), false), ("2".into(), true)]);
    }

    #[test]
    fn solvers_tying_lifetimes_parse_their_own_input() {
        let registry = __aoc_registry();
        let options = aoc_harness::Options {
            day: vec![19.into()],
            ..Default::default()
        };
        let selected = registry.select(&options, false).unwrap();
        let inputs = [(19, "a\nb".to_owned())].into();
        let mut results = Vec::new();

        aoc_harness::share_input(&selected, &inputs, |s, shared, last| {
            let invocation = (s.run)(shared, last).unwrap();
            results.push((invocation.answers[0].to_string(), invocation.shared));
            true
        });

        assert_eq!(results, [("2".into(), false), ("a".into(), false)]);
    }

    fn run_shared(variants: bool) -> Vec<(String, bool)> {
        let registry = __aoc_registry();
        let options = aoc_harness::Options {
            day: vec![21.into()],
            solution: variants.then_some(aoc_harness::Selector::All),
            ..Default::default()
        };
        let selected = registry.select(&options, variants).unwrap();
        let inputs = [(21, "a\nb".to_owned())].into();
        let mut results = Vec::new();

        aoc_harness::share_input(&selected, &inputs, |s, shared, last| {
            let invocation = (s.run)(shared, last).unwrap();
            results.push((invocation.answers[0].to_string(), invocation.shared));
            true
        });
        results
    }

    #[test]
    fn same_day_solutions_share_one_generation() {
        SHARED_GENERATIONS.store(0, Ordering::SeqCst);

        let defaults = run_shared(false);
        let default_generations = SHARED_GENERATIONS.swap(0, Ordering::SeqCst);
        let variants = run_shared(true);
        let variant_generations = SHARED_GENERATIONS.load(Ordering::SeqCst);

        // Part 2 takes the value part 1 borrowed, since nothing later needs it.
        assert_eq!(defaults, [("2".into(), false), ("2".into(), true)]);
        assert_eq!(default_generations, 1);
        // The fresh borrower and the owned solver followed by another part 2
        // solver generate their own; the last solver takes the stored value.
        assert_eq!(
            variants,
            [
                ("2".into(), false),
                ("2".into(), false),
                ("2".into(), false),
                ("3".into(), true),
            ]
        );
        assert_eq!(variant_generations, 3);
    }

    mod fallible_alias {
        use super::*;
        use std::io::{Error, Result};

        #[aoc_generator(day23)]
        fn parse(raw: &str) -> Result<Vec<&str>> {
            if raw == "bad" {
                return Err(Error::other("bad input"));
            }

            Ok(raw.lines().collect())
        }

        #[aoc(day23, part1)]
        fn solve(lines: &[&str]) -> Result<usize> {
            Ok(lines.len())
        }
    }

    /// Records which generator prepared a solution's input.
    pub struct Source(&'static str);

    mod generator_ranking {
        use super::*;

        #[aoc_generator(day24)]
        fn day(_: &str) -> Source {
            Source("day")
        }

        #[aoc_generator(day24, part2)]
        fn part(_: &str) -> Source {
            Source("part")
        }

        #[aoc_generator(day24, _, fast)]
        fn name(_: &str) -> Source {
            Source("name")
        }

        #[aoc_generator(day24, part1, fast)]
        fn exact(_: &str) -> Source {
            Source("exact")
        }

        #[aoc(day24, part1)]
        fn part1(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day24, part1, fast)]
        fn part1_fast(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day24, part1, slow)]
        fn part1_slow(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day24, part2)]
        fn part2(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day24, part2, fast)]
        fn part2_fast(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day24, part2, slow)]
        fn part2_slow(source: &Source) -> &'static str {
            source.0
        }
    }

    mod shared_generator {
        use super::*;

        #[aoc_generator(day25)]
        fn day(_: &str) -> Source {
            Source("day")
        }

        #[aoc_generator(day25, part1, sorted)]
        #[aoc_generator(day25, part2, heap)]
        fn shared(_: &str) -> Source {
            Source("shared")
        }

        #[aoc(day25, part1)]
        fn part1(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day25, part1, sorted)]
        fn part1_sorted(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day25, part2)]
        fn part2(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day25, part2, heap)]
        fn part2_heap(source: &Source) -> &'static str {
            source.0
        }
    }

    mod generator_by_name {
        use super::*;

        #[aoc_generator(day22)]
        fn day(_: &str) -> Source {
            Source("day")
        }

        #[aoc_generator(day22, part1, alpha)]
        fn alpha(_: &str) -> Source {
            Source("alpha")
        }

        #[aoc_generator(day22, _, beta)]
        fn beta(_: &str) -> Source {
            Source("beta")
        }

        #[aoc(day22, part1)]
        fn part1(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day22, part1, alpha)]
        fn part1_alpha(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day22, part1, alpha_1, generator = alpha)]
        fn part1_alpha_1(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day22, part1, alpha_2, generator = alpha)]
        fn part1_alpha_2(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day22, part1, strict, generator = beta)]
        fn part1_strict(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day22, part2, generator = beta)]
        fn part2(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day22, part2, own, generator = own)]
        fn part2_own(source: &Source) -> &'static str {
            source.0
        }

        #[aoc_generator(day22, part2, own)]
        fn own(_: &str) -> Source {
            Source("own")
        }
    }

    #[test]
    fn solutions_select_generators_by_registration_name() {
        let registry = __aoc_registry();
        let options = aoc_harness::Options {
            day: vec![22.into()],
            ..Default::default()
        };

        let chosen: Vec<_> = registry
            .select(&options, true)
            .unwrap()
            .into_iter()
            .map(|s| (s.part, s.name, s.run_alone("").unwrap().answers[0].to_string()))
            .collect();

        let expected = [
            (1, "alpha", "alpha"),
            (1, "alpha_1", "alpha"),
            (1, "alpha_2", "alpha"),
            (1, "default", "day"),
            (1, "strict", "beta"),
            (2, "default", "beta"),
            (2, "own", "own"),
        ];
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(part, name, source)| (part, name, source.to_owned()))
            .collect();
        assert_eq!(chosen, expected);
    }

    #[test]
    fn stacked_generator_attributes_share_one_function() {
        let registry = __aoc_registry();
        let options = aoc_harness::Options {
            day: vec![25.into()],
            ..Default::default()
        };

        let chosen: Vec<_> = registry
            .select(&options, true)
            .unwrap()
            .into_iter()
            .map(|s| (s.part, s.name, s.run_alone("").unwrap().answers[0].to_string()))
            .collect();

        let expected = [
            (1, "default", "day"),
            (1, "sorted", "shared"),
            (2, "default", "day"),
            (2, "heap", "shared"),
        ];
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(part, name, source)| (part, name, source.to_owned()))
            .collect();
        assert_eq!(chosen, expected);
    }

    #[test]
    fn generators_rank_name_over_part_over_day() {
        let registry = __aoc_registry();
        let options = aoc_harness::Options {
            day: vec![24.into()],
            ..Default::default()
        };

        let chosen: Vec<_> = registry
            .select(&options, true)
            .unwrap()
            .into_iter()
            .map(|s| (s.part, s.name, s.run_alone("").unwrap().answers[0].to_string()))
            .collect();

        let expected = [
            (1, "default", "day"),
            (1, "fast", "exact"),
            (1, "slow", "day"),
            (2, "default", "part"),
            (2, "fast", "name"),
            (2, "slow", "part"),
        ];
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(part, name, source)| (part, name, source.to_owned()))
            .collect();
        assert_eq!(chosen, expected);
    }

    mod combined_parts {
        use super::*;

        #[aoc_generator(day16)]
        fn day(_: &str) -> Source {
            Source("day")
        }

        // Applies to the separate part 1 solver, never to `both`.
        #[aoc_generator(day16, part1)]
        fn part(_: &str) -> Source {
            Source("part")
        }

        #[aoc(day16, part1, simple)]
        fn part1(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day16, part2, simple)]
        fn part2(source: &Source) -> &'static str {
            source.0
        }

        #[aoc(day16, both, fused, default)]
        fn fused(source: &Source) -> Option<(&'static str, usize)> {
            Some((source.0, 2))
        }

        #[aoc(day15, part1)]
        fn first(raw: &str) -> usize {
            raw.len()
        }

        #[aoc(day15, both, fused)]
        fn first_and_second(raw: &str) -> (usize, String) {
            (raw.len(), raw.to_uppercase())
        }
    }

    /// The selected (part list, name) pairs of one day.
    fn selection(day: u8, part: Option<u8>, variants: bool) -> Vec<(Vec<u8>, &'static str)> {
        let options = aoc_harness::Options {
            day: vec![day.into()],
            part,
            ..Default::default()
        };

        __aoc_registry()
            .select(&options, variants)
            .unwrap()
            .into_iter()
            .map(|s| (s.parts.to_vec(), s.name))
            .collect()
    }

    #[test]
    fn both_solvers_compete_for_each_part() {
        let fused_default = selection(16, None, false);
        let partly_default = selection(15, None, false);
        let part2_variants = selection(16, Some(2), true);
        let all_variants = selection(16, None, true);

        assert_eq!(fused_default, [(vec![1, 2], "fused")]);
        assert_eq!(partly_default, [(vec![1], "default"), (vec![2], "fused")]);
        assert_eq!(part2_variants, [(vec![2], "fused"), (vec![2], "simple")]);
        assert_eq!(
            all_variants,
            [(vec![1, 2], "fused"), (vec![1], "simple"), (vec![2], "simple")]
        );
    }

    #[test]
    fn both_solvers_return_two_answers_from_part_independent_generators() {
        let options = aoc_harness::Options {
            day: vec![16.into()],
            solution: Some(aoc_harness::Selector::All),
            ..Default::default()
        };
        let selected = __aoc_registry().select(&options, true).unwrap();

        let answers: Vec<Vec<String>> = selected
            .iter()
            .map(|s| {
                let invocation = s.run_alone("").unwrap();
                invocation.answers.iter().map(ToString::to_string).collect()
            })
            .collect();

        assert_eq!(answers, [vec!["day", "2"], vec!["part"], vec!["day"]]);
    }

    #[test]
    fn day_input_uses_the_registered_year_and_removes_the_final_newline() {
        let raw: String = aoc_harness::input!(2);

        assert_eq!(raw, "hello");
    }

    #[test]
    fn imported_result_alias_and_borrowed_parsed_values_work() {
        let registry = __aoc_registry();
        let options = aoc_harness::Options {
            day: vec![23.into()],
            ..Default::default()
        };
        let selected = registry.select(&options, false).unwrap();

        let result = selected[0].run_alone("one\ntwo").unwrap();
        let error = selected[0].run_alone("bad").err().unwrap();

        assert_eq!(result.answers[0].to_string(), "2");
        assert!(error.to_string().contains("generator: bad input"));
    }

    #[test]
    fn typed_preparation_and_timings_include_each_generation_and_cleanup() {
        let registry = __aoc_registry();
        let options = aoc_harness::Options {
            day: vec![20.into()],
            ..Default::default()
        };
        let selected = registry.select(&options, false).unwrap();
        GENERATIONS.store(0, Ordering::SeqCst);
        CLEANUPS.store(0, Ordering::SeqCst);

        let start = Instant::now();
        let results: Vec<_> = selected
            .iter()
            .map(|s| s.run_alone("fresh").unwrap())
            .collect();
        let elapsed = start.elapsed();
        let generation: Duration = results.iter().map(|r| r.generator).sum();

        assert_eq!(results[0].answers[0].to_string(), "5");
        assert_eq!(results[1].answers[0].to_string(), "0");
        assert_eq!(GENERATIONS.load(Ordering::SeqCst), 2);
        assert_eq!(CLEANUPS.load(Ordering::SeqCst), 2);
        assert!(generation >= Duration::from_millis(4));
        assert!(results[0].solver >= Duration::from_millis(3));
        assert!(elapsed >= generation + Duration::from_millis(6));

        for solution in selected {
            solution.execute_alone("fresh").unwrap();
        }

        assert_eq!(GENERATIONS.load(Ordering::SeqCst), 4);
        assert_eq!(CLEANUPS.load(Ordering::SeqCst), 4);
    }
}
