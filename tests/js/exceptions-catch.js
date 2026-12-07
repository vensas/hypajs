function fail(value) {
  throw value;
}

function middle(value) {
  console.log("middle before");
  fail(value);
  console.log("middle after");
}

try {
  middle("deep");
} catch (e) {
  console.log("caught", e);
}

try {
  try {
    fail(1);
  } catch (inner) {
    console.log("inner", inner);
    throw inner + 1;
  }
} catch (outer) {
  console.log("outer", outer);
}

try {
  fail({ code: 7 });
} catch {
  console.log("caught without a binding");
}

for (const value of [0, null, undefined, false, "", [1, 2]]) {
  try {
    throw value;
  } catch (e) {
    console.log(typeof e, e);
  }
}

function recover() {
  try {
    fail("lost");
    return "not reached";
  } catch (e) {
    return "recovered " + e;
  }
}
console.log(recover());

let e = "outer e";
try {
  throw "inner e";
} catch (e) {
  e = e + "!";
  console.log(e);
}
console.log(e);

const handlers = [];
for (let i = 0; i < 3; i++) {
  try {
    throw i * 10;
  } catch (caught) {
    handlers.push(() => caught);
  }
}
console.log(handlers[0](), handlers[1](), handlers[2]());

function rethrow() {
  try {
    fail("again");
  } catch (e) {
    throw e;
  }
}
try {
  rethrow();
} catch (e) {
  console.log("rethrown", e);
}

try {
  var hoisted = "set in try";
} catch {}
console.log(hoisted);
