outer: for (let a = 0; a < 3; a++) {
  for (let b = 0; b < 3; b++) {
    if (b === 2) continue outer;
    if (a === 2) break outer;
    console.log(a, b);
  }
  console.log("not reached");
}

let n = 0;
loop: while (n < 10) {
  n++;
  inner: do {
    if (n === 2) continue loop;
    if (n === 4) break loop;
    if (n === 3) break inner;
    console.log("inner", n);
  } while (false);
  console.log("outer", n);
}

block: {
  console.log("in the block");
  if (n) break block;
  console.log("skipped");
}

first: second: for (let i = 0; i < 5; i++) {
  if (i === 1) continue first;
  if (i === 3) break second;
  console.log("two labels", i);
}

skip: if (n) {
  console.log("labeled if");
  break skip;
}

stop: console.log("labeled expression");
