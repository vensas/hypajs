# hypajs

An ahead-of-time compiler that turns JavaScript and TypeScript into native binaries, built for low memory use and
high execution speed.

Status: `hypajs check` parses a JavaScript file and reports errors, and `hypajs dump-hir` lowers a small subset of
JavaScript to the high-level intermediate representation (HIR). The compiler does not produce binaries yet. See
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

## Show the HIR of a file

```sh
cargo run -p hypajs -- dump-hir app.js
```

`dump-hir` prints the HIR of one JavaScript file on stdout and exits 0. Errors are printed like those of `check`, and
the command exits 1. For this file:

```js
let a = 1;
console.log(a + 2);
```

it prints:

```
slots
  $0 let a
body
  init $0:a 1
  expr (console.log (add (load $0:a) 2))
```

Every variable is a numbered slot. `init` ends the temporal dead zone of a `let` or `const`. `load-tdz` and
`store-tdz` mark a read or write before that point, which throws a ReferenceError when it runs.

The HIR covers number, boolean, `null` and `undefined` literals, `var`, `let` and `const` at the top level of a file,
`=`, `+=`, `-=`, `*=`, `/=`, `%=`, `++`, `--`, the unary operators `-`, `+`, `!`, `typeof` and `void`, the operators
`+ - * / %`, `== != === !== < <= > >=`, the comma operator, and calls to `console.log`. Assigning to a `const`,
declaring a `let` or `const` name twice and declaring `undefined`, `NaN` or `Infinity` are errors. Every other construct is an error that names it.

## Layout

| Crate | Role |
|---|---|
| `crates/hypajs` | Command-line driver |
| `crates/parser` | Parses JavaScript and TypeScript |
| `crates/hir` | High-level intermediate representation |
| `crates/mir` | Typed SSA intermediate representation |
| `crates/codegen` | Native code generation |
| `crates/runtime` | Runtime library linked into compiled binaries |
