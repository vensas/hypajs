# hypajs

An ahead-of-time compiler that turns JavaScript and TypeScript into native binaries, built for low memory use and
high execution speed.

Status: `hypajs check` parses a JavaScript file and reports errors; the compiler does not compile anything yet. See
[docs/design.md](docs/design.md).

## Build and test

You need [rustup](https://rustup.rs). It installs the Rust version pinned in `rust-toolchain.toml`.

```sh
cargo build --workspace
cargo test --workspace
```

CI also runs these two checks; run them before you push:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```

Run the compiler from the workspace:

```sh
cargo run -p hypajs -- --version
```

## Check a file

```sh
cargo run -p hypajs -- check app.js
```

`check` parses one JavaScript file. It prints nothing and exits 0 when the file is valid. Otherwise it prints one
line per error on stderr and exits 1:

```
app.js:2:11: error: `eval` is not supported: all code must be known at build time
```

Line and column start at 1; a column counts characters. Syntax errors are reported first. A file without syntax
errors is checked for direct `eval(...)` calls, `new Function(...)` and `with` statements, which hypajs does not
compile. They are rejected by name, also where the program declares its own `eval` or `Function`.

## Layout

| Crate | Role |
|---|---|
| `crates/hypajs` | Command-line driver |
| `crates/parser` | Parses JavaScript and TypeScript |
| `crates/hir` | High-level intermediate representation |
| `crates/mir` | Typed SSA intermediate representation |
| `crates/codegen` | Native code generation |
| `crates/runtime` | Runtime library linked into compiled binaries |
