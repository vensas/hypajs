const point = { x: 1, y: 2 };
console.log(point.x, point["y"], point.z);

point.x = 10;
point["y"] += 5;
point.z = "new";
console.log(point.x, point.y, point.z);

const key = "dyn" + "amic";
point[key] = true;
console.log(point.dynamic, point[key], point["dyn" + "amic"]);

console.log(delete point.z, point.z, delete point[key], point[key], delete point.missing);
console.log(point);

const counter = { n: 0 };
console.log(counter.n++, counter.n, ++counter.n, counter["n"]--, --counter["n"]);

const numbers = {};
numbers[1] = "one";
numbers[1.5] = "one and a half";
numbers[-0] = "zero";
numbers[1e21] = "big";
numbers[null] = "null";
numbers[undefined] = "undefined";
numbers[true] = "true";
console.log(numbers["1"], numbers["0"], numbers[0], numbers["1e+21"], numbers.null, numbers.undefined);
console.log(numbers[{}], numbers);
numbers[{}] = "object";
console.log(numbers["[object Object]"]);

let calls = "";
function track(name, value) {
  calls += name;
  return value;
}
const target = {};
track("o", target)[track("k", "a")] = track("v", 1);
track("o", target)[track("k", "a")] += track("v", 2);
console.log(calls, target.a);

const assigned = (target.b = 5);
console.log(assigned, (target.c = target.d = 7), target.c, target.d);

const nested = { inner: { deep: { value: 42 } } };
nested.inner.deep.value *= 2;
console.log(nested.inner.deep.value, nested["inner"]["deep"]["value"]);

const shorthand = 3;
const literal = { shorthand, "quoted key": 1, 7: "seven", [key + "2"]: "computed", fn: () => 1 };
console.log(literal.shorthand, literal["quoted key"], literal[7], literal.dynamic2, literal.fn.name);
const duplicate = { a: 1, b: 2, a: 3 };
console.log(duplicate);

const text = "abc";
text.x = 1;
console.log(text.x, text.length, text[1], delete text.length, delete text[0], delete text.x);
const number = 5;
number.y = 2;
console.log(number.y, delete number.y);

function named(a, b) {}
named.extra = "property";
named.length = 10;
console.log(named.extra, named.length, named.name, typeof named);

console.log("x" in point, "z" in point, "length" in named, 1 in numbers, "1" in numbers);
console.log(typeof {}, {} === {}, point === point, !!{}, {} + "", `${point}`, point == "[object Object]");
