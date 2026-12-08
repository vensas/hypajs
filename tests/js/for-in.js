const o = { b: 1, a: 2, 2: "two", 1: "one", c: 3 };
for (const k in o) console.log(k, typeof k, o[k]);

const proto = { inherited: 1, shadowed: "proto" };
const child = { __proto__: proto, own: 2, shadowed: "own" };
const keys = [];
for (const k in child) keys.push(k);
console.log(keys);

const arr = [10, , 30];
arr.extra = "x";
for (const i in arr) console.log(i, arr[i]);

for (const i in "hé!") console.log(i);
for (const k in null) console.log("never", k);
for (const k in undefined) console.log("never", k);
for (const k in 42) console.log("never", k);
for (const k in true) console.log("never", k);

const deleting = { a: 1, b: 2, c: 3 };
for (const k in deleting) {
  console.log("visit", k);
  delete deleting.b;
  deleting.d = 4;
}

const fns = [];
for (let k in { x: 1, y: 2 }) fns.push(() => k);
const results = [];
for (const f of fns) results.push(f());
console.log(results);

var last;
for (var v in { p: 1, q: 2 }) last = v;
console.log(v, last);

const target = {};
for (target.key in { m: 1, n: 2 });
console.log(target.key);

let assigned;
for (assigned in { r: 1 });
console.log(assigned);

function F() {
  this.mine = 1;
}
F.prototype.shared = 2;
const made = new F();
const seen = [];
for (const k in made) seen.push(k);
console.log(seen);

function plain() {}
plain.prop = 1;
for (const k in plain) console.log("function key", k);

outer: for (const a in { one: 1, two: 2 }) {
  for (const b in { x: 1, y: 2 }) {
    if (b === "y") continue outer;
    if (a === "two") break outer;
    console.log(a, b);
  }
}
