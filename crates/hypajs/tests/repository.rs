const CI_WORKFLOW: &str = include_str!("../../../.github/workflows/ci.yml");
const README: &str = include_str!("../../../README.md");

fn active_workflow_lines() -> Vec<&'static str> {
    CI_WORKFLOW
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .collect()
}

#[test]
fn ci_workflow_runs_required_commands_on_linux_and_macos() {
    let lines = active_workflow_lines();

    assert!(
        lines.contains(&"os: [ubuntu-latest, macos-latest]"),
        "CI matrix lacks Linux or macOS"
    );
    for command in [
        "cargo fmt --check",
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo build --workspace",
        "cargo test --workspace",
    ] {
        assert!(
            lines.contains(&format!("- run: {command}").as_str()),
            "CI lacks step `{command}`"
        );
    }
}

#[test]
fn readme_documents_build_and_test() {
    for command in ["cargo build --workspace", "cargo test --workspace"] {
        assert!(README.contains(command), "README lacks `{command}`");
    }
}

#[test]
fn ci_installs_the_pinned_llvm_on_linux_and_macos() {
    let lines = active_workflow_lines();
    let major = hypajs::LLVM_MAJOR;

    for install in [
        format!("sudo apt-get install -y clang-{major}"),
        format!("brew install llvm@{major}"),
    ] {
        assert!(lines.contains(&install.as_str()), "CI lacks `{install}`");
    }
}

#[test]
fn readme_names_the_pinned_llvm() {
    let major = hypajs::LLVM_MAJOR;

    assert!(
        README.contains(&format!("LLVM {major}")),
        "README lacks LLVM {major}"
    );
}
