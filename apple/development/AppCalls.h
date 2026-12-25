#include <stddef.h>
#include <stdbool.h>
#include <stdint.h>
void *exact_app_calls_create(void);
void exact_app_calls_free(void *);
bool exact_app_calls_released(void *, void *);
const uint8_t *exact_app_calls_exchange(void *, void *, const uint8_t *, size_t, bool, size_t *);
