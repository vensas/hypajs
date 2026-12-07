function apply(f, value) {
  return f(value);
}
const double = (x) => x * 2;
const square = function (x) {
  return x * x;
};
console.log(apply(double, 4), apply(square, 5));

function pick(name) {
  if (name === "double") {
    return double;
  }
  return function () {
    return "fallback";
  };
}
console.log(pick("double")(21), pick("other")());

const factorial = function fact(n) {
  return n <= 1 ? 1 : n * fact(n - 1);
};
console.log(factorial(10));

const noReturn = () => {
  const unused = 1;
};
console.log(noReturn());

function early(n) {
  for (let i = 0; ; i++) {
    if (i === n) {
      return i * 100;
    }
  }
}
console.log(early(3));

console.log(double, square, factorial, apply, function () {}, () => 1);
console.log(apply.length, double["name"], factorial["name"], (() => 1)["name"]);
console.log(`${double}`);
console.log("%s|%j", double, apply);
console.log(double === double, double === square, double == double);
console.log(double == `${double}`, double < "z", double > 1, "x" == double);
console.log(double.name, square.name, apply.name.length);

function make() {
  return () => 1;
}
console.log(make() === make());

let reassigned = double;
reassigned = square;
console.log(reassigned(3));

const nested = () => () => () => "deep";
console.log(nested()()());
