function declared() {}
const expression = function () {};
const arrow = () => 1;

console.log(typeof declared, typeof expression, typeof arrow);
console.log(typeof function named() {}, typeof (() => {}));
console.log(typeof declared === "function", typeof 1 === "function");
