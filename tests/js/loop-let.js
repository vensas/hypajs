for (let i = 0; i < 3; i++) {
  let fresh;
  console.log("iteration", i, fresh);
  fresh = i;
  let counted = 0;
  counted++;
  console.log(counted, fresh);
}

let n = 0;
while (n < 3) {
  n++;
  let x;
  const y = n * 2;
  console.log(x, y);
  x = "set";
}

do {
  let z;
  console.log(z);
  z = 1;
  n--;
} while (n > 1);
