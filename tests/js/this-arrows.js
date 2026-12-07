const timer = {
  seconds: 0,
  start() {
    const tick = () => {
      this.seconds++;
      return this.seconds;
    };
    tick();
    return tick;
  },
};
const tick = timer.start();
console.log(tick(), tick(), timer.seconds);

const outer = {
  name: 'outer',
  make() {
    return () => () => () => this.name;
  },
};
console.log(outer.make()()()());

function Counter() {
  this.count = 0;
  this.increment = () => ++this.count;
}
const c = new Counter();
const increment = c.increment;
increment();
increment();
console.log(c.count);

const bound = {
  name: 'bound',
  arrow() {
    const read = () => this.name;
    return read.call({ name: 'ignored' });
  },
};
console.log(bound.arrow());

function shadow() {
  const self = this;
  const check = () => this === self;
  return [check(), (function () { return this === self; }).call(self)];
}
console.log(shadow.call({}));

const top = () => this;
console.log(top(), top() === this);

function loop() {
  const readers = [];
  for (let i = 0; i < 3; i++) {
    readers.push(() => this.prefix + i);
  }
  return readers;
}
for (const reader of loop.call({ prefix: 'p' })) {
  console.log(reader());
}
