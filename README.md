# hypajs

An ahead-of-time compiler that turns JavaScript and TypeScript into native binaries, built for low memory use and
high execution speed.

Status: the workspace and the command-line entry point exist; the compiler does not compile anything yet. See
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

## Layout

| Crate | Role |
|---|---|
| `crates/hypajs` | Command-line driver |
| `crates/parser` | Parses JavaScript and TypeScript |
| `crates/hir` | High-level intermediate representation |
| `crates/mir` | Typed SSA intermediate representation |
| `crates/codegen` | Native code generation |
| `crates/runtime` | Runtime library linked into compiled binaries |
