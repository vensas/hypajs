const double = (x) => x * 2;
const tools = { double, nested: { triple: function (x) { return x * 3; } } };
console.log(tools.double(4), tools["double"](5), tools.nested.triple(2));

const key = "double";
console.log(tools[key](6), (tools.double)(7));

const list = [(x) => x + 1, function named(y) { return y - 1; }];
console.log(list[0](1), list[1](1), list.length);

const order = [];
const log = (step, value) => {
  order.push(step);
  return value;
};
log("object", tools)[log("key", "double")](log("argument", 1));
console.log(order);

const chain = { make: () => ({ value: () => 42 }) };
console.log(chain.make().value());
