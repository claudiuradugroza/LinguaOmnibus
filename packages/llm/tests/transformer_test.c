/* transformer_test.c - gradient check + training sanity for transformer.c
 *
 * Build (from the repository root):
 *   clang -O2 packages/llm/src/transformer.c packages/llm/tests/transformer_test.c
 *       -o packages/llm/tests/transformer_test
 *   ./packages/llm/tests/transformer_test
 */

#include <stdio.h>

extern int transformer_init(int dim, int n_heads, int n_kv_heads, int n_layers,
                            int seq_len, int vocab);
extern int transformer_self_test(void);

int main(void) {
    /* Tiny config so the finite-difference check is cheap. */
    if (transformer_init(8, 2, 2, 1, 4, 256) != 0) {
        fprintf(stderr, "init failed\n");
        return 2;
    }
    int rc = transformer_self_test();
    if (rc != 0) {
        fprintf(stderr, "SELF-TEST FAILED (%d)\n", rc);
        return 1;
    }
    fprintf(stderr, "SELF-TEST PASSED\n");
    return 0;
}
