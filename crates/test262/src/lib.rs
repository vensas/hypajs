//! Runs a selection of test262 at a pinned revision with hypajs and compares the result with the pass list in
//! `tests/test262/passing`. See the README, "Run test262".

pub mod checkout;
pub mod metadata;
pub mod passlist;
pub mod runner;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;

use runner::{Outcome, Runner};

pub const USAGE: &str = "\
Usage: cargo test262 [OPTIONS] [PATH...]

Runs the test262 selection in tests/test262/selection with hypajs and compares the result with the pass list in
tests/test262/passing. PATH limits the run to tests whose path starts with it, such as
test/language/expressions/addition.

Options:
      --update        Rewrite the pass list with the tests that pass (needs the whole selection)
  -j, --jobs <N>      Run N tests at once [default: the number of CPUs]
      --test262 <DIR> Use the test262 checkout in DIR, at the pinned commit [default: target/test262]
  -v, --verbose       Print every failed and skipped test with its reason
  -h, --help          Print help
";

/// The files of the test262 setup in the repository.
pub struct Setup {
    pub root: PathBuf,
}

impl Setup {
    pub fn new(root: PathBuf) -> Setup {
        Setup { root }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.root.join("tests/test262").join(name)
    }

    pub fn pass_list(&self) -> PathBuf {
        self.file("passing")
    }

    fn read(&self, name: &str) -> Result<String, String> {
        let path = self.file(name);
        fs::read_to_string(&path)
            .map_err(|error| format!("cannot read '{}': {error}", path.display()))
    }

    fn lines(&self, name: &str) -> Result<Vec<String>, String> {
        Ok(self
            .read(name)?
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub update: bool,
    pub jobs: Option<usize>,
    pub test262: Option<PathBuf>,
    pub verbose: bool,
    pub filters: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Invocation {
    Run(Options),
    Help,
}

pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Invocation, String> {
    let mut options = Options {
        update: false,
        jobs: None,
        test262: None,
        verbose: false,
        filters: Vec::new(),
    };
    let mut args = args.into_iter();
    while let Some(argument) = args.next() {
        let text = argument
            .to_str()
            .ok_or_else(|| format!("argument {argument:?} is not UTF-8"))?;
        match text {
            "-h" | "--help" => return Ok(Invocation::Help),
            "--update" => options.update = true,
            "-v" | "--verbose" => options.verbose = true,
            "-j" | "--jobs" => {
                let jobs = args
                    .next()
                    .and_then(|jobs| jobs.to_str()?.parse::<usize>().ok())
                    .filter(|jobs| *jobs > 0)
                    .ok_or("--jobs needs a positive number")?;
                options.jobs = Some(jobs);
            }
            "--test262" => {
                let directory = args.next().ok_or("--test262 needs a directory")?;
                options.test262 = Some(PathBuf::from(directory));
            }
            _ if text.starts_with('-') => return Err(format!("unexpected argument '{text}'")),
            _ => options.filters.push(text.trim_end_matches('/').to_owned()),
        }
    }
    if options.update && !options.filters.is_empty() {
        return Err("--update rewrites the whole pass list; leave out the paths".to_owned());
    }
    Ok(Invocation::Run(options))
}

/// The `.js` tests below the selected directories of `checkout`, as sorted paths relative to it. `_FIXTURE.js`
/// files are imported by module tests and are no tests.
pub fn collect(checkout: &Path, selection: &[String]) -> Result<Vec<String>, String> {
    let mut tests = Vec::new();
    for directory in selection {
        let path = checkout.join(directory);
        if !path.is_dir() {
            return Err(format!(
                "the selected directory '{}' does not exist",
                path.display()
            ));
        }
        walk(&path, &mut tests)?;
    }
    let mut tests: Vec<String> = tests
        .into_iter()
        .filter_map(|path| {
            let relative = path.strip_prefix(checkout).ok()?;
            let parts: Vec<String> = relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy().into_owned())
                .collect();
            Some(parts.join("/"))
        })
        .filter(|path| path.ends_with(".js") && !path.ends_with("_FIXTURE.js"))
        .collect();
    tests.sort();
    tests.dedup();
    Ok(tests)
}

fn walk(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read '{}': {error}", directory.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("cannot read '{}': {error}", directory.display()))?;
        let path = entry.path();
        if path.is_dir() {
            walk(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Whether `test` is selected by `filters`: every test when there is none, else those below one of them.
pub fn matches(test: &str, filters: &[String]) -> bool {
    filters.is_empty()
        || filters.iter().any(|filter| {
            test == filter
                || test
                    .strip_prefix(filter.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
}

/// The summary line of a run.
pub fn summary(revision: &str, passed: usize, failed: usize, skipped: usize) -> String {
    let short = revision.get(..12).unwrap_or(revision);
    format!("test262 {short}: {passed} passed, {failed} failed, {skipped} skipped")
}

/// Reads harness file `name`: the replacement in `tests/test262/harness` when there is one, else test262's.
fn harness(setup: &Setup, checkout: &Path, name: &str) -> Result<String, String> {
    let relative = Path::new(name);
    if !relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(format!("the include '{name}' is not a harness file name"));
    }
    let replacement = setup.file("harness").join(relative);
    let path = if replacement.is_file() {
        replacement
    } else {
        checkout.join("harness").join(relative)
    };
    fs::read_to_string(&path).map_err(|error| format!("cannot read '{}': {error}", path.display()))
}

/// Runs the selection and reports it. Returns whether the run matches the pass list.
pub fn execute(
    setup: &Setup,
    options: &Options,
    compiler: Vec<OsString>,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let mut say = |line: String| {
        writeln!(out, "{line}").map_err(|error| format!("cannot write the report: {error}"))
    };
    let revision = checkout::parse_revision(&setup.read("revision")?)?;
    let checkout = match &options.test262 {
        Some(directory) => {
            checkout::check(directory, &revision)?;
            directory.clone()
        }
        None => {
            let directory = setup.root.join("target/test262");
            checkout::ensure(&directory, &revision)?;
            directory
        }
    };
    let features: BTreeSet<String> = setup.lines("features")?.into_iter().collect();
    let tests: Vec<String> = collect(&checkout, &setup.lines("selection")?)?
        .into_iter()
        .filter(|test| matches(test, &options.filters))
        .collect();
    if tests.is_empty() {
        return Err(format!("no test matches {}", options.filters.join(" ")));
    }

    let jobs = options
        .jobs
        .or_else(|| thread::available_parallelism().ok().map(Into::into))
        .unwrap_or(1)
        .min(tests.len());
    let work = setup.root.join("target/test262-work");
    let outcomes = run_all(setup, &checkout, &tests, &features, jobs, &work, &compiler)?;

    let mut passed = BTreeSet::new();
    let mut failed = BTreeSet::new();
    let mut skipped = 0;
    for (test, outcome) in tests.iter().zip(&outcomes) {
        match outcome {
            Outcome::Pass => {
                passed.insert(test.clone());
            }
            Outcome::Fail(reason) => {
                if options.verbose {
                    say(format!("FAIL    {test}: {reason}"))?;
                }
                failed.insert(test.clone());
            }
            Outcome::Skip(reason) => {
                if options.verbose {
                    say(format!("SKIP    {test}: {reason}"))?;
                }
                skipped += 1;
            }
        }
    }

    let listed: BTreeSet<String> = passlist::parse(&setup.read("passing")?)
        .into_iter()
        .filter(|test| matches(test, &options.filters))
        .collect();
    let comparison = passlist::compare(&listed, &passed, &failed);
    for test in &comparison.regressions {
        let reason = tests
            .iter()
            .position(|candidate| candidate == test)
            .and_then(|index| match &outcomes[index] {
                Outcome::Fail(reason) => Some(reason.as_str()),
                _ => None,
            })
            .unwrap_or_default();
        say(format!("REGRESSED {test}: {reason}"))?;
    }
    for test in &comparison.missing {
        say(format!(
            "MISSING {test}: on the pass list, but skipped or not in the selection"
        ))?;
    }
    for test in &comparison.unlisted {
        say(format!(
            "NEW     {test}: passes, but is not on the pass list"
        ))?;
    }
    say(summary(&revision, passed.len(), failed.len(), skipped))?;

    if options.update {
        let path = setup.pass_list();
        fs::write(&path, passlist::render(&passed))
            .map_err(|error| format!("cannot write '{}': {error}", path.display()))?;
        say(format!(
            "Wrote {} tests to {}",
            passed.len(),
            path.display()
        ))?;
        return Ok(true);
    }
    if !comparison.unlisted.is_empty() {
        say(format!(
            "{} tests pass but are not on the pass list; run `cargo test262 --update` to add them",
            comparison.unlisted.len()
        ))?;
    }
    if !comparison.is_success() {
        say(format!(
            "{} tests on the pass list failed and {} did not run",
            comparison.regressions.len(),
            comparison.missing.len()
        ))?;
    }
    Ok(comparison.is_success())
}

fn run_all(
    setup: &Setup,
    checkout: &Path,
    tests: &[String],
    features: &BTreeSet<String>,
    jobs: usize,
    work: &Path,
    compiler: &[OsString],
) -> Result<Vec<Outcome>, String> {
    let next = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel();
    let mut outcomes: Vec<Option<Outcome>> = tests.iter().map(|_| None).collect();
    thread::scope(|scope| -> Result<(), String> {
        for job in 0..jobs {
            let runner = Runner {
                compiler: compiler.to_vec(),
                work: work.join(job.to_string()),
            };
            fs::create_dir_all(&runner.work)
                .map_err(|error| format!("cannot create '{}': {error}", runner.work.display()))?;
            let sender = sender.clone();
            let next = &next;
            scope.spawn(move || {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(test) = tests.get(index) else {
                        break;
                    };
                    let outcome = run_one(setup, checkout, test, features, &runner);
                    if sender.send((index, outcome)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        let mut done = 0;
        for (index, outcome) in receiver {
            outcomes[index] = Some(outcome);
            done += 1;
            if done % 1000 == 0 {
                eprintln!("{done}/{} tests", tests.len());
            }
        }
        Ok(())
    })?;
    Ok(outcomes
        .into_iter()
        .map(|outcome| outcome.unwrap_or_else(|| Outcome::Fail("the test did not run".to_owned())))
        .collect())
}

fn run_one(
    setup: &Setup,
    checkout: &Path,
    test: &str,
    features: &BTreeSet<String>,
    runner: &Runner,
) -> Outcome {
    let source = match fs::read_to_string(checkout.join(test)) {
        Ok(source) => source,
        Err(error) => return Outcome::Fail(format!("cannot read the test: {error}")),
    };
    let metadata = match metadata::parse(&source) {
        Ok(metadata) => metadata,
        Err(error) => return Outcome::Fail(error),
    };
    if let Some(reason) = runner::skip_reason(&metadata, features) {
        return Outcome::Skip(reason);
    }
    runner.run(&metadata, &source, &|name| harness(setup, checkout, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Result<Invocation, String> {
        parse_args(items.iter().map(OsString::from))
    }

    #[test]
    fn arguments_are_parsed() {
        assert_eq!(
            args(&["--update", "-j", "4", "--test262", "/tmp/t", "-v"]),
            Ok(Invocation::Run(Options {
                update: true,
                jobs: Some(4),
                test262: Some(PathBuf::from("/tmp/t")),
                verbose: true,
                filters: Vec::new(),
            }))
        );
        assert_eq!(args(&["--help"]), Ok(Invocation::Help));
    }

    #[test]
    fn paths_filter_the_run() {
        let Ok(Invocation::Run(options)) = args(&["test/language/types/"]) else {
            panic!("arguments are valid");
        };

        assert_eq!(options.filters, ["test/language/types"]);
        assert!(matches("test/language/types/a.js", &options.filters));
        assert!(matches("test/language/types", &options.filters));
        assert!(!matches("test/language/typesx/a.js", &options.filters));
        assert!(matches("test/anything.js", &[]));
    }

    #[test]
    fn invalid_arguments_are_rejected() {
        assert!(args(&["--jobs", "0"]).is_err());
        assert!(args(&["--jobs"]).is_err());
        assert!(args(&["--test262"]).is_err());
        assert!(args(&["--frobnicate"]).is_err());
        assert!(args(&["--update", "test/language"]).is_err());
    }

    #[test]
    fn the_summary_counts_passed_failed_and_skipped_tests() {
        assert_eq!(
            summary("169bb1606b2fa39589677883e833eb5ebf210cd9", 3, 2, 1),
            "test262 169bb1606b2f: 3 passed, 2 failed, 1 skipped"
        );
    }

    #[test]
    fn harness_names_stay_inside_the_harness_directory() {
        let setup = Setup::new(PathBuf::from("/nonexistent"));

        assert!(
            harness(&setup, Path::new("/nonexistent"), "../secret.js")
                .unwrap_err()
                .contains("not a harness file name")
        );
    }

    #[test]
    fn a_harness_replacement_wins_over_test262() {
        let root =
            std::env::temp_dir().join(format!("hypajs-test262-harness-{}", std::process::id()));
        let checkout = root.join("checkout");
        fs::create_dir_all(root.join("tests/test262/harness")).unwrap();
        fs::create_dir_all(checkout.join("harness")).unwrap();
        fs::write(root.join("tests/test262/harness/assert.js"), "ours").unwrap();
        fs::write(checkout.join("harness/assert.js"), "theirs").unwrap();
        fs::write(checkout.join("harness/sta.js"), "upstream").unwrap();
        let setup = Setup::new(root.clone());

        assert_eq!(harness(&setup, &checkout, "assert.js").unwrap(), "ours");
        assert_eq!(harness(&setup, &checkout, "sta.js").unwrap(), "upstream");
        assert!(harness(&setup, &checkout, "missing.js").is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tests_are_collected_sorted_without_fixtures() {
        let root =
            std::env::temp_dir().join(format!("hypajs-test262-collect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("test/b")).unwrap();
        fs::create_dir_all(root.join("test/a")).unwrap();
        for file in [
            "test/b/2.js",
            "test/a/1.js",
            "test/a/x_FIXTURE.js",
            "test/a/notes.md",
        ] {
            fs::write(root.join(file), "").unwrap();
        }

        assert_eq!(
            collect(&root, &["test".to_owned()]).unwrap(),
            ["test/a/1.js", "test/b/2.js"]
        );
        assert!(collect(&root, &["missing".to_owned()]).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    /// A compiler that rejects programs containing `FAILME` and otherwise writes a program that exits 0.
    #[cfg(unix)]
    fn stub_compiler() -> Vec<OsString> {
        let script = r#"if grep -q FAILME "$1"; then echo "$1:1:1: error: rejected" >&2; exit 1; fi
printf '#!/bin/sh\nexit 0\n' > "$2" && chmod +x "$2""#;
        ["/bin/sh", "-c", script, "stub"]
            .into_iter()
            .map(OsString::from)
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn a_run_reports_regressions_and_new_passes_and_update_rewrites_the_pass_list() {
        use std::process::Command;

        let root = std::env::temp_dir().join(format!("hypajs-test262-run-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let checkout = root.join("checkout");
        let config = root.join("tests/test262");
        fs::create_dir_all(checkout.join("test")).unwrap();
        fs::create_dir_all(checkout.join("harness")).unwrap();
        fs::create_dir_all(&config).unwrap();
        let header = "/*---\nflags: [onlyStrict]\n---*/\n";
        fs::write(checkout.join("test/a.js"), header).unwrap();
        fs::write(checkout.join("test/b.js"), format!("{header}FAILME")).unwrap();
        fs::write(checkout.join("test/c.js"), header).unwrap();
        fs::write(checkout.join("test/d.js"), "/*---\nflags: [async]\n---*/\n").unwrap();
        fs::write(checkout.join("harness/assert.js"), "").unwrap();
        fs::write(checkout.join("harness/sta.js"), "").unwrap();
        let vcs = |arguments: &[&str]| {
            let output = Command::new("git")
                .arg("-C")
                .arg(&checkout)
                .args(arguments)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        vcs(&["init", "--quiet"]);
        vcs(&[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "empty",
        ]);
        let revision = vcs(&["rev-parse", "HEAD"]);
        fs::write(config.join("revision"), revision.trim()).unwrap();
        fs::write(config.join("selection"), "test\n").unwrap();
        fs::write(config.join("features"), "").unwrap();
        fs::write(config.join("passing"), "test/a.js\ntest/b.js\n").unwrap();
        let setup = Setup::new(root.clone());
        let mut options = Options {
            update: false,
            jobs: Some(2),
            test262: Some(checkout.clone()),
            verbose: false,
            filters: Vec::new(),
        };

        let mut report = Vec::new();
        let success = execute(&setup, &options, stub_compiler(), &mut report).unwrap();
        let report = String::from_utf8(report).unwrap();

        assert!(!success, "{report}");
        assert!(
            report.contains("REGRESSED test/b.js: strict: build failed: rejected"),
            "{report}"
        );
        assert!(report.contains("NEW     test/c.js"), "{report}");
        assert!(
            report.contains(": 2 passed, 1 failed, 1 skipped"),
            "{report}"
        );

        options.update = true;
        let mut report = Vec::new();
        assert!(execute(&setup, &options, stub_compiler(), &mut report).unwrap());
        assert_eq!(
            fs::read_to_string(config.join("passing")).unwrap(),
            passlist::render(&["test/a.js".to_owned(), "test/c.js".to_owned()].into())
        );

        options.update = false;
        let mut report = Vec::new();
        assert!(execute(&setup, &options, stub_compiler(), &mut report).unwrap());
        fs::remove_dir_all(&root).unwrap();
    }
}
