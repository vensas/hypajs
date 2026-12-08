let calls = 0;
function count(value) {
  calls++;
  return value;
}

let a = null;
a ??= count(1);
a ??= count(2);
console.log(a, calls);
let b = 0;
b ||= count("x");
b ||= count("y");
console.log(b, calls);
let c = 1;
c &&= count(0);
c &&= count(5);
console.log(c, calls);
let u;
console.log((u ||= 4), (u &&= u + 1), (u ??= 9), u);

let named;
named ||= function () {};
named ??= () => {};
const arrow = (named &&= () => 1);
console.log(named.name, arrow.name);

let topLevel = undefined;
function set() {
  topLevel ??= "set";
  return topLevel;
}
console.log(set(), topLevel);

function frame() {
  let local = null;
  local ??= count(1);
  local ||= count(2);
  local &&= local + 1;
  let captured = 0;
  const step = () => {
    captured ||= count("first");
    captured &&= captured + "!";
    captured ??= count("never");
    return captured;
  };
  return [local, step(), step(), captured, calls];
}
console.log(frame());

const o = { x: 0, y: "keep", z: undefined };
o.x ||= count(10);
o.y ||= count("lost");
o.z ??= count("z");
o.w &&= count("never");
console.log(o, "w" in o, calls);
const keyed = {};
count(keyed)[count("k")] ??= count(1);
count(keyed)[count("k")] ??= count(2);
console.log(keyed, calls);
const arr = [null, 0, 2];
let i = 0;
arr[i++] ??= "a";
arr[i++] ||= "b";
arr[i++] &&= "c";
console.log(arr, i);
