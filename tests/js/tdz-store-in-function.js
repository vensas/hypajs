function write() {
  late = console.log("value evaluated");
}
console.log("before");
write();
let late = 1;
console.log("unreachable");
