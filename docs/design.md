# hypajs design

hypajs is an ahead-of-time compiler that turns JavaScript and TypeScript into native binaries. Its goals are low
memory use and high execution speed.

## Assumptions

- **Closed world.** All source is known at build time.
- **Full ECMAScript semantics**, except `eval`, `new Function` and `with`, which are compile errors.
- **Targets:** native server and CLI binaries on Linux and macOS (x86-64, arm64).

## Core idea

An AOT compiler has no runtime type feedback. Speed comes from three substitutes for a JIT:

1. **Whole-program type and shape inference** proves types statically where it can.
2. **Guarded fast paths with inline slow paths** speculate where proof fails. There is no deoptimisation; the slow
   path is an outlined cold call.
3. **Optional profile-guided builds** feed type profiles from an instrumented run back into the compiler.

Memory efficiency comes from having no parser, bytecode or JIT in the binary, compact value and object layouts, and
a low-headroom collector.

## Pipeline

```
source (JS/TS) - oxc parser -> AST
  -> module graph (ESM, closed world, tree-shaken)
  -> HIR   desugared, scopes resolved, closures explicit
  -> whole-program analysis: call graph, types, shapes, escape
  -> MIR   typed SSA, explicit guards / box / unbox
  -> optimise: inline, specialise, unbox, eliminate checks
  -> LLVM IR -> LTO with runtime bitcode -> native binary
```

- **Compiler language:** Rust, with arena-allocated IRs.
- **Front end:** oxc. It also strips TypeScript.
- **Back end:** LLVM, for peak code quality and link-time inlining of runtime fast paths.
- **TypeScript annotations:** hints only, always guarded, because they are unsound.

## Runtime representation

| Area | Choice | Why |
|---|---|---|
| Values | 64-bit NaN-boxing; unboxed `i32`/`f64`/`bool` in locals when proven | Doubles never touch the heap; 8 bytes per slot |
| Integers | `i32` fast path with overflow check to `f64`; range analysis removes checks | Most JS numbers are small integers |
| Objects | 8-byte header (32-bit shape id + flags), inline slots, dictionary-mode fallback | Static shapes make property access a fixed-offset load |
| Unproven property access | Data-only inline caches (shape id + offset in a side table) | Monomorphic speed without patching code |
| Arrays | Element kinds: packed `i32`, packed `f64`, packed values, holey | No boxing in numeric arrays |
| Strings | One-byte Latin-1 or UTF-16, ropes for concatenation, interned atoms for keys, short strings inline in the value | Halves string memory for typical text |
| Closures | Flat closures; only captured variables go into an environment | No scope-chain walks |
| Async / generators | Stackless state machines | A frame costs only its live variables |
| Exceptions | Error flag in a register, checked after calls | Smaller than unwind tables, predictable cost |

## Memory management

Sticky Immix: a generational mark-region collector with bump allocation, conservative stack scanning and a precise
heap.

- **Conservative stack:** LLVM keeps values in registers with no stack maps or shadow stack.
- **Mark-region:** allocation is a pointer bump; objects referenced from the stack are pinned.
- **Headroom:** the heap growth factor is tunable down to about 1.2x, at the cost of more frequent collections.
- **Escape analysis:** non-escaping objects are stack-allocated or scalar-replaced.

## Optimisations, in order of payoff

1. Inline the shape check and slot load for property access.
2. Unbox numbers and specialise by element kind.
3. Clone functions per argument-type tuple, with a bound per function to cap code size.
4. Devirtualise and inline using the closed-world call graph.
5. Remove bounds and overflow checks by range analysis.
6. Escape analysis and scalar replacement.
7. Tree-shake the standard library so that only the builtins used are linked.
8. Compile regex literals to native matchers at build time.

## Dynamic features

- **`eval`, `new Function`, `with`:** compile error. An opt-in flag may embed a small interpreter later.
- **Proxies, accessors, prototype mutation:** supported through slow paths.
- **Mutation of builtin prototypes:** if the program does this anywhere, the analysis drops the affected assumptions
  at compile time. No runtime watchpoints are needed.

## Build order

1. **Correctness baseline:** parser, HIR, naive codegen with every value boxed and every operation a runtime call.
   test262 and differential tests against V8 run from this point on.
2. **Runtime core:** collector, shapes, inline caches, strings, arrays.
3. **Analysis and MIR:** type inference, unboxing, specialisation, inlining.
4. **Language completeness:** async, generators, modules, the rest of the standard library.
5. **Profile-guided builds, escape analysis, regex compilation.**
6. **Host APIs:** event loop and a chosen subset of Node compatibility.

## Workspace layout

A Rust workspace with the crates `parser`, `hir`, `mir`, `codegen`, `runtime` and the `hypajs` command-line driver.
