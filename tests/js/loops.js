let i = 0;
while (i < 3) {
  console.log("while", i);
  i++;
}
while (false) console.log("never");

let j = 10;
do {
  console.log("do", j);
  j++;
} while (j < 3);
do j--; while (j > 7);
console.log(j);

for (let k = 0; k < 3; k++) console.log("for", k);
for (var v = 5; v > 0; v -= 2) console.log("var", v);
console.log(v);
let m;
for (m = 1; m < 100; m *= 3);
console.log(m);
for (const label = "once"; ; ) {
  console.log(label);
  break;
}
let count = 0;
for (;;) {
  if (++count === 4) break;
}
console.log(count);

let total = 0;
for (let a = 1; a <= 3; a++) {
  for (let b = 1; b <= a; b++) {
    total += a * b;
  }
}
console.log(total);

let s = "";
for (let c = 0; c < 4; c++) s += c;
console.log(s, s.length);
