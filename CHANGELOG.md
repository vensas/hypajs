# Changelog

## Unreleased

- License the project under the MIT License.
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
- Add `hypajs build <file> -o <out>`, which compiles the HIR to LLVM IR and links it with the runtime into a native
  executable through `clang` from LLVM 22. Every value is boxed and every operation is a runtime call. `typeof` is a
  build error until strings exist.
- Add `console.log` to the runtime for undefined, null, booleans and numbers, with Node's number formatting.
- CI installs LLVM 22 on Linux and macOS.
- Add the differential test suite: `cargo test` runs every program in `tests/js/` with Node and as a hypajs binary
  and fails with a line diff when stdout or the exit code differ, or with the compiler's error when the build fails.
  The end-to-end programs moved there from `crates/hypajs/tests/build/`, without their recorded output.
- Pin Node 26.14.0 in `.node-version`; CI installs it on Linux and macOS.
- Add strings: string and template literals, concatenation with `+`, `length` and index access in UTF-16 code units,
  string comparison, ToString and ToNumber. The runtime stores a string as Latin-1 when it fits and as UTF-16
  otherwise, behind its own NaN-box tag. `typeof` now builds, and `console.log` follows Node's format specifiers.
- Add control flow: `if`/`else`, `while`, `do`-`while`, `for`, `break` and `continue` with and without labels,
  labeled statements, block statements, the conditional operator and the short-circuiting `&&`, `||` and `??`, which
  return an operand. `let` and `const` are block scoped, a `let` in a loop body is fresh in every iteration, and `var`
  is hoisted out of blocks and loops.
- Add functions: function declarations, which are hoisted, function expressions, arrow functions, `return` and calls,
  including recursion. Functions are heap objects; missing arguments are `undefined`, extra arguments are ignored,
  `typeof` gives `function` and calling a value that is not a function is an uncaught TypeError. A function can use
  the program's top-level variables; using a variable of an enclosing function or block is a build error until
  closures exist. Heap values in the runtime now point at an object header that names their kind.
- Add closures: a function can read and write the variables of every enclosing function and block. Only captured
  variables move to the heap, each into its own cell, and a function object holds the cells it uses. Each block entry
  and each loop iteration gets fresh captured `let` and `const` variables, and `for (let ...)` copies its header
  variables into every iteration, while a `var` stays one variable. A nested function can call itself by its own name.
  `dump-hir` marks captured slots and prints `cell`, `captures` and `fresh`.
- Add objects: object literals with `__proto__`, reading, writing, updating and deleting properties by name and by
  computed key, `in` and `Object.prototype`. The runtime keeps an object's properties in an insertion-ordered
  dictionary with array-index keys first, follows the prototype chain, and gives functions properties too.
  `console.log` prints objects like Node, also with `%s`, `%j`, `%o` and `%O`. Writing or deleting a property of
  `undefined` or `null` and `in` on a primitive throw an uncaught TypeError. An anonymous function under a computed
  key is named after the key, and a second `__proto__: value` in a literal is an error. An object converts to a
  primitive as `[object Object]`, and `Object.prototype` has no built-in methods yet.
- Add arrays: array literals with holes, index reads and writes with any key, `length` that truncates or extends,
  `delete` that leaves a hole, `push`, `pop` and `for`-`of` over arrays and strings with a fresh `let` or `const` per
  iteration. Method calls `o.f(...)` now build and pass `o` as `this`, which compiled functions ignore until `this`
  exists. `console.log` prints arrays like Node, with empty items, extra properties, columns for more than six
  entries and at most 100 elements. An array converts to a string by joining its elements with `,`. An invalid
  `length` and `for`-`of` over a value that is not iterable throw an uncaught RangeError or TypeError.
- Add exceptions: `throw`, `try`/`catch`/`finally` and the `Error`, `TypeError`, `RangeError` and `ReferenceError`
  constructors, also with `new`. Runtime errors are now error objects that `catch` receives instead of ending the
  program at once; an uncaught exception still prints `Uncaught` and the error on stderr and exits 1. Exceptions use
  an error flag: a call that throws returns a marker value that its caller checks. Reading an undeclared variable
  throws a ReferenceError at run time instead of failing the build, unless it names a Node global that hypajs does not
  have yet. `console.log` prints an error as `[TypeError: message]`.
- Add `this`, methods and `new`: `this` is the object of a method call and `undefined` in a plain call in strict
  code, arrows use the `this` of the function around them, and top-level `this` is an empty object like Node's
  `module.exports`. Object literals take methods. `new` works with every function declaration and expression, which
  now have a `prototype` property, and with bound functions; arrows, methods and built-in methods throw
  `... is not a constructor`. `instanceof` follows the prototype chain, `Function.prototype` has `call`, `apply` and
  `bind`, and `console.log` prints an object made by `new F()` as `F { ... }`. Sloppy code gets an empty object
  instead of the global object for a plain call and keeps a primitive `this` unwrapped.
- CI checks pull requests on Linux only and checks pushes to `main` and manual runs on Linux and macOS. Each
  check times out after 30 minutes.
- Add `cargo test262`, which runs `test/language` of test262 at the commit in `tests/test262/revision` with hypajs
  and compares the result with the pass list in `tests/test262/passing`. It prints the number of passed, failed and
  skipped tests, fails when a listed test fails, lists unlisted passes, and rewrites the list with `--update`. Tests
  whose flags or features are out of scope are skipped. `tests/test262/harness/assert.js` replaces test262's until
  hypajs compiles it. CI runs it on Linux in its own job.
- Add the exponent, bitwise and shift operators `**`, `&`, `|`, `^`, `~`, `<<`, `>>`, `>>>`, their compound
  assignments and the logical assignments `&&=`, `||=`, `??=`. The bitwise and shift operators convert with ToInt32
  and ToUint32, and `**` gives NaN for `1 ** NaN` and `(-1) ** Infinity` like Node. A logical assignment evaluates
  its right side and writes the target only when the target's value does not decide the result; a property's object
  and key are evaluated once. A logical assignment to a `const` is a build error, like every other assignment to one.
- Add `switch` and `for`-`in`. `switch` compares with strict equality, falls through, takes `default` in any position
  and leaves with `break`; its cases share one block scope, and a `let` or `const` that a jump to a later case
  skips throws a ReferenceError when used. `for`-`in` visits the enumerable string keys of an object and its
  prototypes in Node's order, skips keys deleted before it reaches them and shadowed ones, visits the indices of a
  string and nothing for `undefined`, `null`, numbers and booleans. It takes `var`, `let`, `const` and assignment
  targets; an initializer in its head is a build error.
- Reject every use of the global `eval` and `Function` at build time with the reason of `new Function`, such as
  `(0, eval)(s)`, `var e = eval` and `Function(s)`, instead of reporting them as not supported yet.
  `x instanceof Function` and `Function.prototype` stay not supported yet. A local `eval` or `Function` and properties
  with these names still build.
