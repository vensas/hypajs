# Changelog

## Unreleased

- Add the Cargo workspace with the crates `parser`, `hir`, `mir`, `codegen`, `runtime` and `hypajs`, pinned to
  Rust 1.100.0.
- Add the `hypajs` command with `--version` and `--help`.
- Add CI that checks formatting, lints and tests on Linux and macOS.
- Add the compiler design document (`docs/design.md`).
- Add the NaN-boxed `Value` to the runtime, with ToNumber, ToBoolean, `typeof`, the arithmetic operators and the
  comparison operators for undefined, null, booleans and numbers, exported with a C ABI as `hypajs_*`.
- Add `hypajs check <file>`, which parses a JavaScript file with oxc and reports syntax errors, direct `eval` calls,
  `new Function` and `with` statements as `<file>:<line>:<column>: error: <message>`.
- Add the HIR: literals, `var`/`let`/`const`, assignment, unary, arithmetic and comparison operators and
  `console.log` calls lower to a desugared form with variables resolved to slots and temporal-dead-zone checks.
  Assigning to a `const`, redeclaring a `let` or `const` and unsupported constructs are compile errors.
- Add `hypajs dump-hir <file>`, which prints the HIR of a file.
