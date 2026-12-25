// libm 0.2.16, FreeBSD msun (e_exp and e_pow).
/* Copyright (C) 2004 by Sun Microsystems, Inc. All rights reserved. Permission to use, copy, modify, and distribute this software is freely granted, provided that this notice is preserved. */
function $expPoly(x){
  const z=x*x;
  return x-z*(.16666666666666602+z*(-.0027777777777015593+z*(.00006613756321437934+
    z*(-.0000016533902205465252+z*4.1381367970572385e-8))))
}
// Keep both scale factors normal so only the last multiplication can underflow.
function $scale(y,k){
  return k>1023?y*2*2**1023:k<-1022?y*2**(k+969)*2**-969:y*2**k
}
