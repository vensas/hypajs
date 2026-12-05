# Changelog

## Unreleased

- Add the Cargo workspace with the crates `parser`, `hir`, `mir`, `codegen`, `runtime` and `hypajs`, pinned to
  Rust 1.100.0.
- Add the `hypajs` command with `--version` and `--help`.
- Add CI that checks formatting, lints and tests on Linux and macOS.
- Add the compiler design document (`docs/design.md`).
- Add the NaN-boxed `Value` to the runtime, with ToNumber, ToBoolean, `typeof`, the arithmetic operators and the
  comparison operators for undefined, null, booleans and numbers, exported with a C ABI as `hypajs_*`.
