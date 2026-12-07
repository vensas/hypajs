const a = [10, 20, 30];
console.log(a[0], a[2], a[3], a[-1], a["1"], a[1.0], a[1.5], a["01"]);

a[1] = 21;
a[3] = 40;
console.log(a, a.length);

a[6] = 70;
console.log(a, a.length, a[5], 5 in a, 6 in a);

a["8"] = 90;
a[-1] = "minus";
a[1.5] = "fraction";
a["01"] = "padded";
console.log(a, a.length);

const far = [];
far[100000] = 1;
console.log(far.length, far[100000], far[99999], 99999 in far);
far[4294967294] = 2;
console.log(far.length, far[4294967294]);
far[4294967295] = 3;
console.log(far.length, far[4294967295]);

let i = 0;
const filled = [];
while (i < 5) {
  filled[i] = i * i;
  i = i + 1;
}
console.log(filled, filled.length);

const nested = [[1, 2], [3, [4, 5]]];
console.log(nested[1][1][0], nested[0].length);

const holes = [1, , 3, , ];
console.log(holes.length, holes[1], 1 in holes, 2 in holes, holes);

delete holes[0];
console.log(holes, holes.length, 0 in holes, delete holes.length);

const counter = [0];
counter[0]++;
counter[0] += 5;
++counter[0];
console.log(counter, counter[0]--, counter);

console.log(typeof [], [] === [], a === a, [1] == 1, [1, 2] == "1,2", [] == "");
console.log(`${[1, [2, [3]], null, undefined, , {}]}`, [1, 2] + "", +[], +[7], +[1, 2], [] + []);
console.log(`${[1, 2, 3]}`, [] + 1, [5] * 2, [3] < [10], "length" in a, "push" in a);

const self = [1];
self[1] = self;
console.log(`${self}`, self.length);

const keyed = [];
keyed.name = "list";
keyed[0] = "zero";
console.log(keyed, keyed.name, Object.prototype === keyed.__proto__.__proto__);
