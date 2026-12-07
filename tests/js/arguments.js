function three(a, b, c) {
  console.log(a, b, c);
  return c;
}

three();
three(1);
three(1, 2);
three(1, 2, 3);
three(1, 2, 3, 4, 5);
console.log(three(1, 2) === undefined);

let counter = 0;
function next() {
  counter++;
  return counter;
}
three(next(), next(), next(), next(), next());
console.log(counter);

function none() {
  return "none";
}
console.log(none(next(), next()), counter);

function same(a, a) {
  return a;
}
console.log(same(1, 2), same(1));

function shadowed(x) {
  var x;
  return x;
}
console.log(shadowed(7));

const order = (label) => {
  console.log(label);
  return label;
};
function pair(first, second) {
  return first + second;
}
console.log(pair(order("a"), order("b")));
