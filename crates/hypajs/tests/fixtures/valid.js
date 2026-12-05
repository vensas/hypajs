function add(a, b) {
  return a + b;
}

const total = add(1, 2);
if (total > 2) {
  throw new Error("too big");
}
