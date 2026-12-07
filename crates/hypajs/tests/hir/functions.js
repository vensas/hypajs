console.log(fib(10));

function fib(n) {
  return n < 2 ? n : fib(n - 1) + fib(n - 2);
}

const square = (x) => x * x;
let counter = 0;
const count = function tick() {
  counter++;
  return tick;
};
count()();
square(2, 3);
