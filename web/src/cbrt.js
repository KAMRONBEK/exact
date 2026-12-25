function $cbrt(x){
  if(!x||!Number.isFinite(x))return x;
  // Scale by a power of eight so the integer cube root has 54 bits.
  const a=Math.abs(x),sub=a<2**-1022,d=new DataView(new ArrayBuffer(8));
  d.setFloat64(0,sub?a*2**54:a);
  const e=(d.getUint32(0)>>20)-1075-(sub?54:0),
    k=Math.floor((e-107)/3),
    m=((d.getBigUint64(0)&((1n<<52n)-1n))|(1n<<52n))<<BigInt(e-3*k);
  // Correct the estimate exactly. The extra bit distinguishes a midpoint
  // from a value just above it when Number rounds to 53 bits.
  let n=BigInt(Math.round(Math.cbrt(Number(m))));
  while(n*n*n>m)n--;
  while((n+1n)**3n<=m)n++;
  return Math.sign(x)*Number(2n*n+(n*n*n<m?1n:0n))*2**(k-1)
}
