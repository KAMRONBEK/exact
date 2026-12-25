function $high(x,d=new DataView(new ArrayBuffer(8))){
  d.setFloat64(0,x);
  return d.getUint32(0)&0x7fffffff
}
