const o = { a: {} };
for (const x of [1]) {
  console.log(x);
}
for (const x of o.a) {
  console.log(x);
}
console.log("not reached");
