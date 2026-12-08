let calls = 0;
function count(value) {
  calls++;
  return value;
}

let a = 6;
a &= 3;
console.log(a);
a |= 8;
console.log(a);
a ^= 5;
console.log(a);
a <<= 2;
console.log(a);
a >>= 1;
console.log(a);
a = -8;
a >>>= 28;
console.log(a);
a **= 2;
console.log(a);

let topLevel = 5;
function bump() {
  topLevel <<= 1;
  topLevel ^= 1;
  return topLevel;
}
console.log(bump(), bump(), topLevel);

function frame() {
  let local = 3;
  local <<= 3;
  local **= 2;
  local >>>= 1;
  let captured = 7;
  const step = () => {
    captured **= 2;
    captured |= 2;
    captured >>= 1;
    return captured;
  };
  return [local, step(), step(), captured];
}
console.log(frame());

const o = { n: 3, k: 1 };
o.n **= 3;
o.n |= 0x100;
console.log(o.n);
count(o)[count("k")] <<= count(4);
console.log(o.k, calls);
o["n"] >>>= 4;
o.n &= 0xf;
o.n >>= 1;
console.log(o);
const list = [1, 2, 3];
let i = 0;
list[i++] ^= 7;
console.log(list, i);
