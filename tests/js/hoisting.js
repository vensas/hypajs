console.log(typeof later, later(2));

function later(x) {
  return x * 10;
}

function outer() {
  const value = inner(1);
  return value + inner(2);

  function inner(y) {
    return y + 100;
  }
}
console.log(outer());

var replaced = 1;
function replaced() {}
console.log(replaced);

function twice() {
  return 1;
}
console.log(twice());
function twice() {
  return 2;
}

var fromVar;
console.log(typeof fromVar);
fromVar = function () {
  return "assigned";
};
console.log(fromVar());
