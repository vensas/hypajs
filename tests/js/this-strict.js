'use strict';

function plain() {
  return this;
}
console.log(plain(), plain() === undefined);

const object = { plain };
console.log(object.plain() === object);

const arrow = () => this;
console.log(arrow());

function inner() {
  return (function () {
    return this;
  })();
}
console.log(inner());

try {
  (function () {
    this.x = 1;
  })();
} catch (error) {
  console.log(error.message);
}

console.log(plain.call(5), plain.call('text'), plain.call(null), plain.apply(undefined));
