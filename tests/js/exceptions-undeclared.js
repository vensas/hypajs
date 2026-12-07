try {
  console.log(missing);
} catch (e) {
  console.log(e.name, e.message);
}

function readsLater() {
  return notDeclaredAnywhere + 1;
}
try {
  readsLater();
} catch (e) {
  console.log(e.name, e.message);
}

console.log(typeof missing, typeof (alsoMissing));

{
  let scoped = 1;
}
try {
  scoped;
} catch (e) {
  console.log(e.name, e.message);
}

console.log("after", missing);
