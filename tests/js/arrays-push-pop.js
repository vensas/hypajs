const a = [];
console.log(a.push(1), a.push(2, 3), a.push(), a);
console.log(a.pop(), a.pop(), a, a.length);
console.log(a.pop(), a.pop(), a.pop(), a, a.length);

const holes = [1, , ];
console.log(holes.pop(), holes.length, holes.pop(), holes.length, holes);

const grown = [1];
grown[5] = 6;
console.log(grown.pop(), grown.length, grown.push("x"), grown);

const nested = [[1], [2]];
nested[0].push(1.5);
console.log(nested.pop().pop(), nested, nested[0].pop(), nested);

const stack = [];
let i = 0;
while (i < 10) {
  stack.push(i * 2);
  i++;
}
let sum = 0;
while (stack.length > 0) {
  sum += stack.pop();
}
console.log(sum, stack);

const push = a.push;
const pop = a.pop;
console.log(typeof push, push === [].push, pop === [].pop, push.length, pop.length, push.name, pop.name);
console.log(push, pop, `${push}`);
console.log("push" in [], [].__proto__.push === push);

const like = { __proto__: [].__proto__ };
console.log(like.push("a", "b"), like.length, like[0], like[1]);
console.log(like.pop(), like.length, 1 in like);

const counted = { length: "2", __proto__: [].__proto__, 0: "zero", 1: "one" };
console.log(counted.pop(), counted.length, counted);

const max = [];
max.length = 4294967294;
console.log(max.push("last"), max.length, max[4294967294]);

