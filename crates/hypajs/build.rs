//! Builds `hypajs-runtime` as a static library, which `hypajs build` links into every program. Cargo cannot hand a
//! dependency's static library to another crate, so this script runs a separate Cargo build of the runtime.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR"));
    let runtime = manifest_dir.join("../runtime");
    println!("cargo::rerun-if-changed={}", runtime.display());
    for file in ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml"] {
        println!(
            "cargo::rerun-if-changed={}",
            manifest_dir.join("../..").join(file).display()
        );
    }
    println!("cargo::rerun-if-env-changed=RUSTFLAGS");

    let target = env::var("TARGET").expect("Cargo sets TARGET");
    let target_dir =
        PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR")).join("runtime");
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args([
            "rustc",
            "--lib",
            "--release",
            "--offline",
            "--crate-type",
            "staticlib",
        ])
        .arg("--manifest-path")
        .arg(runtime.join("Cargo.toml"))
        .arg("--target")
        .arg(&target)
        .arg("--target-dir")
        .arg(&target_dir)
        // `cargo clippy` sets this; the runtime only needs to be compiled here, not linted again.
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .status()
        .expect("cannot run Cargo to build the runtime");
    assert!(
        status.success(),
        "building the runtime static library failed: {status}"
    );

    let library = target_dir
        .join(&target)
        .join("release")
        .join("libhypajs_runtime.a");
    assert!(
        library.is_file(),
        "the runtime static library is missing: {}",
        library.display()
    );
    println!("cargo::rustc-env=HYPAJS_RUNTIME_LIB={}", library.display());
}
