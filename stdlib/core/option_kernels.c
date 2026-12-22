/* option<T> / result<T, E> runtime kernels, shared by the C and LLVM backends.
 *
 * Representation: 0 = None, otherwise a pointer to
 * { int32_t tag; int32_t pad; int64_t payload } with tag 0 = None/Err,
 * 1 = Some/Ok.
 */

#include <stdint.h>
#include <stdlib.h>

/* Box with an explicit descriptor for the payload word. */
int64_t lo_box_typed(int32_t tag, int64_t payload, uint32_t map) {
    int64_t* p = (int64_t*)lo_alloc_typed(16, 8, map);
    if (!p) return 0;
    ((int32_t*)p)[0] = tag;
    ((int32_t*)p)[1] = 0;
    p[1] = payload;
    return (int64_t)(intptr_t)p;
}

int64_t lo_box(int32_t tag, int64_t payload) {
    return lo_box_typed(tag, payload, 0);
}
