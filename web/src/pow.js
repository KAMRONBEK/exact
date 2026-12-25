// libm 0.2.16, FreeBSD msun (e_pow). Keep both parts of log2 until after
// multiplication by the exponent. Rounding the logarithm first loses bits.
function $pow(x,y){
  if(y===0||x===1)return 1;
  if(x!==x||y!==y)return NaN;
  let a=Math.abs(x);
  if(!Number.isFinite(y))return a===1?1:(a>1)===(y>0)?Infinity:0;
  if(y===1)return x;
  if(y===-1)return 1/x;
  if(y===2)return x*x;
  if(y===.5&&x>0)return Math.sqrt(x);
  const sign=(x<0||Object.is(x,-0))&&Math.abs(y%2)===1?-1:1;
  if(!a||a===Infinity)return sign*(y<0?1/a:a);
  if(x<0&&!Number.isInteger(y))return NaN;
  if(a===1)return sign;
  const d=new DataView(new ArrayBuffer(8)),cut=v=>{
    d.setFloat64(0,v);
    d.setUint32(4,0);
    return d.getFloat64(0)
  };
  let h=$high(a,d),hi,lo;
  const iy=$high(y,d);
  if(iy>0x41e00000){
    if(iy>0x43f00000||h<0x3fefffff||h>0x3ff00000)return (a>1)===(y>0)?sign*Infinity:sign*0;
    const t=a-1,w=t*t*(.5-t*(1/3-t*.25)),
      u=1.4426950216293335*t,v=t*1.9259629911266175e-8-w*1.4426950408889634;
    hi=cut(u+v);
    lo=v-(hi-u)
  }else{
    const sub=h<0x100000;
    if(sub){
      a*=2**53;
      h=$high(a,d)
    }
    const j=h&0xfffff,k=j>0x3988e&&j<0xbb67a,
      ix=j+(j>=0xbb67a?0x3fe00000:0x3ff00000),
      n=(h>>20)-(ix>>20)-(sub?53:0),b=k?1.5:1,dp=k?.5849624872207642:0;
    // Replace the exponent directly. The divisor 2^1024 would overflow.
    d.setFloat64(0,a);
    d.setUint32(0,ix);
    a=d.getFloat64(0);
    const u=a-b,v=1/(a+b),s=u*v,sh=cut(s);
    d.setUint32(0,((ix>>1)|0x20000000)+(k?0xc0000:0x80000));
    d.setUint32(4,0);
    const th=d.getFloat64(0),
      sl=v*((u-sh*th)-sh*(a-(th-b))),z=s*s,
      r=z*z*(.5999999999999946+z*(.4285714285785502+z*(.33333332981837743+
        z*(.272728123808534+z*(.23066074577556175+z*.20697501780033842)))))+sl*(sh+s),
      t=cut(3+sh*sh+r),p=sh*t,q=sl*t+(r-((t-3)-sh*sh))*s,
      ph=cut(p+q),pl=q-(ph-p),zh=.9617967009544373*ph,
      zl=-7.028461650952758e-9*ph+pl*.9617966939259756+(k?1.350039202129749e-8:0);
    hi=cut(zh+zl+dp+n);
    lo=zl-(((hi-n)-dp)-zh)
  }
  const yh=cut(y),l=(y-yh)*hi+y*lo,p=yh*hi,z=l+p;
  if(z>1024||z===1024&&l+8.008566259537294e-17>z-p)return sign*Infinity;
  if(z< -1075||z===-1075&&l<=z-p)return sign*0;
  const n=$high(z,d)>0x3fe00000?Math.sign(z)*Math.round(Math.abs(z)):0,
    h1=p-n,t=cut(l+h1),u=t*.6931471824645996,
    v=(l-(t-h1))*.6931471805599453-t*1.904654299957768e-9,
    r=u+v,w=v-(r-u),c=$expPoly(r);
  return sign*$scale(1-(r*c/(c-2)-(w+r*w)-r),n)
}
