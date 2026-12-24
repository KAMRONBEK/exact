#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

size_t exact_share_handle(const uint8_t *ibc, size_t length, const char *name, const char *field,
                          const uint8_t *text, size_t count, uint64_t timeout_ms,
                          uint8_t *message, size_t capacity, bool *done);
