function outer(a) {
  function countdown(n) {
    return n > 0 ? countdown(n - 1) : a;
  }
  return () => () => countdown(3);
}
console.log(outer("done")()());

const named = function self(depth) {
  const again = () => (depth > 0 ? self(depth - 1) : "bottom");
  return again();
};
console.log(named(2));

function levels() {
  let x = 1;
  return function () {
    return function () {
      x = x * 10;
      return x;
    };
  };
}
const deep = levels()();
console.log(deep(), deep());

function param(p) {
  const set = (value) => {
    p = value;
  };
  set(p + 1);
  return p;
}
console.log(param(41));

function sharedCell() {
  let value = "before";
  const get = () => value;
  value = "after";
  return get();
}
console.log(sharedCell());

function block() {
  let result;
  {
    const inside = "inside";
    result = () => inside;
  }
  return result();
}
console.log(block());

function missingArgument(a, b) {
  return () => a + b;
}
console.log(missingArgument(1)());

function hoisted() {
  const early = () => later();
  function later() {
    return "hoisted";
  }
  return early();
}
console.log(hoisted());

function varBeforeAssignment() {
  const read = () => value;
  const first = read();
  var value = 1;
  return first + " " + read();
}
console.log(varBeforeAssignment());
console.log(typeof outer("x"), outer("x").length);
