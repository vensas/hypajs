console.log(1 && 2, 0 && 2, "" && 2, null && 2, undefined && 2);
console.log(0 || null, 1 || 2, "" || "fallback", NaN || 0, false || undefined);
console.log(0 ?? 1, "" ?? 1, false ?? 1, null ?? 1, undefined ?? "default", NaN ?? 1);

let calls = 0;
false && (calls += 1);
true || (calls += 10);
0 ?? (calls += 100);
console.log("skipped right operands", calls);
true && (calls += 1);
false || (calls += 10);
null ?? (calls += 100);
undefined ?? (calls += 1000);
console.log("evaluated right operands", calls);

let a = 0;
let b = "b";
console.log(a || b && "both", (a || b) && "both", a ?? b, (a ?? b) || "x");
console.log(1 && 2 && 3, 1 && 0 && 3, 0 || "" || null, 0 || "" || "last");
console.log(typeof (0 || "s"), !(1 && 0));
let unset;
console.log(unset ?? "was undefined", unset || "was falsy");
if (a || b) console.log("if on a logical value");
