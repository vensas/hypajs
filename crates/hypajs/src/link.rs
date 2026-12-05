//! Compiles LLVM IR with `clang` from the pinned LLVM version and links it with the runtime.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// The LLVM major version whose `clang` compiles and links programs.
pub const LLVM_MAJOR: u32 = 22;

/// The environment variable that names the `clang` to use.
pub const CLANG_VARIABLE: &str = "HYPAJS_CLANG";

const RUNTIME: &[u8] = include_bytes!(env!("HYPAJS_RUNTIME_LIB"));

/// The system libraries the Rust standard library in the runtime needs, as `rustc --print native-static-libs`
/// reports them. On macOS that is libSystem, which `clang` links by default.
#[cfg(target_os = "linux")]
const SYSTEM_LIBRARIES: &[&str] = &[
    "-lgcc_s",
    "-lutil",
    "-lrt",
    "-lpthread",
    "-lm",
    "-ldl",
    "-lc",
];
#[cfg(not(target_os = "linux"))]
const SYSTEM_LIBRARIES: &[&str] = &[];

/// The `clang` commands to try, in order. A configured `clang` is the only candidate.
pub fn clang_candidates(configured: Option<OsString>) -> Vec<PathBuf> {
    if let Some(configured) = configured.filter(|configured| !configured.is_empty()) {
        return vec![PathBuf::from(configured)];
    }
    vec![
        PathBuf::from(format!("clang-{LLVM_MAJOR}")),
        PathBuf::from(format!("/opt/homebrew/opt/llvm@{LLVM_MAJOR}/bin/clang")),
        PathBuf::from(format!("/usr/local/opt/llvm@{LLVM_MAJOR}/bin/clang")),
        PathBuf::from("clang"),
    ]
}

/// The LLVM major version in the output of `clang --version`.
pub fn clang_major(version: &str) -> Option<u32> {
    let (_, rest) = version.split_once("clang version ")?;
    let major = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    major.parse().ok()
}

pub fn find_clang() -> Result<PathBuf, String> {
    let configured = env::var_os(CLANG_VARIABLE).filter(|configured| !configured.is_empty());
    let is_configured = configured.is_some();
    for candidate in clang_candidates(configured) {
        let output = match Command::new(&candidate).arg("--version").output() {
            Ok(output) => output,
            Err(error) if is_configured => {
                return Err(format!(
                    "cannot run {CLANG_VARIABLE} '{}': {error}",
                    candidate.display()
                ));
            }
            Err(_) => continue,
        };
        let major = clang_major(&String::from_utf8_lossy(&output.stdout));
        if major == Some(LLVM_MAJOR) {
            return Ok(candidate);
        }
        if is_configured {
            return Err(format!(
                "{CLANG_VARIABLE} '{}' is not clang from LLVM {LLVM_MAJOR}",
                candidate.display()
            ));
        }
    }
    Err(format!(
        "cannot find clang from LLVM {LLVM_MAJOR}: install LLVM {LLVM_MAJOR}, or set {CLANG_VARIABLE} to its clang"
    ))
}

/// Compiles the IR and links it with the runtime into the executable `output`. `clang`'s own messages go to `stderr`.
pub fn link(ir: &str, output: &Path, stderr: &mut dyn Write) -> Result<(), String> {
    let clang = find_clang()?;
    let work =
        TempDir::new().map_err(|error| format!("cannot create a temporary directory: {error}"))?;
    let module = work.path().join("program.ll");
    let runtime = work.path().join("libhypajs_runtime.a");
    fs::write(&module, ir)
        .and_then(|()| fs::write(&runtime, RUNTIME))
        .map_err(|error| format!("cannot write to '{}': {error}", work.path().display()))?;

    let result = Command::new(&clang)
        .arg("-O2")
        // The module has no target triple; clang compiles it for the host.
        .arg("-Wno-override-module")
        .arg(&module)
        .arg(&runtime)
        .arg("-o")
        .arg(output)
        .args(SYSTEM_LIBRARIES)
        .output()
        .map_err(|error| format!("cannot run '{}': {error}", clang.display()))?;
    stderr
        .write_all(&result.stderr)
        .map_err(|error| error.to_string())?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!("'{}' failed: {}", clang.display(), result.status))
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> io::Result<TempDir> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.subsec_nanos());
        let mut attempt = 0_u32;
        loop {
            let name = format!("hypajs-{}-{nanos}-{attempt}", std::process::id());
            let path = env::temp_dir().join(name);
            match fs::create_dir(&path) {
                Ok(()) => return Ok(TempDir(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && attempt < 100 => {
                    attempt += 1;
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn llvm_clang_reports_its_major_version() {
        assert_eq!(
            clang_major("Homebrew clang version 22.1.8\nTarget: arm64-apple-darwin25.6.0\n"),
            Some(22)
        );
        assert_eq!(
            clang_major("Ubuntu clang version 22.1.0 (++20260301+abc-1~exp1~20260301.12)\n"),
            Some(22)
        );
        assert_eq!(clang_major("clang version 23.0.0\n"), Some(23));
    }

    #[test]
    fn apple_clang_reports_its_own_version() {
        assert_eq!(
            clang_major("Apple clang version 21.0.0 (clang-2100.4.1.1)\n"),
            Some(21)
        );
    }

    #[test]
    fn output_without_a_clang_version_has_no_major_version() {
        assert_eq!(clang_major("gcc (GCC) 14.2.0\n"), None);
        assert_eq!(clang_major(""), None);
    }

    #[test]
    fn a_configured_clang_is_the_only_candidate() {
        assert_eq!(
            clang_candidates(Some(OsString::from("/opt/llvm/bin/clang"))),
            [PathBuf::from("/opt/llvm/bin/clang")]
        );
    }

    #[test]
    fn without_configuration_the_pinned_clang_comes_first() {
        for configured in [None, Some(OsString::new())] {
            let candidates = clang_candidates(configured);

            assert_eq!(candidates[0], PathBuf::from("clang-22"));
            assert_eq!(candidates.last(), Some(&PathBuf::from("clang")));
        }
    }

    #[test]
    fn temporary_directories_are_distinct_and_removed() {
        let first = TempDir::new().unwrap();
        let second = TempDir::new().unwrap();
        let path = first.path().to_owned();

        assert_ne!(first.path(), second.path());
        assert!(path.is_dir());
        drop(first);
        assert!(!path.exists());
    }

    #[test]
    fn the_runtime_library_is_embedded() {
        assert!(RUNTIME.starts_with(b"!<arch>\n"));
    }
}
