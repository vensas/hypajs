function check(run) {
  try {
    run();
  } catch (error) {
    console.log(error instanceof TypeError, error.message);
  }
}
const object = {
  method() {},
  arrow: () => 1,
  value: 5,
};
check(() => new 5());
check(() => new object.method());
check(() => new object.arrow());
check(() => new object.value());
check(() => new object.missing());
check(() => new (() => 1)());
check(() => {
  const a = () => 1;
  return new a();
});
check(() => new object['method']());
check(() => new undefined());

new object.method();
