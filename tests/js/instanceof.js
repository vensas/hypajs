function Shape() {}
function Circle() {}
Circle.prototype = { __proto__: Shape.prototype };
const circle = new Circle();
console.log(circle instanceof Circle, circle instanceof Shape, new Shape() instanceof Circle);
console.log({} instanceof Shape, [] instanceof Shape, 1 instanceof Shape, 'text' instanceof Shape);
console.log(Shape instanceof Shape, null instanceof Shape, undefined instanceof Shape);

const BoundCircle = Circle.bind(null);
console.log(circle instanceof BoundCircle, new BoundCircle() instanceof Circle);

console.log(new TypeError('x') instanceof TypeError, new TypeError('x') instanceof Error);
console.log(new RangeError('x') instanceof TypeError, new Error('x') instanceof RangeError);

try {
  null.x;
} catch (error) {
  console.log(error instanceof TypeError, error instanceof ReferenceError);
}

const orphan = { __proto__: null };
console.log(orphan instanceof Shape);

Circle.prototype = {};
console.log(circle instanceof Circle);

function check(run) {
  try {
    console.log(run());
  } catch (error) {
    console.log(error instanceof TypeError, error.message);
  }
}
check(() => ({}) instanceof 5);
check(() => ({}) instanceof {});
check(() => ({}) instanceof (() => 1));
check(() => {
  function F() {}
  F.prototype = 'abc';
  return ({}) instanceof F;
});
check(() => {
  function F() {}
  F.prototype = 'abc';
  return 5 instanceof F;
});
check(() => ({}) instanceof { m() {} }.m);
