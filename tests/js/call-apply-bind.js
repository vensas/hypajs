function show(a, b, c) {
  return [this.name, a, b, c];
}
const target = { name: 't' };

console.log(show.call(target, 1, 2, 3), show.call(target), show.call(target, 1, 2, 3, 4));
console.log(show.apply(target, [1, 2]), show.apply(target), show.apply(target, null));
console.log(show.apply(target, [1, , 3]), show.apply(target, { length: 2, 0: 'x', 1: 'y' }));
console.log(show.apply(target, { length: -1 }), show.apply(target, { length: '2', 1: 'b' }));

const bound = show.bind(target, 'first');
console.log(bound('second'), bound('second', 'third', 'ignored'));
console.log(bound, bound.name, bound.length, typeof bound, bound.prototype, bound + '');
console.log(bound.call({ name: 'other' }, 'x'), bound.apply({ name: 'other' }, ['y']));

const twice = bound.bind(null, 'b');
console.log(twice('c'), twice.name, twice.length);
console.log(show.bind(target, 1, 2, 3, 4, 5).length, (() => 1).bind().name);

const anonymous = function () {};
console.log(anonymous.bind().name, (function () {}).bind().name);

function sum() {
  let total = 0;
  for (let i = 0; i < this.length; i++) {
    total += this[i];
  }
  return total;
}
console.log(sum.call([1, 2, 3]), sum.apply([4, 5]));

console.log(show.call, show.apply, show.bind, show.call.length, show.apply.length, show.bind.length);
console.log(show.call.call(show, target, 'via call'));

function Pair(a, b) {
  this.a = a;
  this.b = b;
}
const BoundPair = Pair.bind({ ignored: true }, 1);
const pair = new BoundPair(2);
console.log(pair, pair instanceof Pair, BoundPair);

const arrow = () => 'arrow';
console.log(arrow.call(target), arrow.apply(target, [1]), arrow.bind(target)());

function check(run) {
  try {
    console.log(run());
  } catch (error) {
    console.log(error.name + ': ' + error.message);
  }
}
check(() => show.call.call(5));
check(() => show.call.call('ab'));
check(() => show.call.call(true));
check(() => show.call.call(null));
check(() => show.call.call(undefined));
check(() => show.call.call([1]));
check(() => show.apply.call({}));
check(() => show.call.call(new Pair()));
check(() => show.call.call({ __proto__: null }));
check(() => show.bind.call(5));
check(() => show.apply(null, 5));
check(() => show.apply(null, 'ab'));
check(() => show.apply(null, { length: 1e9 }));
check(() => new (show.bind)());
