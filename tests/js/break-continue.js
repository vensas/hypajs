for (let i = 0; i < 10; i++) {
  if (i === 2) continue;
  if (i === 5) break;
  console.log("for", i);
}

let n = 0;
while (true) {
  n++;
  if (n % 2) continue;
  if (n > 6) break;
  console.log("while", n);
}

let d = 0;
do {
  d++;
  if (d === 2) continue;
  console.log("do", d);
} while (d < 4);

for (let a = 0; a < 3; a++) {
  for (let b = 0; b < 3; b++) {
    if (b === 1) continue;
    if (a === 1) break;
    console.log(a, b);
  }
}

let updates = 0;
for (let k = 0; k < 3; k++, updates++) {
  continue;
}
console.log("updates", updates);
