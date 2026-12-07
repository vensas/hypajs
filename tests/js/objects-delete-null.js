const o = { a: null };
console.log(delete o.a, o);
delete o.a.b;
console.log("after");
