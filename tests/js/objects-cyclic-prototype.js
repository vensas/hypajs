const first = {};
const second = { __proto__: first };
console.log(second.__proto__ === first);
first.__proto__ = second;
console.log("after");
