function name(n) {
  switch (n) {
    case 1:
      return "one";
    case 2:
    case 3:
      return "two or three";
    default:
      return "many";
    case 0:
      return "zero";
  }
}
console.log(name(0), name(1), name(2), name(3), name(9), name("1"));

function fall(n) {
  const seen = [];
  switch (n) {
    default:
      seen.push("default");
    case "a":
      seen.push("a");
    case "b":
      seen.push("b");
      break;
    case "c":
      seen.push("c");
  }
  return seen;
}
console.log(fall("a"), fall("b"), fall("c"), fall("z"));

let calls = [];
function test(value) {
  calls.push(value);
  return value;
}
switch (test(2)) {
  case test(1):
    console.log("no");
  case test(2):
    console.log("matched 2");
  case test(3):
    console.log("fell into 3");
}
console.log(calls);

switch (NaN) {
  case NaN:
    console.log("NaN matched");
    break;
  default:
    console.log("NaN never matches");
}
switch (0) {
  case -0:
    console.log("-0 matches 0");
}
switch (null) {
  case undefined:
    console.log("loose");
    break;
  case null:
    console.log("strict null");
}
switch (1) {
}
switch (5) {
  case 1:
    console.log("no default, no match");
}

outer: for (let i = 0; i < 4; i++) {
  switch (i) {
    case 0:
      continue;
    case 1:
      console.log("one");
      break;
    case 2:
      break outer;
  }
  console.log("after switch", i);
}

label: switch (1) {
  case 1:
    for (;;) {
      break label;
    }
}
console.log("left the labeled switch");

for (let round = 0; round < 2; round++) {
  switch (round) {
    case 0:
      let x = "zero";
      console.log(x);
    case 1:
      try {
        console.log(x);
      } catch (error) {
        console.log("tdz", error instanceof ReferenceError);
      }
  }
}

const fns = [];
for (let i = 0; i < 3; i++) {
  switch (i) {
    default:
      let captured = i * 10;
      fns.push(() => captured);
  }
}
const results = [];
for (const f of fns) results.push(f());
console.log(results);

switch (2) {
  case 1:
    var hoisted = "set";
}
console.log(hoisted);

for (let round = 0; round < 2; round++) {
  switch (round) {
    case 0:
      const fixed = "const";
      console.log(fixed);
      break;
    case 1:
      try {
        console.log(fixed);
      } catch (error) {
        console.log("const tdz", error instanceof ReferenceError);
      }
  }
}

try {
  switch (1) {
    case early:
      console.log("never");
    default:
      let early = 2;
  }
} catch (error) {
  console.log("case test tdz", error instanceof ReferenceError);
}
