# hypajs

An ahead-of-time compiler that turns JavaScript and TypeScript into native binaries, built for low memory use and
high execution speed.

Status: `hypajs build` compiles a small subset of JavaScript to a native executable: number, boolean, string, `null` and
`undefined` values, variables, operators, control flow, functions and `console.log`. `hypajs check` parses a JavaScript
file and reports errors, and `hypajs dump-hir` prints the high-level intermediate representation (HIR). See
[docs/design.md](docs/design.md).

## Build and test

You need [rustup](https://rustup.rs). It installs the Rust version pinned in `rust-toolchain.toml`.

`hypajs build` and the tests need `clang` from LLVM 22:

- Debian and Ubuntu: `clang-22` from [apt.llvm.org](https://apt.llvm.org).
- macOS: `brew install llvm@22`.

hypajs uses the `clang` that `HYPAJS_CLANG` names. Without it, it tries `clang-22` on `PATH`, then Homebrew's
`llvm@22`, then `clang` on `PATH`, and accepts only a `clang` from LLVM 22.

The tests also need Node 26.14.0, the version in `.node-version`, as `node` on `PATH`.

```sh
cargo build --workspace
cargo test --workspace
```

The differential tests run every program in `tests/js/` with Node and as a binary built by `hypajs build`. They
fail when stdout or the exit code differ, with a line diff of the two outputs, or when `hypajs build` rejects the
program, with its error. To test a new JavaScript feature, add a program to `tests/js/`; Node decides what it must
print.

CI also runs these two checks; run them before you push:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```

Run the compiler from the workspace:

```sh
cargo run -p hypajs -- --version
```

## Build a program

```sh
cargo run -p hypajs -- build app.js -o app
./app
```

`build` compiles one JavaScript file to a native executable. It prints nothing and exits 0 on success. Errors in the
file are printed like those of `check`, and the command exits 1. The executable prints what Node prints for the
same file. A `let` or `const` read or written before its declaration prints
`Uncaught ReferenceError: Cannot access 'a' before initialization` on stderr and exits 1. Reading a property of
`undefined` or `null` and building a string longer than 536870888 code units end the same way with a TypeError or a
RangeError. Calling a value that is not a function prints `Uncaught TypeError: x is not a function` and exits 1.
Deep recursion overflows the native stack and crashes instead of throwing a RangeError.

`build` supports everything in the HIR (see below). A string is stored with one byte per code unit when all its units
fit Latin-1, and with two bytes per UTF-16 code unit otherwise. String memory is never freed yet. `console.log`
follows Node's format specifiers (`%s %d %i %f %j %o %O %c %%`) in a first string argument; `%o` and `%O` print a
function like `console.log` does, without its properties.

A function is a heap object. `console.log` prints it as `[Function: name]`, converting it to a string gives its
source text, and `length` and `name` read its parameter count and name. Function memory is never freed yet.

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

Statements inside a block, an `if` or a loop are indented below it. `while`, `do`-`while` and `for` all print as
`loop #n` with `while <test>` or `do-while <test>` and `update <expr>`; `#n` numbers the loop or labeled statement that
`break #n` and `continue #n` jump to. A `let` or `const` declared in a block or a `for` header gets its own slot, and
its `init` runs each time the block is entered, so each loop iteration has a fresh variable. `?:` prints as
`(cond ...)`, and `&&`, `||` and `??` as `(and ...)`, `(or ...)` and `(nullish ...)`.

Each function prints after the body as `function #n name` with its `params` and its own `body`; `(function #n)`
creates a function object and `(call f args...)` calls it. Function declarations are stored before the first
statement of their program or function body, so they can be called before their declaration. A slot marked
`shared` is a program variable that a function uses. A function can't know whether a shared `let` or `const` is
initialized yet, so it checks when it runs: `load-checked` and `store-checked`.

A slot marked `captured` is a variable of a function or block that a function inside it uses; every other slot stays
in its frame. A captured variable lives in a heap cell. `cell $n` gives it a new cell at the start of its block or
function, so each entry into a block, and each loop iteration, has its own variable. A function lists the captured
slots it needs under `captures`, and each new function object holds their cells. A `for` loop whose header declares a
captured `let` or `const` prints `fresh $n`: before the first test and before each update the variable moves to a new
cell holding its current value, so closures made in one iteration keep that iteration's variable. A `var` is one
variable for the whole function or program.

The HIR covers number, boolean, string, `null` and `undefined` literals, template literals without a tag, `var`, `let`
and `const` with block scoping, `if`/`else`, `while`, `do`-`while`, `for`, `break` and `continue` with and without
labels, labeled statements, block statements, the conditional operator, `&&`, `||`, `??`, `=`, `+=`, `-=`, `*=`, `/=`,
`%=`, `++`, `--`, the unary operators `-`, `+`, `!`, `typeof` and `void`, the operators `+ - * / %`,
`== != === !== < <= > >=`, the comma operator, reading `.length`, `.name` and `[key]`, function declarations, function
expressions, arrow functions, `return`, calls to functions and calls to `console.log`. A call with fewer arguments
than parameters passes `undefined` for the rest; extra arguments are evaluated and ignored. A function can use the
variables of every enclosing function and block, and of the program's top level. Function declarations inside a block, method calls, `this`, `arguments`, default and rest parameters,
generators and async functions are errors. A string's `length` and indices count UTF-16 code units, and a function's
`length` and `name` are its parameter count and name; every other property of a string, number, boolean or function
reads as `undefined`, and other property names after `.` are errors. Assigning to a `const`, declaring a `let` or
`const` name twice in one scope or also with `var`, and declaring `undefined`, `NaN` or `Infinity` with `var` or at the
top level are errors. An assignment to a `const` is an error even where it never runs, such as in an `if` branch that is
not taken, while Node throws a TypeError only when it runs. Every other construct is an error that names it.

## Layout

| Crate | Role |
|---|---|
| `crates/hypajs` | Command-line driver |
| `crates/parser` | Parses JavaScript and TypeScript |
| `crates/hir` | High-level intermediate representation |
| `crates/mir` | Typed SSA intermediate representation |
| `crates/codegen` | Native code generation |
| `crates/runtime` | Runtime library linked into compiled binaries |

## License

hypajs is licensed under the [MIT License](LICENSE).
