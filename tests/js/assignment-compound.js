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

let captured = 5;
function bump() {
  captured <<= 1;
  captured ^= 1;
  return captured;
}
console.log(bump(), bump(), captured);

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
