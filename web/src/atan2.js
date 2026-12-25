// libm 0.2.16, FreeBSD msun (e_atan2 and s_atan).
function $atan2(y,x){
  if(x!==x||y!==y)return NaN;
  const p=Math.PI,g=y<0||Object.is(y,-0)?-1:1,m=x<0||Object.is(x,-0);
  if(!y)return m?g*p:y;
  if(!x)return g*p/2;
  const ay=Math.abs(y),ax=Math.abs(x);
  if(ax===Infinity)return ay===Infinity?m?g*3*p/4:g*p/4:m?g*p:g*0;
  const d=new DataView(new ArrayBuffer(8)),a=$high(x,d),b=$high(y,d);
  if(a+0x4000000<b||ay===Infinity)return g*p/2;
  const z=m&&b+0x4000000<a?0:atan(ay/ax);
  return g*(m?p-(z-1.2246467991473532e-16):z);

  function atan(t){
    const h=$high(t,d);
    if(h>=0x44100000)return p/2;
    if(h<0x3e400000)return t;
    let hi=0,lo=0;
    if(h>=0x3fdc0000){
      [t,hi,lo]=h<0x3fe60000?[(2*t-1)/(2+t),.4636476090008061,2.2698777452961687e-17]:
        h<0x3ff30000?[(t-1)/(t+1),p/4,3.061616997868383e-17]:
        h<0x40038000?[(t-1.5)/(1+1.5*t),.982793723247329,1.3903311031230998e-17]:
        [-1/t,p/2,6.123233995736766e-17]
    }
    const z=t*t,w=z*z,
      odd=z*(.3333333333333293+w*(.14285714272503466+w*(.09090887133436507+
        w*(.06661073137387531+w*(.049768779946159324+w*.016285820115365782))))),
      even=w*(-.19999999999876483+w*(-.11111110405462356+w*(-.0769187620504483+
        w*(-.058335701337905735+w*-.036531572744216916)))),
      s=t*(odd+even);
    return hi?hi-(s-lo-t):t-s
  }
}
