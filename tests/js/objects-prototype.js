const base = { greeting: "hello", shared: 1 };
const middle = { __proto__: base, level: "middle" };
const child = { __proto__: middle, own: true };

console.log(child.greeting, child.level, child.own, child.missing);
console.log("greeting" in child, "level" in child, "own" in child, "missing" in child);
console.log(child);

child.shared = 2;
console.log(child.shared, base.shared, middle.shared);
delete child.shared;
console.log(child.shared);
delete child.greeting;
console.log(child.greeting);

base.added = "later";
console.log(child.added, middle.added);

console.log(child.__proto__ === middle, middle.__proto__ === base, base.__proto__ === Object.prototype);
console.log(Object.prototype.__proto__, "__proto__" in child);

const switched = { value: 1 };
switched.__proto__ = base;
console.log(switched.greeting);
switched.__proto__ = 5;
console.log(switched.greeting);
switched.__proto__ = null;
console.log(switched.greeting, switched.__proto__, "toString" in switched);
console.log(switched);

const bare = { __proto__: null, only: 1 };
console.log(bare, bare.__proto__, "__proto__" in bare);
bare.__proto__ = base;
console.log(bare.__proto__ === base, bare.greeting, bare);

const ownProto = { ["__proto__"]: 1 };
console.log(ownProto.__proto__, ownProto);

Object.prototype.everywhere = "inherited";
const plain = {};
function fn() {}
console.log(plain.everywhere, fn.everywhere, "x".everywhere, (1).everywhere, true.everywhere);
console.log("everywhere" in plain, "everywhere" in fn, plain);
plain.everywhere = "own";
console.log(plain.everywhere, Object.prototype.everywhere, plain);
delete Object.prototype.everywhere;
console.log(fn.everywhere, ({}).everywhere);

const functionChild = { __proto__: fn };
console.log(functionChild.name, functionChild.length, "name" in functionChild, functionChild);
console.log(Object.prototype);
