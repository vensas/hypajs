const a = [1, , "three", [4]];
a[4] = 5;
a.length = 2;
a.push(a.pop());
for (const x of a) console.log(x);
let y;
for (y of "ab") {}
for (var v of [a]) continue;
