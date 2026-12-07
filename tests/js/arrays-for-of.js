const a = [1, "two", [3], { four: 4 }];
for (const x of a) {
  console.log(x);
}

for (let x of [1, , 3]) {
  console.log(x, typeof x);
}

const closures = [];
for (const x of [10, 20, 30]) {
  closures.push(() => x);
}
console.log(closures[0](), closures[1](), closures[2]());

const lets = [];
for (let x of [1, 2]) {
  x = x * 10;
  lets.push(() => x);
}
console.log(lets[0](), lets[1]());

var last;
for (var v of [5, 6, 7]) {
  last = v;
}
console.log(v, last);

let w;
for (w of ["p", "q"]);
console.log(w);

const target = {};
for (target.value of [1, 2, 3]);
console.log(target);

const growing = [1, 2];
let steps = 0;
for (const x of growing) {
  if (growing.length < 5) {
    growing.push(x * 10);
  }
  steps++;
}
console.log(growing, steps);

const shrinking = [1, 2, 3, 4];
for (const x of shrinking) {
  console.log("saw", x);
  shrinking.pop();
}

outer: for (const row of [[1, 2], [3, 4], [5, 6]]) {
  for (const cell of row) {
    if (cell === 2) continue outer;
    if (cell === 5) break outer;
    console.log("cell", cell);
  }
}

let total = 0;
for (const x of [1, 2, 3, 4, 5, 6]) {
  if (x % 2 === 0) continue;
  if (x > 4) break;
  total += x;
}
console.log(total);

for (const c of "héllo") {
  console.log(c);
}
for (const c of "a\u{1F600}b") {
  console.log(c, c.length);
}

for (const x of []) {
  console.log("never");
}

const inherits = { __proto__: [7, 8] };
for (const x of inherits) {
  console.log("inherited", x);
}

function sum(values) {
  let result = 0;
  for (const value of values) {
    result += value;
  }
  return result;
}
console.log(sum([1, 2, 3]), sum([]));

for (const x of [1, 2]) {
  let x2 = x * 2;
  {
    const x = x2 + 1;
    console.log(x);
  }
}
