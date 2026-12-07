function Point(x) {
  this.x = x;
  return () => this.x;
}
const point = new Point(1);
const object = {
  read() {
    'use strict';
    return this;
  },
};
console.log(point instanceof Point, this, () => this);
