function normal() {
  try {
    console.log("normal body");
  } finally {
    console.log("normal finally");
  }
  console.log("after normal");
}
normal();

try {
  try {
    throw "thrown";
  } finally {
    console.log("finally on throw");
  }
} catch (e) {
  console.log("caught after finally", e);
}

function returns() {
  try {
    return "returned";
  } finally {
    console.log("finally on return");
  }
}
console.log(returns());

for (let i = 0; i < 3; i++) {
  try {
    if (i === 1) break;
    console.log("loop", i);
  } finally {
    console.log("finally on break or end", i);
  }
}

for (let i = 0; i < 3; i++) {
  try {
    if (i === 1) continue;
    console.log("loop", i);
  } finally {
    console.log("finally on continue or end", i);
  }
}

function overrides() {
  try {
    return 1;
  } finally {
    return 2;
  }
}
console.log(overrides());

function swallows() {
  try {
    throw "swallowed";
  } finally {
    return "finally won";
  }
}
console.log(swallows());

function nested() {
  try {
    try {
      return "inner";
    } finally {
      console.log("inner finally");
    }
  } finally {
    console.log("outer finally");
  }
}
console.log(nested());

outer: for (const a of [1, 2]) {
  for (const b of [1, 2]) {
    try {
      try {
        if (b === 2) continue outer;
        console.log("pair", a, b);
      } finally {
        console.log("inner", a, b);
      }
    } finally {
      console.log("outer", a, b);
    }
  }
}

block: {
  try {
    break block;
  } finally {
    console.log("finally on labeled break");
  }
}

function catchThenFinally(value) {
  try {
    if (value) throw value;
    return "no throw";
  } catch (e) {
    return "caught " + e;
  } finally {
    console.log("finally after", value);
  }
}
console.log(catchThenFinally(0));
console.log(catchThenFinally("x"));

try {
  try {
    throw "first";
  } catch (e) {
    throw "from catch " + e;
  } finally {
    console.log("finally after a throw from catch");
  }
} catch (e) {
  console.log(e);
}

try {
  try {
    throw "hidden";
  } finally {
    throw "replaced";
  }
} catch (e) {
  console.log(e);
}

let count = 0;
while (true) {
  try {
    count++;
    if (count < 3) continue;
    break;
  } finally {
    console.log("while finally", count);
  }
}

function returnValueIsKept() {
  let x = 1;
  try {
    return x;
  } finally {
    x = 2;
  }
}
console.log(returnValueIsKept());
