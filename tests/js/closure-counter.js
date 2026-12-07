function makeCounter(start) {
  let count = start;
  return function () {
    count++;
    return count;
  };
}

const first = makeCounter(0);
const second = makeCounter(10);
console.log(first(), first(), first());
console.log(second(), second());
console.log(first(), second());

function makeAccount() {
  let balance = 0;
  const deposit = (amount) => {
    balance += amount;
    return balance;
  };
  const read = () => balance;
  return function (amount) {
    if (amount === undefined) return read();
    return deposit(amount);
  };
}

const account = makeAccount();
const other = makeAccount();
account(5);
account(7);
other(1);
console.log(account(), other());
