#include <stdint.h>
#include <stddef.h>
uint8_t *dfc_rust(int32_t op, const uint8_t *data, size_t n, size_t *len);
void dfc_drop(uint8_t *p, size_t n);
