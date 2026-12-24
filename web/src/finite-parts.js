function $finite(value,name){if(Array.isArray(value))for(const part of value)$finite(part,name);return finite(value,name);}
