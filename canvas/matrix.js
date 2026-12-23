// `DOMMatrix` and `DOMPoint` (Geometry Interfaces 1) where the realm has none,
// as in a native executor. A module's `ctx.getTransform()` returns one.

import { isObject, mustBe, sequence, throwDom, toNumber } from "./webidl.js";

/** 2D matrices, `[a, b, c, d, e, f]` (canvas/src/geom.rs). */
export const M = {
  identity: () => [1, 0, 0, 1, 0, 0],
  then: (s, m) => [s[0] * m[0] + s[2] * m[1], s[1] * m[0] + s[3] * m[1], s[0] * m[2] + s[2] * m[3], s[1] * m[2] + s[3] * m[3],
    s[0] * m[4] + s[2] * m[5] + s[4], s[1] * m[4] + s[3] * m[5] + s[5]],
  apply: (m, x, y) => [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]],
  det: (m) => m[0] * m[3] - m[1] * m[2],
  invertible: (m) => m.every(Number.isFinite) && M.det(m) !== 0 && Number.isFinite(M.det(m)),
  invert(m) {
    if (!M.invertible(m)) return null;
    const k = 1 / M.det(m);
    return [m[3] * k, -m[1] * k, -m[2] * k, m[0] * k, (m[2] * m[5] - m[3] * m[4]) * k, (m[1] * m[4] - m[0] * m[5]) * k];
  },
};

const ENTRIES = [["a", "m11", 1], ["b", "m12", 0], ["c", "m21", 0], ["d", "m22", 1], ["e", "m41", 0], ["f", "m42", 0]];
/** A `DOMMatrix2DInit`'s six entries, each under either of its names. */
export function matrixInit(m) {
  if (m === undefined || m === null) return M.identity();
  if (!isObject(m)) throw new TypeError("The provided value is not of type 'DOMMatrix2DInit'.");
  // Web IDL reads and converts dictionary members in lexicographic order.
  const read = key => { const v = m[key]; return v === undefined ? undefined : +v; };
  const values = ENTRIES.map(([name]) => read(name));
  const aliases = ENTRIES.map(([, alias]) => read(alias));
  return ENTRIES.map(([name, alias, initial], i) => {
    const x = values[i], y = aliases[i];
    if (x !== undefined && y !== undefined && x !== y && !Object.is(x, y)) {
      throw new TypeError(`The '${name}' property should equal the '${alias}' property.`);
    }
    return x ?? y ?? initial;
  });
}

// --- the sixteen entries, a column at a time: m11 m12 m13 m14 m21 … ----------
// A value is `{ m, flat }`. `flat` is `is2D`: every entry a 2D matrix has no
// name for (SOLID) is the identity's.

const CELLS = [1, 2, 3, 4].flatMap((column) => [1, 2, 3, 4].map((row) => `m${column}${row}`));
const FLAT = ENTRIES.map(([, alias]) => CELLS.indexOf(alias));
const SOLID = CELLS.map((_, i) => i).filter((i) => !FLAT.includes(i));
const IDENTITY = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
const narrow = (m) => FLAT.map((i) => m[i]);
const flat = ([a, b, c, d, e, f]) => ({ m: [a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, e, f, 0, 1], flat: true });

function product(s, o) {
  if (s.flat && o.flat) return flat(M.then(narrow(s.m), narrow(o.m)));
  const m = o.m.map((_, i) => {
    const row = i % 4, column = i - row;
    return s.m[row] * o.m[column] + s.m[4 + row] * o.m[column + 1] + s.m[8 + row] * o.m[column + 2] + s.m[12 + row] * o.m[column + 3];
  });
  return { m, flat: false };
}

function inverse(value) {
  const { m } = value, none = { m: IDENTITY.map(() => NaN), flat: false };
  if (value.flat) {
    const six = M.invert(narrow(m));
    return six ? flat(six) : none;
  }
  const cofactor = (row, column) => {
    // The other three rows and columns in cyclic order, which keeps the sign.
    const at = (i, j) => m[((column + j) % 4) * 4 + (row + i) % 4];
    const minor = at(1, 1) * (at(2, 2) * at(3, 3) - at(2, 3) * at(3, 2))
      - at(1, 2) * (at(2, 1) * at(3, 3) - at(2, 3) * at(3, 1))
      + at(1, 3) * (at(2, 1) * at(3, 2) - at(2, 2) * at(3, 1));
    return (row + column) % 2 ? -minor : minor;
  };
  const det = m[0] * cofactor(0, 0) + m[4] * cofactor(0, 1) + m[8] * cofactor(0, 2) + m[12] * cofactor(0, 3);
  if (det === 0 || !Number.isFinite(det)) return none;
  return { m: m.map((_, i) => cofactor(Math.floor(i / 4), i % 4) / det), flat: false };
}

/** A turn of `degrees` about the unit axis, exact at each quarter. */
function turn(x, y, z, degrees) {
  degrees %= 360; // Exact, where a large angle in radians is not.
  const radians = degrees * Math.PI / 180;
  const [s, c] = degrees % 90 === 0 ? [[0, 1], [1, 0], [0, -1], [-1, 0]][(degrees / 90 + 4) % 4] : [Math.sin(radians), Math.cos(radians)];
  if (x === 0 && y === 0) return flat([c, z * s, -z * s, c, 0, 0]);
  const t = 1 - c;
  return {
    m: [
      x * x + (y * y + z * z) * c, x * y * t + z * s, x * z * t - y * s, 0,
      x * y * t - z * s, y * y + (x * x + z * z) * c, y * z * t + x * s, 0,
      x * z * t + y * s, y * z * t - x * s, z * z + (x * x + y * y) * c, 0,
      0, 0, 0, 1,
    ],
    flat: false,
  };
}

/** A `DOMMatrixInit`'s value. */
function valueInit(init) {
  const value = flat(matrixInit(init)), is2D = init?.is2D;
  for (const i of SOLID) {
    const v = init?.[CELLS[i]];
    if (v === undefined) continue;
    value.m[i] = +v;
    if (value.m[i] !== IDENTITY[i]) value.flat = false;
  }
  if (is2D && !value.flat) throw new TypeError("The is2D member is set to true but the input matrix is a 3d matrix.");
  if (is2D !== undefined && !is2D) value.flat = false;
  return value;
}

function noCss() {
  throw new TypeError("Only a page can read a CSS transform string. Pass 6 or 16 numbers, or an object to DOMMatrix.fromMatrix().");
}

class DOMMatrixShim {
  constructor(init) {
    let value = flat(M.identity());
    if (init instanceof DOMMatrixShim) {
      init.toString(); // A page copies through the string, which a non-finite entry refuses.
      value = valueInit(init);
    } else if (init !== undefined) {
      if (!isObject(init) || init[Symbol.iterator] == null) noCss();
      const m = sequence(init, toNumber);
      if (m.length !== 6 && m.length !== 16) {
        throw new TypeError("The sequence must contain 6 elements for a 2D matrix or 16 elements for a 3D matrix.");
      }
      value = m.length === 6 ? flat(m) : { m, flat: false };
    }
    Object.defineProperty(this, "_", { value });
  }
  static fromMatrix(init) { return change(new this(), valueInit(init)); }
  static fromFloat32Array(m) { mustBe(Float32Array, "Float32Array", m); return new this(m); }
  static fromFloat64Array(m) { mustBe(Float64Array, "Float64Array", m); return new this(m); }

  get is2D() { return this._.flat; }
  get isIdentity() { return this._.m.every((v, i) => v === IDENTITY[i]); }

  multiplySelf(other) { return post(this, valueInit(other)); }
  preMultiplySelf(other) { return change(this, product(valueInit(other), this._)); }
  invertSelf() { return change(this, inverse(this._)); }
  translateSelf(x = 0, y = 0, z = 0) {
    x = +x; y = +y; z = +z;
    const by = flat([1, 0, 0, 1, x, y]);
    if (z !== 0) { by.m[14] = z; by.flat = false; }
    return post(this, by);
  }
  scaleSelf(x = 1, y, z = 1, originX = 0, originY = 0, originZ = 0) {
    x = +x; y = y === undefined ? x : +y; z = +z; originX = +originX; originY = +originY; originZ = +originZ;
    const by = flat([x, 0, 0, y, 0, 0]);
    if (z !== 1) { by.m[10] = z; by.flat = false; }
    if (originX === 0 && originY === 0 && originZ === 0) return post(this, by);
    this.translateSelf(originX, originY, originZ);
    return post(this, by).translateSelf(-originX, -originY, -originZ);
  }
  scale3dSelf(scale = 1, originX, originY, originZ) { return this.scaleSelf(scale, scale, scale, originX, originY, originZ); }
  rotateSelf(x = 0, y, z) {
    x = +x;
    // One angle alone turns about z.
    const [aboutX, aboutY, aboutZ] = y === undefined && z === undefined ? [0, 0, x] : [x, +(y ?? 0), +(z ?? 0)];
    if (aboutZ !== 0) post(this, turn(0, 0, 1, aboutZ));
    if (aboutY !== 0) post(this, turn(0, 1, 0, aboutY));
    if (aboutX !== 0) post(this, turn(1, 0, 0, aboutX));
    return this;
  }
  rotateFromVectorSelf(x = 0, y = 0) { x = +x; return this.rotateSelf(Math.atan2(+y, x) * 180 / Math.PI); }
  rotateAxisAngleSelf(x = 0, y = 0, z = 0, angle = 0) {
    x = +x; y = +y; z = +z; angle = +angle;
    const length = Math.hypot(x, y, z);
    return length === 0 ? this : post(this, turn(x / length, y / length, z / length, angle));
  }
  skewXSelf(degrees = 0) { return post(this, flat([1, 0, Math.tan(degrees * Math.PI / 180), 1, 0, 0])); }
  skewYSelf(degrees = 0) { return post(this, flat([1, Math.tan(degrees * Math.PI / 180), 0, 1, 0, 0])); }
  setMatrixValue() { noCss(); }

  inverse() { return copy(this).invertSelf(); }
  scaleNonUniform(x = 1, y = 1) { return copy(this).scaleSelf(x, y); }
  flipX() { return copy(this).scaleSelf(-1, 1); }
  flipY() { return copy(this).scaleSelf(1, -1); }
  transformPoint(point) {
    const { x, y, z, w } = pointInit(point), { m } = this._;
    const [px, py, pz, pw] = [0, 1, 2, 3].map((row) => m[row] * x + m[4 + row] * y + m[8 + row] * z + m[12 + row] * w);
    return new DOMPointClass(px, py, pz, pw);
  }
  toFloat32Array() { return new Float32Array(this._.m); }
  toFloat64Array() { return new Float64Array(this._.m); }
  toJSON() {
    const names = [...ENTRIES.map(([name]) => name), ...CELLS, "is2D", "isIdentity"];
    return Object.fromEntries(names.map((name) => [name, this[name]]));
  }
  toString() {
    const entries = this._.flat ? narrow(this._.m) : this._.m;
    if (!entries.every(Number.isFinite)) throwDom("InvalidStateError", "DOMMatrix cannot be serialized with NaN or Infinity values.");
    return `${this._.flat ? "matrix" : "matrix3d"}(${entries.join(", ")})`;
  }
  get [Symbol.toStringTag]() { return "DOMMatrix"; }
}
const change = (matrix, value) => { Object.assign(matrix._, value); return matrix; };
/** `matrix`, post-multiplied by `by`. */
const post = (matrix, by) => change(matrix, product(matrix._, by));
const copy = (matrix) => change(new DOMMatrixShim(), { m: [...matrix._.m], flat: matrix._.flat });
for (const name of ["multiply", "translate", "scale", "scale3d", "rotate", "rotateFromVector", "rotateAxisAngle", "skewX", "skewY"]) {
  const self = DOMMatrixShim.prototype[`${name}Self`];
  Object.defineProperty(DOMMatrixShim.prototype, name, { value(...args) { return self.apply(copy(this), args); }, writable: true, configurable: true });
}
CELLS.forEach((cell, i) => {
  const accessor = {
    get() { return this._.m[i]; },
    set(v) {
      this._.m[i] = v = +v;
      if (SOLID.includes(i) && v !== IDENTITY[i]) this._.flat = false;
    },
    enumerable: true,
    configurable: true,
  };
  Object.defineProperty(DOMMatrixShim.prototype, cell, accessor);
  if (FLAT.includes(i)) Object.defineProperty(DOMMatrixShim.prototype, ENTRIES[FLAT.indexOf(i)][0], accessor);
});

function pointInit(point) {
  if (point != null && !isObject(point)) throw new TypeError("The provided value is not of type 'DOMPointInit'.");
  const { w = 1, x = 0, y = 0, z = 0 } = point ?? {};
  return { w: +w, x: +x, y: +y, z: +z };
}
class DOMPointShim {
  constructor(x = 0, y = 0, z = 0, w = 1) { Object.defineProperty(this, "_", { value: { x: +x, y: +y, z: +z, w: +w } }); }
  static fromPoint(point) { const { x, y, z, w } = pointInit(point); return new this(x, y, z, w); }
  matrixTransform(matrix) { return DOMMatrixShim.fromMatrix(matrix).transformPoint(this); }
  toJSON() { return { ...this._ }; }
  get [Symbol.toStringTag]() { return "DOMPoint"; }
}
for (const name of ["x", "y", "z", "w"]) {
  Object.defineProperty(DOMPointShim.prototype, name, {
    get() { return this._[name]; },
    set(v) { this._[name] = +v; },
    enumerable: true,
    configurable: true,
  });
}

/** The realm's own where it has them (the web), else the classes above. */
export const DOMMatrixClass = globalThis.DOMMatrix ??= DOMMatrixShim;
const DOMPointClass = globalThis.DOMPoint ??= DOMPointShim;
