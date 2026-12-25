// libm 0.2.16, FreeBSD msun (e_log).
function $log(x){
  if(x===0)return -Infinity;
  if(x<0)return NaN;
  if(!Number.isFinite(x))return x;
  const sub=x<2**-1022;
  if(sub)x*=2**54;
  const d=new DataView(new ArrayBuffer(8)),u=$high(x,d)+0x95f62,k=(u>>>20)-1023;
  d.setUint32(0,(u&0xfffff)+0x3fe6a09e);
  const f=d.getFloat64(0)-1,q=.5*f*f,s=f/(2+f),z=s*s,w=z*z,
    a=w*(.3999999999940942+w*(.22222198432149784+w*.15313837699209373)),
    b=z*(.6666666666666735+w*(.2857142874366239+w*(.1818357216161805+w*.14798198605116586))),
    n=k-(sub?54:0);
  return s*(q+(b+a))+n*1.9082149292705877e-10-q+f+n*.6931471803691238
}
