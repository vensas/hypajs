let l0, l1, l2;
for (let i = 0; i < 3; i++) {
  const f = () => i;
  if (i === 0) l0 = f;
  if (i === 1) l1 = f;
  if (i === 2) l2 = f;
}
console.log("let", l0(), l1(), l2());

var v0, v1, v2;
for (var k = 0; k < 3; k++) {
  const f = () => k;
  if (k === 0) v0 = f;
  if (k === 1) v1 = f;
  if (k === 2) v2 = f;
}
console.log("var", v0(), v1(), v2());

function inFunction() {
  let a, b;
  for (let i = 0; i < 2; i++) {
    if (i === 0) a = () => i;
    else b = () => i;
  }
  let c, d;
  for (var j = 0; j < 2; j++) {
    if (j === 0) c = () => j;
    else d = () => j;
  }
  console.log("function let", a(), b(), "function var", c(), d());
}
inFunction();

let increment, read;
for (let n = 0; n < 1; n++) {
  increment = () => n++;
  read = () => n;
}
increment();
console.log("write in iteration", read());

let early, late;
for (let m = 0, get = () => m; m < 2; m++) {
  if (m === 0) early = get;
  late = () => m;
}
console.log("header closure", early(), late());

let bodies = 0;
let w0, w1;
while (bodies < 2) {
  let copy = bodies;
  if (bodies === 0) w0 = () => copy;
  else w1 = () => copy;
  bodies++;
}
console.log("while body", w0(), w1());

let c0, c1;
for (let s = 0; s < 2; s++) {
  if (s === 0) {
    c0 = () => s;
    continue;
  }
  c1 = () => s;
}
console.log("continue", c0(), c1());

let k0, k1;
for (const t = 5; ; ) {
  k0 = () => t;
  break;
}
for (let u = 0; u < 2; u++) {
  const fixed = u * 2;
  if (u === 1) k1 = () => fixed + u;
}
console.log("const", k0(), k1());
