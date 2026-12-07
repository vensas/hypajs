let a = "outer a";
const b = "outer b";
{
  let a = "inner a";
  const b = "inner b";
  console.log(a, b);
  {
    let a = "innermost a";
    console.log(a, b);
  }
  console.log(a);
}
console.log(a, b);

console.log(hoisted, alsoHoisted);
{
  var hoisted = "from a block";
}
for (let i = 0; i < 1; i++) {
  if (i === 0) {
    var alsoHoisted = "from a loop";
  }
}
console.log(hoisted, alsoHoisted);

let i = "outer i";
for (let i = 0; i < 2; i++) {
  let i2 = i * 10;
  console.log(i, i2);
}
console.log(i);

{
  let undefined = "shadowed undefined";
  console.log(undefined);
}
console.log(undefined);

{
}
{
  let x = 1;
  {
    x = x + 1;
  }
  console.log(x);
}
