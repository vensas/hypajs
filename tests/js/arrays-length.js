const a = [1, 2, 3, 4, 5];
a.length = 3;
console.log(a, a.length, a[3], 3 in a);

a.length = 6;
console.log(a, a.length, a[4], 4 in a);

a.length = "2";
console.log(a, a.length);

a.length = 2.0;
a.length = true;
console.log(a, a.length);

a.length = 0;
console.log(a, a.length);

const sparse = [];
sparse[9] = "x";
sparse.length = 10;
console.log(sparse, sparse.length);
sparse.length = 5;
console.log(sparse, sparse.length, sparse[9]);

const big = [1];
big.length = 4294967295;
console.log(big.length, big[0]);
big[5000000] = 2;
big.length = 5000000;
console.log(big.length, big[5000000], big[0]);
big.length = 1;
console.log(big);

const named = [1, 2];
named.extra = true;
named.length = 0;
console.log(named, named.length, named.extra);

const inherits = { __proto__: [1, 2, 3] };
console.log(inherits.length, inherits[1]);
inherits.length = 1;
console.log(inherits.length, inherits.__proto__.length, inherits.__proto__);
