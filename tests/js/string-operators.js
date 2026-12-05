console.log("1" == 1, 1 == "1", " 0x10 " == 16, "" == 0, "\n" == 0, "1e3" == 1000, "1px" == 1);
console.log("1.0" == "1", "1.0" == 1, "a" == "a", "a" === "a", "1" === 1, "abc" != "abd");
console.log("1" == true, "0" == false, "true" == true, "" == null, "undefined" == undefined);
console.log("NaN" == NaN, "Infinity" == Infinity, "-Infinity" == -Infinity, "infinity" == Infinity);
console.log("0b101" == 5, "0o17" == 15, "-0x1" == -1, " \t12\n " == 12, "1_000" == 1000);

console.log("a" < "b", "B" < "a", "10" < "9", "10" < 9, "" < "a", "a" <= "a", "ab" > "a");
console.log("\u{1F600}" < "￿", "x" < 1, "x" >= 1, null <= "", "2" > true);

console.log("5" - 2, "5" * "2", "8" / "2", "7" % "4", -"3", +"", +" 42 ", +"1e3", +"0x1F");
console.log(+"abc", +"-0", "3" - -"3", +"Infinity", +"-.5", +"5.");

let s = "10";
s++;
console.log(s, typeof s);
let t = "x";
t -= 1;
console.log(t);
let u = "ab";
u += "cd";
u += 1;
console.log(u, u.length);
