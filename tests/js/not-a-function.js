let x = 1;
function sideEffect() {
  console.log("argument evaluated");
}
console.log("before");
x(sideEffect());
console.log("after");
