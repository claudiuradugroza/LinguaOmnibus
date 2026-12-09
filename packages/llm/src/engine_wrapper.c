/* engine_wrapper.c — LO-friendly wrapper for engine.c
 *
 * Provides simple string-in/string-out functions that LO can call via FFI.
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Forward declarations from engine.c */
extern void train(const char* text);
extern int generate(const char* seed, int n, char* out);
extern int vocab_size(void);
extern void reset_model(void);

static char output_buf[4096];

/* LO-facing: train model on text from file. Returns 0 on success. */
int train_model(const char* path) {
    FILE* f = fopen(path, "r");
    if (!f) return -1;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz <= 0 || sz > 1000000) { fclose(f); return -1; }
    char* buf = (char*)malloc(sz + 1);
    if (!buf) { fclose(f); return -1; }
    fread(buf, 1, sz, f);
    buf[sz] = '\0';
    fclose(f);
    reset_model();
    train(buf);
    free(buf);
    return 0;
}

/* Generate text. Returns pointer to internal buffer (valid until next call). */
const char* generate_text(const char* seed, int n) {
    int ret = generate(seed, n, output_buf);
    if (ret != 0) return "Error: model not trained";
    return output_buf;
}

/* Get vocab size */
int get_vocab_size(void) { return vocab_size(); }