const samples = [0.069431844, 0.330009478, 0.669990522, 0.930568156];
const weights = [0.173927423, 0.326072577, 0.326072577, 0.173927423];

// The circular, equal-radius case of coverage() in uniform/src/page.wgsl.
export function cornerCoverage(radius, x, y) {
  if (x >= radius || y >= radius) return 255;
  if (x > y) [x, y] = [y, x];
  let area = 0;
  for (let i = 0; i < samples.length; i++) {
    const reach = Math.max(0, (radius - y - samples[i]) / radius);
    const inset = radius * (1 - Math.sqrt(1 - reach * reach));
    area += weights[i] * Math.max(0, x + 1 - Math.max(x, inset));
  }
  return Math.floor(area * 255 + 0.501953125);
}
