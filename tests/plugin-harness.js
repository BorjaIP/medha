"use strict";
const path = require("path");

const fx = path.join(__dirname, "fixtures");
let n = 0;
const t = (name, fn) => {
  fn();
  n++;
  console.log("ok   " + name);
};
const finish = (label) => console.log(label + " (" + n + ")");

module.exports = { t, fx, finish };
