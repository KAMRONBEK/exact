function clockDelay(ms) {
  const whole = Math.max(1, Math.ceil(ms));
  if (!Number.isFinite(ms) || whole > 4294967295)
    throw Error('TaskInterval: use a finite delay of at most 4294967295 ms');
  return whole;
}
