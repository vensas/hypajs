let n = 0;
if (n) n = 1;
else if (n > 1) n = 2;
else {
  n = 3;
}
while (n < 5) n++;
do n--; while (n > 0);
outer: for (let i = 0; i < 3; i++) {
  for (;;) {
    if (i) continue outer;
    break;
  }
}
done: {
  if (n) break done;
  console.log(n ? "yes" : "no", n && 1, n || 2, n ?? 3);
}
switch (n) {
  case 1:
    let s = 1;
    break;
  default:
    n = s;
}
for (const k in { n }) n = k;
