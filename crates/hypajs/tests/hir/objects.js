const parent = { greeting: "hi" };
const key = "k";
const child = { __proto__: parent, a: 1, "b c": 2, [key]: 3, f: () => 1 };
child.a = 10;
child[key] += 1;
child.a++;
delete child["b c"];
console.log("greeting" in child, child.greeting);
Object.prototype.shared = true;
