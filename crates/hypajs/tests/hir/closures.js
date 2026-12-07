function makeCounter(step) {
  let count = 0;
  let calls = 0;
  calls++;
  return function () {
    count += step;
    return count;
  };
}

function adder(a) {
  return (b) => () => a + b;
}

for (let i = 0; i < 2; i++) {
  let unused = i;
  (() => i);
}
