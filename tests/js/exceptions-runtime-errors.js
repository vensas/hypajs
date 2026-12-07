function report(e) {
  console.log(typeof e, e.name, e.message);
}

try {
  const x = 1;
  x();
} catch (e) {
  report(e);
}

function callsNonFunction(o) {
  return o.missing(1);
}
try {
  callsNonFunction({});
} catch (e) {
  report(e);
}

try {
  let u;
  u.length;
} catch (e) {
  report(e);
}

try {
  null.x = 1;
} catch (e) {
  report(e);
}

try {
  "k" in 1;
} catch (e) {
  report(e);
}

try {
  const a = [];
  a.length = -1;
} catch (e) {
  report(e);
}

try {
  for (const v of 1) {
  }
} catch (e) {
  report(e);
}

try {
  early;
  let early = 1;
} catch (e) {
  report(e);
}

function usesLater() {
  return later;
}
try {
  usesLater();
} catch (e) {
  report(e);
}
let later = "set";
console.log(usesLater());

const made = [new Error("plain"), new TypeError("typed"), RangeError("ranged"), new ReferenceError()];
for (const e of made) {
  report(e);
}
console.log(Error.name, TypeError.name, Error.length, typeof RangeError);
console.log(new Error(undefined).message === "", new Error(42).message);

try {
  throw new RangeError("custom");
} catch (e) {
  report(e);
}

const e = new TypeError("changed");
e.message = "changed again";
e.name = "Renamed";
console.log(e.name, e.message);

try {
  [].push.call;
  const o = { f: 1 };
  o.f();
} catch (e) {
  report(e);
}
