// libm 0.2.16, FreeBSD msun (s_sin, s_cos, k_sin, k_cos, e_rem_pio2, k_rem_pio2).
/* Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved. Developed at SunPro / SunSoft, a Sun Microsystems, Inc. business. Permission to use, copy, modify, and distribute this software is freely granted, provided that this notice is preserved. */

// Keep the order of operations. The runner rounds after each one.
const $trig=(()=>{
  const d=new DataView(new ArrayBuffer(8)),
    H=x=>(
      d.setFloat64(0,x),
      d.getUint32(0)&0x7fffffff
    );

  function kS(x,y,t){
    const z=x*x,
      w=z*z,
      v=z*x,
      s=-0.16666666666666632,
      r=0.00833333333332249+z*(-0.0001984126982985795+z*2.7557313707070068e-6)
        +z*w*(-2.5050760253406863e-8+z*1.58969099521155e-10);
    return t?x-((z*(.5*y-v*r)-y)-v*s):x+v*(s+z*r)
  }

  function kC(x,y){
    const z=x*x,
      w=z*z,
      h=.5*z,
      o=1-h,
      r=z*(0.0416666666666666+z*(-0.001388888888887411+z*2.480158728947673e-5))
        +w*w*(-2.7557314351390663e-7+z*(2.087572321298175e-9+z*-1.1359647557788195e-11));
    return o+(((1-o)-h)+(z*r-x*y))
  }

  // The first 66 24-bit words of 2/pi cover the entire binary64 range.
  const P=[1.570796251296997,7.549789415861596e-8,5.390302529957765e-15,3.282003415807913e-22,1.270655753080676e-29];
  const T="A2F9836E4E441529FC2757D1F534DDC0DB6295993C439041FE5163ABDEBBC561B7246E3A424DD2E006492EEA09D1921CFE1DEB1CB129A73EE88235F52EBB4484E99C7026B45F7E413991D639835339F49C845F8BBDF9283B1FF897FFDE05980FEF2F118B5A0A6D1F6D367ECF27CB09B74F463F669E5FEA2D7527BAC7EBE5F17B3D0739F78A5292EA6BFB5FB11F8D5D0856033046FC7B6BABF0CFBC209AF4361DA9E391615EE61B086599855F14A068408DFFD8804D73273106061556CA73A8C960E27BC08C6B";
  const S=2**24;

  // k_rem_pio2 at precision 1. Extend the product when cancellation consumes its low bits.
  function big(x,e0){
    const jx=x.length-1,
      ip=j=>j<0?0:parseInt(T.slice(j*6,j*6+6),16),
      jv=Math.max(0,(e0-3)/24|0);
    let q0=e0-24*(jv+1),
      jz=4,
      z,n,ih,iq,i,w,
      q=[];
    const fill=i=>{
      let s=0;
      for(let j=0;j<=jx;j++)s+=x[j]*ip(jv+i-j);
      q[i]=s
    };
    for(i=0;i<5;i++)fill(i);
    for(;;){
      iq=[];
      z=q[jz];
      for(let j=jz;j>0;j--){
        w=z/S|0;
        iq.push(z-S*w|0);
        z=q[j-1]+w
      }
      z*=2**q0;
      z-=8*Math.floor(z*.125);
      n=z|0;
      z-=n;
      ih=0;
      if(q0>0){
        i=iq[jz-1]>>24-q0;
        n+=i;
        iq[jz-1]-=i<<24-q0;
        ih=iq[jz-1]>>23-q0
      }else if(!q0)ih=iq[jz-1]>>23;
      else if(z>=.5)ih=2;
      if(ih>0){
        n++;
        let c=0;
        for(i=0;i<jz;i++){
          const j=iq[i];
          if(c)iq[i]=0xffffff-j;
          else if(j){
            c=1;
            iq[i]=S-j
          }
        }
        if(q0==1)iq[jz-1]&=0x7fffff;
        if(q0==2)iq[jz-1]&=0x3fffff;
        if(ih==2){
          z=1-z;
          if(c)z-=2**q0
        }
      }
      if(z||iq.slice(4).some(v=>v))break;
      let k=1;
      while(!iq[4-k])k++;
      for(i=jz+1;i<=jz+k;i++)fill(i);
      jz+=k
    }
    if(!z){
      do{
        jz--;
        q0-=24
      }while(!iq[jz])
    }else{
      z*=2**-q0;
      if(z>=S){
        w=z/S|0;
        iq[jz]=z-S*w|0;
        jz++;
        q0+=24;
        iq[jz]=w
      }else iq[jz]=z|0
    }
    w=2**q0;
    for(i=jz;i>=0;i--){
      q[i]=w*iq[i];
      w/=S
    }
    const f=[];
    for(i=jz;i>=0;i--){
      let s=0;
      for(let k=0;k<=4&&k<=jz-i;k++)s+=P[k]*q[i+k];
      f[jz-i]=s
    }
    let a=0;
    for(i=jz;i>=0;i--)a+=f[i];
    let b=f[0]-a;
    for(i=1;i<=jz;i++)b+=f[i];
    return ih?[n&7,-a,-b]:[n&7,a,b]
  }

  // x = n*pi/2 + y + tail. The low two bits of n select the kernel and sign.
  function red(x,h){
    const A=1.5707963267341256,
      B=6.077100506506192e-11,
      s=x<0?-1:1;
    if(h<=0x401c463b&&(h&0xfffff)!=0x921fb&&h!=0x4012d97c){
      const n=s*(h<=0x4002d97c?1:h<=0x400f6a7a?2:h<=0x4015fdbc?3:4),
        z=x-n*A,
        y=z-n*B;
      return[n,y,(z-y)-n*B]
    }
    if(h<0x413921fb){
      const I=6755399441055744,
        f=x*0.6366197723675814+I-I,
        e=h>>20;
      let r=x-f*A,
        w=f*B,
        y=r-w,
        t;
      if(e-(H(y)>>20)>16){
        t=r;
        w=f*6.077100506303966e-11;
        r=t-w;
        w=f*2.0222662487959506e-21-((t-r)-w);
        y=r-w;
        if(e-(H(y)>>20)>49){
          t=r;
          w=f*2.0222662487111665e-21;
          r=t-w;
          w=f*8.4784276603689e-32-((t-r)-w);
          y=r-w
        }
      }
      return[f,y,(r-y)-w]
    }
    d.setFloat64(0,x);
    d.setUint32(0,h&0xfffff|0x41600000);
    let z=d.getFloat64(0);
    const t=[];
    for(let i=0;i<2;i++){
      t[i]=z|0;
      z=(z-t[i])*S
    }
    t[2]=z;
    while(!t[t.length-1])t.pop();
    const r=big(t,(h>>20)-1046);
    return s<0?r.map(v=>-v):r
  }
  return {H,kS,kC,red}
})();
