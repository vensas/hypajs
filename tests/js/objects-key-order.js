const keys = { b: 1, 2: 1, a: 1, 1: 1, "01": 1, "-1": 1, 4294967294: 1, 4294967295: 1, 1.5: 1, 0: 1 };
console.log(keys);

const order = {};
order.z = 1;
order[10] = 1;
order.y = 1;
order[3] = 1;
order["7"] = 1;
console.log(order);

delete order.z;
order.z = 2;
delete order[3];
order[3] = 2;
console.log(order);

const many = {};
many.first = 1;
many.second = 2;
many.third = 3;
delete many.first;
delete many.second;
many.fourth = 4;
many.first = 5;
console.log(many);

console.log("%j", keys);
