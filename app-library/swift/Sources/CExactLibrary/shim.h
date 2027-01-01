#include "../../../abi/include/exact_library.h"

#ifdef __wasm__
__attribute__((import_module("exact"), import_name("read")))
int32_t exact_wasm_read(uint64_t handle, size_t from, size_t length, uint8_t *into);

__attribute__((import_module("exact"), import_name("wake")))
void exact_wasm_wake(uint64_t opening);
#endif
