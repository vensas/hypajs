function check(value) {
  if (value) throw new TypeError("bad " + value);
  return missing;
}
try {
  check(1);
} catch (e) {
  console.log(e.message, typeof alsoMissing);
} finally {
  console.log(Error);
}
