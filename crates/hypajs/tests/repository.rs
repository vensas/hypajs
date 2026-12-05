const CI_WORKFLOW: &str = include_str!("../../../.github/workflows/ci.yml");
const README: &str = include_str!("../../../README.md");

#[test]
fn ci_workflow_runs_required_commands_on_linux_and_macos() {
    for runner in ["ubuntu-latest", "macos-latest"] {
        assert!(CI_WORKFLOW.contains(runner), "CI lacks runner {runner}");
    }
    for command in [
        "cargo fmt --check",
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo build --workspace",
        "cargo test --workspace",
    ] {
        assert!(
            CI_WORKFLOW.contains(&format!("run: {command}\n")),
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
