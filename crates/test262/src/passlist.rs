//! The pass list: the tests that pass with hypajs, one path per line relative to the test262 checkout.

use std::collections::BTreeSet;

const HEADER: &str = "\
# test262 tests that pass with hypajs, one path per line.
# `cargo test262` fails when one of them fails; `cargo test262 --update` rewrites this file.
";

pub fn parse(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

pub fn render(passed: &BTreeSet<String>) -> String {
    let mut text = HEADER.to_owned();
    for test in passed {
        text.push_str(test);
        text.push('\n');
    }
    text
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Listed tests that ran and failed.
    pub regressions: Vec<String>,
    /// Listed tests that did not run: skipped now, or no longer in the selection.
    pub missing: Vec<String>,
    /// Tests that passed but are not listed.
    pub unlisted: Vec<String>,
}

impl Comparison {
    pub fn is_success(&self) -> bool {
        self.regressions.is_empty() && self.missing.is_empty()
    }
}

/// Compares the listed tests with the outcome of a run. `failed` holds the tests that ran and did not pass.
pub fn compare(
    listed: &BTreeSet<String>,
    passed: &BTreeSet<String>,
    failed: &BTreeSet<String>,
) -> Comparison {
    let mut comparison = Comparison::default();
    for test in listed {
        if failed.contains(test) {
            comparison.regressions.push(test.clone());
        } else if !passed.contains(test) {
            comparison.missing.push(test.clone());
        }
    }
    comparison.unlisted = passed.difference(listed).cloned().collect();
    comparison
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn comments_and_blank_lines_are_ignored() {
        assert_eq!(
            parse("# header\n\ntest/a.js\n  test/b.js  \n"),
            set(&["test/a.js", "test/b.js"])
        );
    }

    #[test]
    fn rendering_sorts_the_tests_and_parses_back() {
        let passed = set(&["test/b.js", "test/a.js"]);
        let text = render(&passed);

        assert!(text.ends_with("test/a.js\ntest/b.js\n"), "{text}");
        assert!(text.starts_with('#'));
        assert_eq!(parse(&text), passed);
    }

    #[test]
    fn a_listed_test_that_fails_is_a_regression() {
        let comparison = compare(
            &set(&["test/a.js", "test/b.js"]),
            &set(&["test/a.js"]),
            &set(&["test/b.js"]),
        );

        assert_eq!(comparison.regressions, ["test/b.js"]);
        assert!(!comparison.is_success());
    }

    #[test]
    fn a_listed_test_that_did_not_run_is_missing() {
        let comparison = compare(&set(&["test/a.js"]), &set(&[]), &set(&[]));

        assert_eq!(comparison.missing, ["test/a.js"]);
        assert!(!comparison.is_success());
    }

    #[test]
    fn unlisted_passes_are_reported_without_failing() {
        let comparison = compare(
            &set(&["test/a.js"]),
            &set(&["test/a.js", "test/c.js"]),
            &set(&["test/d.js"]),
        );

        assert_eq!(comparison.unlisted, ["test/c.js"]);
        assert!(comparison.regressions.is_empty());
        assert!(comparison.is_success());
    }
}
