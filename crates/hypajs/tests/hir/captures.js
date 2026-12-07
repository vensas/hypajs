function adder(a) {
  return (b) => a + b;
}
for (let i = 0; i < 2; i++) {
  (function () {
    console.log(i);
  });
}
