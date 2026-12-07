console.log({});
console.log({ a: 1, b: "two", c: true, d: null, e: undefined, f: -0, g: 1.5 });
console.log({ nested: { inner: { deepest: { hidden: 1 } }, empty: {} } });
console.log({ 1: "one", "a-b": 1, _ok: 2, $no: 3, "café": 4, "": 5, "it's": 6, __proto__: null });
console.log({ quote: "it's", double: 'say "hi"', both: `'"`, escape: "tab\tnew\nline" });

function named() {}
const anonymous = () => 1;
console.log({ named, anonymous, arrow: () => 2, expression: function () {} });
named.property = { x: 1 };
console.log(named, { named });

console.log({ aaaaaaaaaaaaaaaaaaaa: 1, bbbbbbbbbbbbbbbbbbbb: 2, cccccccccccccc: 3 });
console.log({ aaaaaaaaaaaaaaaaaaaa: 1, bbbbbbbbbbbbbbbbbbbb: 2, ccccccccccccccc: 3 });
console.log({ outer: { aaaaaaaaaaaaaaaaaa: 1, bbbbbbbbbbbbbbbbbbbbbb: 2, cccccccccc: 3, ddd: 4 } });
console.log({ text: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\nc" });

const self = { name: "self" };
self.me = self;
console.log(self);
const left = {};
const right = { left };
left.right = right;
console.log(right, right.left === left);
const twice = { a: {}, b: {} };
twice.a.up = twice;
twice.b.up = twice;
twice.b.a = twice.a;
console.log(twice);

console.log("label", { a: 1 }, "end");
console.log("%s|%O|%o|%d|%i|%f", { a: { b: 1 } }, { a: { b: 1 } }, { a: 1 }, { a: 1 }, {}, {});
console.log("%j %j %j", { a: 1, f: named, u: undefined, n: NaN, s: "q\"" }, {}, self);
console.log("%o", { a: { b: { c: { d: {} } } } });
console.log("%c%s", "css", { x: 1 }, { y: 2 });
console.log({ __proto__: { inherited: 1 } }, { __proto__: { __proto__: null } }, { __proto__: named });
const k = "k";
const computed = { [k]: () => 3, ["m" + 1]: function () {}, [2]: function named2() {}, [k + "v"]: 1 };
console.log(computed, computed.k.name, computed.m1.name);
const orphanFunction = function g() {};
orphanFunction.__proto__ = null;
const objectFunction = () => 1;
objectFunction.__proto__ = { tag: 1 };
console.log(orphanFunction, objectFunction, { f: orphanFunction });