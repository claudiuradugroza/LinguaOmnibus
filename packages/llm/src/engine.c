/* engine.c — Minimal char-level language model for Lingua Omnibus
 *
 * A tiny bigram model: learns character transition probabilities
 * from input text and generates new text. Not a transformer, but
 * demonstrates end-to-end: file I/O → training → generation.
 *
 * Compile: cc -O2 -shared -o libllm.so engine.c  (Linux)
 *          cl /O2 /LD engine.c                    (Windows)
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define VOCAB 256
#define CTX 4

static float counts[VOCAB][VOCAB];
static int trained = 0;

/* Train on text: build bigram transition counts */
void train(const char* text) {
    int len = (int)strlen(text);
    for (int i = 0; i < len - 1; i++) {
        unsigned char a = (unsigned char)text[i];
        unsigned char b = (unsigned char)text[i+1];
        counts[a][b] += 1.0f;
    }
    trained = 1;
}

/* Normalize counts to probabilities */
static void normalize(void) {
    for (int a = 0; a < VOCAB; a++) {
        float sum = 0.0f;
        for (int b = 0; b < VOCAB; b++) sum += counts[a][b];
        if (sum > 0) {
            for (int b = 0; b < VOCAB; b++) counts[a][b] /= sum;
        } else {
            for (int b = 0; b < VOCAB; b++) counts[a][b] = 1.0f / VOCAB;
        }
    }
}

/* Generate text: start from seed char, generate n chars */
int generate(const char* seed, int n, char* out) {
    if (!trained) return -1;
    normalize();
    int len = (int)strlen(seed);
    if (len == 0) return -1;
    /* Copy seed to output */
    strcpy(out, seed);
    int pos = len;
    unsigned char cur = (unsigned char)seed[len-1];
    /* Simple RNG (LCG) */
    unsigned int rng = 12345;
    for (int i = 0; i < n && pos < 4095; i++) {
        /* Sample next char from distribution */
        float r = (float)(rng & 0xFFFF) / 65536.0f;
        rng = rng * 1103515245 + 12345;
        float cum = 0.0f;
        int next = 0;
        for (int b = 0; b < VOCAB; b++) {
            cum += counts[cur][b];
            if (r < cum) { next = b; break; }
        }
        if (next == '\n' && i > 0 && out[pos-1] == '\n') break;
        out[pos++] = (char)next;
        cur = (unsigned char)next;
    }
    out[pos] = '\0';
    return 0;
}

/* Get vocab size */
int vocab_size(void) { return VOCAB; }

/* Reset model */
void reset_model(void) {
    memset(counts, 0, sizeof(counts));
    trained = 0;
}