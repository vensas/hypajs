# hypajs

An ahead-of-time compiler that turns JavaScript and TypeScript into native binaries, built for low memory use and
high execution speed.

Status: `hypajs build` compiles a small subset of JavaScript to a native executable: number, boolean, string, `null`
and `undefined` values, variables, operators, control flow, functions, `this`, methods, `new`, objects, arrays,
exceptions and `console.log`. `hypajs check` parses a JavaScript file and reports errors, and `hypajs dump-hir` prints
the high-level intermediate representation (HIR). See [docs/design.md](docs/design.md).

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

## Run test262

```sh
cargo test262
```

`cargo test262` runs the [test262](https://github.com/tc39/test262) conformance suite with hypajs. It needs `git`
and the same `clang` as the tests, but not Node. On the first run it fetches the test262 commit in
`tests/test262/revision` into `target/test262`. `--test262 <DIR>` uses another checkout instead, which must
already be at that commit: the run fails otherwise and never fetches into it. It runs every test below the
directories in `tests/test262/selection`, builds each with the harness files it includes and runs the binary, then
prints a line such as:

```
test262 169bb1606b2f: 2491 passed, 3644 failed, 17697 skipped
```

A test is skipped when its `flags` include `async`, `module`, `CanBlockIsFalse` or `CanBlockIsTrue`, or when its
`features` name one that is not in `tests/test262/features`. A test without the `onlyStrict`, `noStrict` or `raw`
flag runs twice, in sloppy and strict mode, and passes only if both pass. A negative test of phase `parse` or
`resolution` passes when `hypajs build` rejects it with an error other than "not supported"; one of phase `runtime`
passes when the program ends with `Uncaught` and the expected error.

`tests/test262/passing` lists the tests that pass. The run fails, with exit code 1, when a listed test fails
(`REGRESSED`) or doesn't run any more (`MISSING`). Tests that pass but are not on the list are printed as `NEW` and
don't fail the run. After a change that makes tests pass, or one that is meant to drop tests, rewrite the list and
commit it:

```sh
cargo test262 --update
```

Paths limit a run to some tests, such as `cargo test262 test/language/expressions/addition`; `-v` prints the reason
for every failed and skipped test, and `-j <N>` sets how many tests run at once. `--update` always runs the whole
selection.

On macOS, the first start of each new binary can wait for a security assessment, which makes a full run much
slower. Adding the terminal under System Settings, Privacy & Security, Developer Tools turns the assessment off for
programs it starts.

test262's `harness/assert.js` needs `String` and `JSON`, which hypajs can't compile yet, so
`tests/test262/harness/assert.js` replaces it with the same checks. A harness file in that directory always wins
over test262's.

CI runs `cargo test262` on Linux. To move to a newer test262, change `tests/test262/revision`, run
`cargo test262 --update` and review the change of the pass list.

## Build a program

```sh
cargo run -p hypajs -- build app.js -o app
./app
```

`build` compiles one JavaScript file to a native executable. It prints nothing and exits 0 on success. Errors in the
file are printed like those of `check`, and the command exits 1. The executable prints what Node prints for the
same file. Deep recursion overflows the native stack and crashes instead of throwing a RangeError.

`throw` throws any value, and `try` with `catch (e)`, `catch` without a variable and `finally` works as in Node, also
across function calls. `finally` runs however its `try` ends: normally, by a throw, or by a `return`, `break` or
`continue` out of it. `Error`, `TypeError`, `RangeError` and `ReferenceError` make error objects with and without
`new`; an error inherits `name` from the prototype of its constructor and has its own `message`. Errors of the
runtime are such objects and can be caught: a `let` or `const` read or written before its declaration, reading an
undeclared variable, calling a value that is not a function, reading, writing or deleting a property of `undefined`
or `null`, `in` with a right operand that is no object, a cyclic `__proto__`, building a string longer than 536870888
code units, setting an array's `length` to anything but an integer from 0 to 4294967295 and `for`-`of` over a value
that is not iterable. An exception that no `catch` receives prints `Uncaught` and the error on stderr, such as
`Uncaught TypeError: x is not a function`, and exits 1. An error prints as `name: message`; any other value as
`console.log` would print it inside an object, such as `Uncaught 'text'`.

Exceptions use an error flag instead of unwind tables: a runtime call or a compiled function that throws returns a
marker value, the thrown value waits in the runtime, and the caller checks the result after each call. Errors still
differ from Node in a few places. They have no `stack`, so `console.log` prints them as Node prints an error without
a stack, `[TypeError: x is not a function]`. An error converts to a string as `[object Object]`. Joining an array to a
string longer than the maximum length still ends the program with an uncaught RangeError, even inside `try`.

`build` supports everything in the HIR (see below). A string is stored with one byte per code unit when all its units
fit Latin-1, and with two bytes per UTF-16 code unit otherwise. String memory is never freed yet. `console.log`
follows Node's format specifiers (`%s %d %i %f %j %o %O %c %%`) in a first string argument; `%o` prints a function
without its hidden properties.

A function is a heap object. `console.log` prints it as `[Function: name]`, converting it to a string gives its
source text, and `length` and `name` read its parameter count and name. Function memory is never freed yet.

`this` in a function is the `this` of its call: the object for a method call `o.m()`, and `undefined` for a plain call
in strict code, which starts with `'use strict'` in the program or in the function or a function around it. An arrow
function uses the `this` of the function around it, and at the top level `this` is an empty object, like the
`module.exports` that Node passes a CommonJS module. `new F(...)` calls `F` with a new object whose prototype is
`F.prototype`, or `Object.prototype` when that is no object, and returns what `F` returns when that is an object,
otherwise the new object. Every function declaration and function expression has a `prototype` property, an object
whose hidden `constructor` is the function, which is made when it is first used and can't be deleted. Arrows, methods
of object literals and built-in methods have none, and `new` with them throws a TypeError such as
`o.m is not a constructor`. `instanceof` looks for the right operand's `prototype` along the prototype chain of the
left operand, and throws Node's TypeErrors for a right operand that is no object, not callable or has a `prototype`
that is no object. `Function.prototype` has `call`, `apply` and `bind`: `apply` takes the elements of an array or an
array-like object, `bind` makes a function named `bound <name>` that also works with `new`. `console.log` prints an
object made by `new F()` as `F { ... }`.

`this` still differs from Node in a few places. In sloppy code a plain call passes an empty object instead of the
global object, because hypajs has no global object yet, and a string, number or boolean stays a primitive where Node
makes a wrapper object, so `typeof this` is `'number'` in `f.call(1)`. `console.log` names an object that inherits
from an error prototype after the error, such as `TypeError { a: 1 }` where Node prints `[TypeError] { a: 1 }`, and an
object whose prototype chain ends in `null` without a named constructor as `Object <...>` where Node names the
constructor that made it. `new.target`, `super`, getters, setters and classes are not supported.

An object has a prototype and its own properties in a dictionary that keeps their order: keys that are array indices
(`0` to `4294967294`) come first and ascending, all other keys in the order they were added. A property read that
misses an object continues along its prototype chain and ends as `undefined`. Object literals get `Object.prototype`
as their prototype, or the value of `__proto__: value` when it is an object or `null`, and `__proto__` reads and
writes the prototype of an object as in Node. Functions have properties too and inherit from an empty
`Function.prototype`. Writing a property of a string, number or boolean has no effect, as in sloppy mode.
`console.log` prints objects like Node: two levels deep, on one line when they fit into 80 columns, and with `<ref *1>`
and `[Circular *1]` for an object that contains itself. Object memory is never freed yet.

Objects still differ from Node in a few places. `Object.prototype` has none of its built-in methods yet, so
`'toString' in {}` is `false`. An object converts to a primitive as `[object Object]`: its own `valueOf` and
`toString` are not called, and an object whose prototype chain does not reach `Object.prototype` converts the same
way where Node throws a TypeError. Strings, numbers and booleans have no prototypes of their own yet, so their
`__proto__` is `Object.prototype`, and `Function.prototype` prints as `{}`. A function's `length` and `name` can't be
deleted.

An array keeps its elements apart from its other properties: up to 1024 elements past its end in one block, in
which a missing element is a hole, and elements further out one by one, so `a[4294967294] = 1` stores one element.
Writing an index at or past the end makes the array longer, setting `length` removes the elements from the new
length on or adds holes, and `delete` leaves a hole. Every array inherits from `Array.prototype`, an array with the
methods `push` and `pop`. A hole reads through the prototype chain. `for`-`of` steps through an array, reading its
`length` before each step, or through the code points of a string. Arrays convert to a string by joining their
elements with `,`, so `[1, [2, 3]] + ''` is `1,2,3`. `console.log` prints arrays like Node: up to 100 elements with
`<n empty items>` for holes, then the other properties, and with more than six entries in aligned columns. `%o` also
prints `[length]`. Array memory is never freed yet.

Arrays still differ from Node in a few places. `Array.prototype` has only `push` and `pop`, and there is no `Array`
global. An array converts to a string without calling its own `join` or `toString`. Calling `push` or `pop` on a
string, number or boolean changes a new empty object instead of the value's wrapper object. `for`-`of` doesn't call
`Symbol.iterator`: it iterates strings and objects whose prototype chain reaches `Array.prototype`.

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
compile. They are rejected by name, also where the program declares its own `eval` or `Function`. Lowering, which
`build` and `dump-hir` run, also rejects every other use of the global `eval` and `Function` with the same reason,
such as `(0, eval)(s)`, `var e = eval`, `eval = 1`, `Function(s)` and `Function.prototype.constructor`.
`x instanceof Function` and other uses of `Function.prototype` run no code from a string and are errors only until
hypajs has `Function`.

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

`(array 1 hole 2)` makes an array from a literal, with `hole` for each elision. `(call-method o k args...)` reads
the property `k` of `o` and calls it with `o` as `this`. A `for`-`of` loop stores `(iterate value)` in a `temp` slot
and prints as a loop `while (iterator-step $n)` whose body first stores `(iterator-value $n)` in its variable. A
`for`-`in` loop prints the same way with `(enumerate-keys value)`, which lists the keys the loop visits.

A `switch` prints as a labeled `block #n` that `break #n` leaves. It stores the discriminant in a `temp` slot, then an
`if` chain of `(strict-eq ...)` tests stores the index of the selected case in a second `temp`: the first case whose
test matches, else the `default` case, else one past the last case. Each case follows as `if (le $selected i)` with
its statements, so the selected case and every later one run until a `break`. The `let` and `const` of a `switch` are
`captured` slots with a `cell` at its start, so each entry starts them uninitialized, and a read that may follow a
jump over their `init` prints as `load-checked`.

`(object ("a" 1) (__proto__ p))` makes an object from a literal, with one entry per property in source order;
`(named k f)` is an entry whose anonymous function is named after its computed key when the object is made.
`(get o k)`, `(set o k v)` and `(delete o k)` read, write and delete a property, `(in k o)` is the `in` operator and
`object-prototype` is `Object.prototype`. A compound assignment or update of a property stores the object and the key
in `temp` slots, so each is evaluated once.

`throw <expr>` throws a value. `try` prints its body, then `catch` and `finally` with theirs; a `catch (e)` body starts
with `init $n:e caught`, which stores the caught exception. `(undeclared x)` reads a name that no scope declares and
throws a ReferenceError, and `Error`, `TypeError`, `RangeError` and `ReferenceError` are the error constructors.

`(new f args...)` constructs, and `(instanceof v f)` is the `instanceof` operator. `this` is the `this` of the call of
the function it is in, and `module-this` the `this` of the top level. A function that is no arrow and contains an
arrow that uses `this` stores its `this` in a `captured` slot named `this`, which the arrow captures. A function
prints `arrow` or `method` after its name when it is one, and `strict` when it is strict code.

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
`%=`, `**=`, `&=`, `|=`, `^=`, `<<=`, `>>=`, `>>>=`, `&&=`, `||=`, `??=`, `++`, `--`, the unary operators `-`, `+`, `!`,
`~`, `typeof` and `void`, the operators `+ - * / % **`, `& | ^ << >> >>>`, `== != === !== < <= > >=`, `in`,
`instanceof`, the comma operator, object literals with `key: value`, shorthand, string, number and computed keys,
methods and `__proto__: value`, reading, assigning, updating and deleting properties with `.name` and `[key]`,
`Object.prototype`, array literals with holes, `for`-`of` and `for`-`in` with a declaration, a variable or a property as
their target, `switch` with `default` in any position, function declarations, function expressions, arrow functions,
`return`, `this`, calls to functions, method calls, `new`, calls to `console.log`, `throw`, `try`/`catch`/`finally` and
the four error constructors. A call with fewer arguments than parameters passes `undefined` for the rest; extra
arguments are evaluated and ignored. A function can use the variables of every enclosing function and block, and of the
program's top level. Function declarations inside a block, `arguments`, `new.target`, `super`, default and rest
parameters, generators and async functions are errors, and so are getters, setters, spread and a second
`__proto__: value` in object literals, spread in array literals and calls, destructuring, `for await`, an initializer in
a `for`-`in` head, calls of `console` methods other than `log`, `delete` of a variable, any other use of `Object`,
destructuring in `catch`, a `var` with the name of its `catch` parameter and assigning to an undeclared variable.
Reading an undeclared variable throws a ReferenceError when it runs, and `typeof` of one is `"undefined"`; reading a
global of Node that hypajs does not have yet, such as `Math`, `parseInt` or `require`, is an error at build time. An
anonymous function, arrow or method under a computed key takes the key as its name. A string's `length` and indices
count UTF-16 code units, and a function's `length` and `name` are its parameter count and name; every other property of
a string, number or boolean comes from `Object.prototype`. Assigning to a `const`, declaring a `let` or `const` name
twice in one scope or also with `var`, and declaring `undefined`, `NaN` or `Infinity` with `var` or at the top level are
errors. An assignment to a `const` is an error even where it never runs, such as in an `if` branch that is not taken,
while Node throws a TypeError only when it runs. Every other construct is an error that names it.

## Layout

| Crate | Role |
|---|---|
| `crates/hypajs` | Command-line driver |
| `crates/parser` | Parses JavaScript and TypeScript |
| `crates/hir` | High-level intermediate representation |
| `crates/mir` | Typed SSA intermediate representation |
| `crates/codegen` | Native code generation |
| `crates/runtime` | Runtime library linked into compiled binaries |
| `crates/test262` | test262 runner behind `cargo test262` |

## License

hypajs is licensed under the [MIT License](LICENSE).
