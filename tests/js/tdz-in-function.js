function read() {
  return limit;
}
function write(value) {
  total = value;
  return total;
}

let total = 0;
console.log(write(5), total);
console.log("before");
console.log(read());
const limit = 10;
console.log("unreachable");
