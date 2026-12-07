function make() {
  const read = () => value;
  console.log("before");
  read();
  let value = 1;
  return read;
}
make();
