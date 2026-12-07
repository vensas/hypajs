function Point(x, y) {
  this.x = x;
  this.y = y;
}
Point.prototype.length = function () {
  return this.x + this.y;
};
const p = new Point(1, 2);
console.log(p, p.length(), p.__proto__ === Point.prototype);
console.log(Point.prototype, Point.prototype.constructor === Point, typeof Point.prototype);
console.log(new Point(), new Point);

function ReturnsObject() {
  this.ignored = true;
  return { replaced: true };
}
function ReturnsArray() {
  return [1, 2];
}
function ReturnsFunction() {
  return function inner() {};
}
function ReturnsPrimitive() {
  this.kept = true;
  return 5;
}
console.log(new ReturnsObject(), new ReturnsArray(), new ReturnsFunction(), new ReturnsPrimitive());

function Replaced() {}
Replaced.prototype = { shared: 'yes' };
const r = new Replaced();
console.log(r.shared, r, r.constructor === Replaced);

function NoObject() {}
NoObject.prototype = 7;
console.log(new NoObject().__proto__ === Object.prototype);

const Anonymous = function () {
  this.a = 1;
};
console.log(new Anonymous());

function Animal(name) {
  this.name = name;
}
Animal.prototype.speak = function () {
  return this.name + ' makes a sound';
};
function Dog(name) {
  Animal.call(this, name);
}
Dog.prototype = { __proto__: Animal.prototype, constructor: Dog };
Dog.prototype.speak = function () {
  return Animal.prototype.speak.call(this) + ' (woof)';
};
const d = new Dog('Rex');
console.log(d.speak(), d);

console.log(delete Point.prototype, typeof Point.prototype, 'prototype' in Point);
console.log(new TypeError('boom').message, new Error('x') instanceof Error);

function Lazy() {}
console.log(Lazy);
const instance = new Lazy();
Lazy.prototype.extra = 1;
console.log(instance.extra);

let made = 0;
function Counted() {
  made++;
}
new Counted();
new Counted();
console.log(made);
