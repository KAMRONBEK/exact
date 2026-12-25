import assert from 'node:assert/strict';

// The same published helpers run in Bun and the browser. Object.is distinguishes the zeros.
export function compare(values, helpers) {
  const names = ['sin', 'cos', 'sqrt', 'cbrt', 'atan2', 'exp', 'log', 'pow'];
  const differences = [0, 0, 0];
  for (let i = 0; i < values.length; i += names.length + 2) {
    const x = values[i], y = values[i + 1];
    for (let j = 0; j < names.length; j++) {
      const expected = values[i + 2 + j];
      const actual = names[j] === 'atan2' ? helpers[j](y, x) : helpers[j](x, y);
      if (!Object.is(actual, expected))
        throw Error(`${names[j]} at x=${x}, y=${y} gave ${actual}, expected ${expected}`);
    }
    if (!Object.is(Math.sin(x), values[i + 2])) differences[0]++;
    if (!Object.is(Math.cos(x), values[i + 3])) differences[1]++;
    if (!Object.is(Math.cbrt(x), values[i + 5])) differences[2]++;
  }
  return differences;
}

if (import.meta.main) {
  const values = new Float64Array(await Bun.stdin.arrayBuffer());
  const published = new Function('Math', `${process.argv[2]}return [$sin,$cos,Math.sqrt,$cbrt,$atan2,$exp,$log,$pow]`);
  const differences = compare(values, published(Math));
  // Some engines round every estimate correctly. Perturb each estimate by one or two ulps.
  const math = Object.create(Math);
  math.cbrt = x => Math.cbrt(x) * (1 + Number.EPSILON);
  const helpers = published(math);
  compare(values, helpers);
  helpers[3] = math.cbrt;
  assert.throws(() => compare(values, helpers), /cbrt at x=/);
  assert(differences[0] > 0 && differences[1] > 0, 'the Math.sin and Math.cos seeds must differ');
  console.log(values.length / 10, 'pairs matched, seed differences', differences);
}
