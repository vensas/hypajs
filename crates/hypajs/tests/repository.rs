const CI_WORKFLOW: &str = include_str!("../../../.github/workflows/ci.yml");
const README: &str = include_str!("../../../README.md");
const NODE_VERSION: &str = include_str!("../../../.node-version");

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
fn node_is_pinned_to_an_exact_version() {
    let version = NODE_VERSION.trim();
    let parts: Vec<&str> = version.split('.').collect();

    assert!(
        parts.len() == 3
            && parts
                .iter()
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())),
        ".node-version holds `{version}`, not an exact major.minor.patch version"
    );
}

#[test]
fn ci_installs_the_pinned_node_before_the_tests() {
    let lines = active_workflow_lines();
    let position = |line: &str| lines.iter().position(|candidate| *candidate == line);

    let setup =
        position("- uses: actions/setup-node@8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce # v7.2.0")
            .expect("CI lacks actions/setup-node");
    assert_eq!(
        lines.get(setup + 2),
        Some(&"node-version-file: .node-version"),
        "actions/setup-node does not read .node-version"
    );
    assert!(
        position("- run: cargo test --workspace").is_some_and(|test| setup < test),
        "CI runs the tests before it installs Node"
    );
}

#[test]
fn readme_names_the_pinned_node() {
    let version = NODE_VERSION.trim();

    assert!(
        README.contains(&format!("Node {version}")),
        "README lacks Node {version}"
    );
}

#[test]
fn readme_names_the_pinned_llvm() {
    let major = hypajs::LLVM_MAJOR;

    assert!(
        README.contains(&format!("LLVM {major}")),
        "README lacks LLVM {major}"
    );
}
