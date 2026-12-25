#include <stddef.h>
#include <stdint.h>

/// A status of 0 is the first call. The outcome is 0 for refused, 1 for done and 2 for send.
size_t exact_share_handle(const uint8_t *ibc, size_t length, const char *name, const char *field,
                          const uint8_t *text, size_t count, uint64_t timeout_ms,
                          uint16_t status, const uint8_t *body, size_t size,
                          uint8_t *reply, size_t capacity, uint8_t *outcome);
