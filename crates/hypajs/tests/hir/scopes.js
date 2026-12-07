let a = 1;
{
  console.log(a);
  let a = 2;
  {
    var hoisted = a;
  }
}
for (let i = 0; i < 2; i++) {
  let fresh;
  fresh = i;
}
console.log(a, hoisted);
