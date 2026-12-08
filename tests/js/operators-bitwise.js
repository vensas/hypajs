console.log(5 & 3, 5 | 3, 5 ^ 3, ~5, ~-1, ~~3.7);
console.log(-5 & 0xff, 0xffffffff | 0, 4294967297 | 0, 2147483648 | 0, -2147483649 | 0);
console.log(1e21 | 0, -1.9 | 0, 1.9 | 0, NaN | 0, Infinity | 0, -Infinity & -1);
console.log("12" | 1, "0x10" & 255, "abc" | 0, true ^ 1, null | 7, undefined & 7, ~undefined);
console.log({} | 0, [5] | 0, [1, 2] | 0, ~"", ~[]);
console.log(1 + 2 & 3, 1 | 2 ^ 3 & 4, (1 | 2) ^ (3 & 4));
console.log("7" ^ 2, null ^ 1, NaN ^ 1, Infinity ^ 1, {} ^ 1, 4294967297 ^ 0, -1 ^ 2.5);
console.log(~null, ~NaN, ~Infinity, ~4294967296, ~"8", ~true, ~{});
console.log({} & 1, null & 1, NaN & -1, "15" & 9, 4294967295 & 7, undefined | 0, [3] | 4);
