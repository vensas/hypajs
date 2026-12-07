const counter = {
  count: 0,
  increment() {
    this.count++;
    return this;
  },
  add: function (n) {
    this.count += n;
    return this.count;
  },
};
counter.increment().increment();
console.log(counter.count, counter.add(5), counter['add'](1));

const other = { count: 100, add: counter.add };
console.log(other.add(1), counter.count);

const key = 'dyn';
const methods = {
  [key]() {
    return this.label;
  },
  'with space'() {},
  42() {},
  label: 'computed',
};
console.log(methods.dyn(), methods.dyn.name, methods['with space'].name, methods[42].name);
console.log(methods.dyn, typeof methods.dyn.prototype, 'prototype' in methods.dyn);
console.log(methods);

function describe() {
  return typeof this + ' ' + (this === undefined);
}
const holder = { describe };
console.log(holder.describe(), describe() === describe());

function sloppyWrite() {
  this.written = true;
  return this.written;
}
console.log(sloppyWrite());

const nested = {
  inner: {
    value: 'inner',
    read() {
      return this.value;
    },
  },
};
console.log(nested.inner.read());

const detached = nested.inner.read;
console.log(detached());

console.log(this, typeof this);
