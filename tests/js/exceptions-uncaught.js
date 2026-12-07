function thrower() {
  throw new TypeError("boom");
}

try {
  console.log("before");
} finally {
  console.log("finally runs before the uncaught throw");
}
thrower();
console.log("not reached");
