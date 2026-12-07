let n = 3;
if (n > 2) console.log("big");
if (n > 5) console.log("huge");
else console.log("not huge");
if (n === 1) {
  console.log("one");
} else if (n === 2) {
  console.log("two");
} else if (n === 3) {
  console.log("three");
} else {
  console.log("many");
}
if (0) console.log("0 is truthy");
if ("") console.log("'' is truthy");
if (NaN) console.log("NaN is truthy");
if (null) console.log("null is truthy");
if (undefined) console.log("undefined is truthy");
if ("0") console.log("'0' is truthy");
if (-1) console.log("-1 is truthy");
if (n) {
}
if (n) {
  if (n < 3) console.log("dangling");
  else console.log("else binds to the inner if");
}
