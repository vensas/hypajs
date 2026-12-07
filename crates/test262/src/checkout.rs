//! The test262 checkout at the pinned revision.

use std::fs;
use std::path::Path;
use std::process::Command;

pub const REPOSITORY: &str = "https://github.com/tc39/test262.git";

/// The pinned revision: the first line of `revision` that is not a comment.
pub fn parse_revision(text: &str) -> Result<String, String> {
    let revision = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .ok_or("the revision file names no commit")?;
    if revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(revision.to_ascii_lowercase())
    } else {
        Err(format!("`{revision}` is not a full commit hash"))
    }
}

/// Makes `directory` a checkout of `revision`, fetching only that commit when it is missing.
pub fn ensure(directory: &Path, revision: &str) -> Result<(), String> {
    if head(directory).as_deref() == Some(revision) {
        return Ok(());
    }
    eprintln!("Fetching test262 {revision} into {}", directory.display());
    fs::create_dir_all(directory)
        .map_err(|error| format!("cannot create '{}': {error}", directory.display()))?;
    if !directory.join(".git").exists() {
        git(directory, &["init", "--quiet"])?;
    }
    git(
        directory,
        &["fetch", "--quiet", "--depth", "1", REPOSITORY, revision],
    )?;
    git(
        directory,
        &["checkout", "--quiet", "--detach", "FETCH_HEAD"],
    )?;
    check(directory, revision)
}

/// Checks that `directory`, a checkout the user named, is at `revision`. It is never fetched or moved.
pub fn check(directory: &Path, revision: &str) -> Result<(), String> {
    match head(directory) {
        Some(head) if head == revision => Ok(()),
        head => Err(format!(
            "'{}' is at {}, not at the pinned test262 commit {revision}",
            directory.display(),
            head.as_deref().unwrap_or("no commit")
        )),
    }
}

fn head(directory: &Path) -> Option<String> {
    if !directory.join(".git").exists() {
        return None;
    }
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn git(directory: &Path, arguments: &[&str]) -> Result<(), String> {
    let status = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .status()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`git {}` failed: {status}", arguments.join(" ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_revision_is_a_full_commit_hash() {
        assert_eq!(
            parse_revision("# pinned\n169BB1606B2FA39589677883E833EB5EBF210CD9\n"),
            Ok("169bb1606b2fa39589677883e833eb5ebf210cd9".to_owned())
        );
        assert!(parse_revision("main\n").is_err());
        assert!(parse_revision("169bb16\n").is_err());
        assert!(parse_revision("# nothing\n").is_err());
    }

    #[test]
    fn a_checkout_at_another_commit_is_rejected_and_left_alone() {
        let directory =
            std::env::temp_dir().join(format!("hypajs-test262-check-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        for arguments in [
            &["init", "--quiet"][..],
            &[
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
            ],
        ] {
            git(&directory, arguments).unwrap();
        }
        let actual = head(&directory).unwrap();
        let pinned = "0".repeat(40);

        assert_eq!(check(&directory, &actual), Ok(()));
        let error = check(&directory, &pinned).unwrap_err();
        assert!(
            error.contains(&actual) && error.contains(&pinned),
            "{error}"
        );
        assert_eq!(head(&directory), Some(actual));
        assert!(check(&directory.join("missing"), &pinned).is_err());
        fs::remove_dir_all(&directory).unwrap();
    }
}
