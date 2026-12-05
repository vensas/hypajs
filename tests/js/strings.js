let greeting = 'Hello';
const name = "world";
console.log(greeting, name);
console.log(greeting + ", " + name + "!");
console.log('it\'s', "say \"hi\"", 'tab\there', 'back\\slash', '');
console.log('café', "\u{1F600}", 'Ā', "日本語", 'ß' + "∑");
console.log("\ud800", '\udc00' + "x", "\ud83d" + "\ude00");

let count = 3;
console.log(`plain`, ``, `${count}`, `n = ${count}!`, `${count}${count}`);
console.log(`${greeting}, ${name}: ${1 / 3} ${-0} ${null} ${undefined} ${true} ${1e21}`);
console.log(`line one
line two`, `é ${"\u{1F600}"} \``);

let text = "a" + 1;
text += 2;
console.log(text, 1 + 2 + "3", "1" + 2 + 3, 1.5 + "", -0 + "", null + "x", undefined + "");
console.log(true + "!", "" + NaN, "" + Infinity, "" + -1e-7, "" + 2147483648);

console.log("abc".length, "".length, "\u{1F600}".length, "日本".length, `${count}`.length);
console.log("abc"[0], "abc"[2], "abc"[3], "abc"[-1], "abc"[1.5], "abc"["1"], "abc"["01"]);
console.log("\u{1F600}"[0] === "\ud83d", "\u{1F600}"[1] === "\ude00", "\u{1F600}"[0] + "\u{1F600}"[1]);
let index = 1;
console.log("xyz"[index], "xyz"[index + 1], "xyz"["length"], greeting.length + name.length);
console.log((5).length, true[0], "abc".length.length);

console.log(typeof "", typeof greeting, typeof 1, typeof 1.5, typeof true, typeof undefined, typeof null);
console.log(typeof typeof 1, (typeof 1).length);
