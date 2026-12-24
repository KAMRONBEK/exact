import assert from 'node:assert/strict';

// Run the same comparison in Bun and in the published page's browser context.
export function compare(values, sin, cos) {
  let differences = 0;
  for (let i = 0; i < values.length; i += 4) {
    const x = values[i];
    for (const [j, actual] of [sin(x), cos(x), Math.sqrt(x)].entries()) {
      const expected = values[i + 1 + j];
      if (!Object.is(actual, expected))
        throw Error(`${['sin', 'cos', 'sqrt'][j]}(${x}) gave ${actual}, expected ${expected}`);
    }
    if (!Object.is(Math.sin(x), values[i + 1])) differences++;
  }
  return differences;
}

if (import.meta.main) {
  const values = new Float64Array(await Bun.stdin.arrayBuffer());
  const helpers = new Function(`${process.argv[2]}return [$sin,$cos]`)();
  const differences = compare(values, ...helpers);
  assert(differences > 0, 'the Math.sin seed must differ');
  assert(values.some((x, i) => i % 4 === 0 && !Object.is(Math.cos(x), values[i + 2])),
    'the Math.cos seed must differ');
  console.log(values.length / 4, 'arguments matched, Math.sin differed on', differences);
}
