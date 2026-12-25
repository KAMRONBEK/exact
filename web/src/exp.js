function $exp(x){
  if(x>709.782712893384)return Infinity;
  if(x<-745.1332191019411)return 0;
  const h=$high(x);
  if(h<=0x3e300000)return 1+x;
  let k=0,a=x,l=0;
  if(h>0x3fd62e42){
    k=h>=0x3ff0a2b2?Math.trunc(1.4426950408889634*x+(x<0?-.5:.5)):Math.sign(x);
    a=x-k*.6931471803691238;
    l=k*1.9082149292705877e-10;
    x=a-l
  }
  const c=$expPoly(x);
  return $scale(1+(x*c/(2-c)-l+a),k)
}
