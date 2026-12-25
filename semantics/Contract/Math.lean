/-
libm 0.2.16 over the exact binary64 operations. Constants are their bits.
Origin: FreeBSD msun (s_atan, e_atan2, e_log, e_exp, e_pow).
Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
Developed at SunPro / SunSoft, a Sun Microsystems, Inc. business.
Copyright (C) 2004 by Sun Microsystems, Inc. All rights reserved.
Permission to use, copy, modify, and distribute this software is freely
granted, provided that this notice is preserved.
-/
import Contract.Binary64

namespace Contract.F64

private def hi (x : F64) : Nat := (x.word >>> 32) &&& 0x7fffffff
private def cut (x : F64) := ofBits (x.bits &&& 0xffffffff00000000)
private def abs (x : F64) := if x.sign then -x else x
private def integer (i : Int) := ofScaled (i * 2^1074) false
private def half := ofBits 0x3fe0000000000000
private def pi := ofBits 0x400921fb54442d18
private def lnHi := ofBits 0x3fe62e42fee00000
private def lnLo := ofBits 0x3dea39ef35793c76
private def invLn := ofBits 0x3ff71547652b82fe

private def poly (x : F64) (cs : List UInt64) : F64 :=
  cs.foldr (fun c y => ofBits c + x*y) 0

private def atan (x : F64) : F64 := Id.run do
  let h := hi x
  if h ≥ 0x44100000 then return pi / 2
  if h < 0x3e400000 then return x
  let (t, a, l) : F64 × F64 × F64 :=
    if h < 0x3fdc0000 then (x, 0, 0)
    else if h < 0x3fe60000 then
      ((2*x-1)/(2+x), ofBits 0x3fddac670561bb4f, ofBits 0x3c7a2b7f222f65e2)
    else if h < 0x3ff30000 then ((x-1)/(x+1), pi/4, ofBits 0x3c81a62633145c07)
    else if h < 0x40038000 then
      ((x-(1+half))/(1+(1+half)*x), ofBits 0x3fef730bd281f69b, ofBits 0x3c7007887af0cbbd)
    else (-1/x, pi/2, ofBits 0x3c91a62633145c07)
  let z := t*t
  let w := z*z
  let odd := z * poly w [0x3fd555555555550d, 0x3fc24924920083ff,
    0x3fb745cdc54c206e, 0x3fb10d66a0d03d51, 0x3fa97b4b24760deb, 0x3f90ad3ae322da11]
  let even := w * poly w [0xbfc999999998ebc4, 0xbfbc71c6fe231671, 0xbfb3b0f2af749a6d,
    0xbfadde2d52defd9a, 0xbfa2b4442c6a6c2f]
  let s := t * (odd + even)
  return if a == 0 then t-s else a-(s-l-t)

def atan2 (y x : F64) : F64 := Id.run do
  let signed := fun z : F64 => if y.sign then -z else z
  if x.isNaN || y.isNaN then return nan
  if y == 0 then return if x.sign then signed pi else y
  if x == 0 then return signed (pi/2)
  if x.isInf then
    if y.isInf then return signed (if x.sign then 3*pi/4 else pi/4)
    return signed (if x.sign then pi else 0)
  if hi x + 0x4000000 < hi y || y.isInf then return signed (pi/2)
  let z := if x.sign && hi y + 0x4000000 < hi x then 0 else atan (abs (y/x))
  return signed (if x.sign then pi - (z - ofBits 0x3ca1a62633145c07) else z)

private def expPoly (x : F64) : F64 :=
  let z := x*x
  x - z * poly z [0x3fc555555555553e, 0xbf66c16c16bebd93, 0x3f11566aaf25de2c,
    0xbebbbd41c5d26bf1, 0x3e66376972bea4d0]

def exp (x : F64) : F64 := Id.run do
  if x.isNaN then return nan
  if x > ofBits 0x40862e42fefa39ef then return posInf
  if x < ofBits 0xc0874910d52d3051 then return 0
  if hi x ≤ 0x3e300000 then return 1+x
  let k : Int := if hi x ≤ 0x3fd62e42 then 0 else if hi x < 0x3ff0a2b2 then
    (if x.sign then -1 else 1)
    else (invLn*x + (if x.sign then -half else half)).scaled.tdiv (2^1074)
  let a := x - integer k * lnHi
  let l := integer k * lnLo
  let t := a-l
  let c := expPoly t
  return scale (1 + (t*c/(2-c) - l + a)) k

def log (x : F64) : F64 := Id.run do
  if x == 0 then return inf true
  if x.sign || x.isNaN then return nan
  if x.isInf then return x
  let shift := if x.bexp == 0 then 54 else 0
  let u := scale x shift
  let e : Nat := (hi u + 0x95f62) / 2^20
  let k := integer ((e : Int) - 1023 - shift)
  let f := scale u (1023 - (e : Int)) - 1
  let q := half*f*f
  let s := f/(2+f)
  let z := s*s
  let w := z*z
  let a := w * poly w [0x3fd999999997fa04, 0x3fcc71c51d8e78af, 0x3fc39a09d078c69f]
  let b := z * poly w [0x3fe5555555555593, 0x3fd2492494229359, 0x3fc7466496cb03de, 0x3fc2f112df3e5244]
  return s*(q+(b+a)) + k*lnLo - q + f + k*lnHi

/-- High and low parts of log₂(a), including the near-one expansion for
large exponents. The low part contributes to the final rounding after
multiplication by the exponent. -/
private def logParts (a : F64) (large : Bool) : F64 × F64 := Id.run do
  if large then
    let t := a-1
    let w := t*t*(half - t*(ofBits 0x3fd5555555555555 - t/4))
    let u := ofBits 0x3ff7154760000000*t
    let v := t*ofBits 0x3e54ae0bf85ddf44 - w*invLn
    let h := cut (u+v)
    return (h, v-(h-u))
  let shift := if a.bexp == 0 then 53 else 0
  let x := scale a shift
  let j := x.frac >>> 32
  let k := j > 0x3988e && j < 0xbb67a
  let e := (x.bexp : Int) - (if j ≥ 0xbb67a then 1022 else 1023)
  let n := integer (e-shift)
  let a := scale x (-e)
  let b := if k then 1+half else 1
  let dp := if k then ofBits 0x3fe2b80340000000 else 0
  let u := a-b
  let v := 1/(a+b)
  let s := u*v
  let sh := cut s
  let th := ofBits (UInt64.ofNat ((((hi a >>> 1) ||| 0x20000000) + (if k then 0xc0000 else 0x80000)) <<< 32))
  let sl := v*((u-sh*th)-sh*(a-(th-b)))
  let z := s*s
  let r := z*z * poly z [0x3fe3333333333303, 0x3fdb6db6db6fabff, 0x3fd55555518f264d,
    0x3fd17460a91d4101, 0x3fcd864a93c9db65, 0x3fca7e284a454eef] + sl*(sh+s)
  let t := cut (3+sh*sh+r)
  let p := sh*t
  let q := sl*t+(r-((t-3)-sh*sh))*s
  let ph := cut (p+q)
  let pl := q-(ph-p)
  let zh := ofBits 0x3feec709e0000000*ph
  let zl := ofBits 0xbe3e2fe0145b01f5*ph + pl*ofBits 0x3feec709dc3a03fd +
    (if k then ofBits 0x3e4cfdeb43cfd006 else 0)
  let h := cut (zh+zl+dp+n)
  return (h, zl-(((h-n)-dp)-zh))

def pow (x y : F64) : F64 := Id.run do
  if y == 0 || x == 1 then return 1
  if x.isNaN || y.isNaN then return nan
  let a := abs x
  let grows := decide (a > 1) == decide (y > 0)
  if y.isInf then return if a == 1 then 1 else if grows then posInf else 0
  if y == 1 then return x
  if y == -1 then return 1/x
  if y == 2 then return x*x
  if y == half && x > 0 then return x.sqrt
  let odd := x.sign && y.mag % (2^1075) == 2^1074
  let signed := fun v : F64 => if odd then -v else v
  if a == 0 || a.isInf then return signed (if y.sign then 1/a else a)
  if x.sign && y.floor != y then return nan
  if a == 1 then return signed 1
  let large := hi y > 0x41e00000
  if large && (hi y > 0x43f00000 || hi a < 0x3fefffff || hi a > 0x3ff00000) then
    return signed (if grows then posInf else 0)
  let (h, l) := logParts a large
  let p := cut y * h
  let q := (y-cut y)*h + y*l
  let z := p+q
  if z > 1024 || (z == 1024 && q + ofBits 0x3c971547652b82fe > z-p) then return signed posInf
  if z < -1075 || (z == -1075 && q ≤ z-p) then return signed 0
  let m := if hi z > 0x3fe00000 then (abs z).jsRound.toNat else 0
  let n : Int := if z.sign then -(m : Int) else m
  let p := p - integer n
  let t := cut (q+p)
  let u := t*ofBits 0x3fe62e4300000000
  let v := (q-(t-p))*ofBits 0x3fe62e42fefa39ef + t*ofBits 0xbe205c610ca86c39
  let r := u+v
  let w := v-(r-u)
  let c := expPoly r
  return signed (scale (1-(r*c/(c-2)-(w+r*w)-r)) n)

end Contract.F64
