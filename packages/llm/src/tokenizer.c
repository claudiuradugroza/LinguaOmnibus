/* tokenizer.c - Byte-Pair Encoding (BPE) tokenizer
 *
 * Implements a minimal but functional BPE tokenizer:
 *   - Base vocabulary: 256 byte tokens (0..255)
 *   - Learns merges from training text (most frequent adjacent pair)
 *   - Encode: text -> token ids (with merge application)
 *   - Decode: token ids -> text
 *
 * Vocab size = 256 + num_merges. Default 256 merges -> 512 tokens.
 *
 * Compile: cc -O2 tokenizer.c -o libtokenizer.so -shared
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define BASE_VOCAB 256
#define MAX_MERGES 1024
#define MAX_VOCAB (BASE_VOCAB + MAX_MERGES)
#define MAX_SEQ 8192

static int num_merges = 0;
static int merge_left[MAX_MERGES];
static int merge_right[MAX_MERGES];
static int merge_result[MAX_MERGES]; /* new token id */

/* token string table for decoding */
static char *token_str[MAX_VOCAB];
static int token_len[MAX_VOCAB];

static int initialized = 0;

/* ---------- Init ---------- */
void bpe_init(void) {
    if (initialized) return;
    for (int i = 0; i < BASE_VOCAB; i++) {
        token_str[i] = (char *)malloc(2);
        token_str[i][0] = (char)i;
        token_str[i][1] = '\0';
        token_len[i] = 1;
    }
    for (int i = BASE_VOCAB; i < MAX_VOCAB; i++) {
        token_str[i] = NULL;
        token_len[i] = 0;
    }
    num_merges = 0;
    initialized = 1;
}

/* ---------- Training: learn merges from text ---------- */
/* Count frequency of adjacent token pairs in a token sequence. */
static void count_pairs(const int *toks, int n, int *counts) {
    /* counts is a flat [MAX_VOCAB * MAX_VOCAB] (sparse-ish but small enough) */
    for (int i = 0; i < n - 1; i++) {
        int a = toks[i], b = toks[i + 1];
        counts[a * MAX_VOCAB + b]++;
    }
}

void bpe_train(const char *text, int num_new_merges) {
    if (!initialized) bpe_init();
    int len = (int)strlen(text);
    if (len == 0) return;

    /* Start with byte tokens */
    int *toks = (int *)malloc(len * sizeof(int));
    for (int i = 0; i < len; i++) toks[i] = (unsigned char)text[i];
    int n = len;

    int target_merges = num_merges + num_new_merges;
    if (target_merges > MAX_MERGES) target_merges = MAX_MERGES;

    while (num_merges < target_merges && n > 1) {
        /* Count pairs */
        int *counts = (int *)calloc(MAX_VOCAB * MAX_VOCAB, sizeof(int));
        count_pairs(toks, n, counts);

        /* Find best pair */
        int best_a = -1, best_b = -1, best_count = 0;
        for (int a = 0; a < MAX_VOCAB; a++) {
            for (int b = 0; b < MAX_VOCAB; b++) {
                if (counts[a * MAX_VOCAB + b] > best_count) {
                    best_count = counts[a * MAX_VOCAB + b];
                    best_a = a;
                    best_b = b;
                }
            }
        }
        free(counts);

        if (best_count < 1 || best_a < 0) break;

        /* Create new token */
        int new_id = BASE_VOCAB + num_merges;
        merge_left[num_merges] = best_a;
        merge_right[num_merges] = best_b;
        merge_result[num_merges] = new_id;

        /* Build token string */
        int la = token_len[best_a];
        int lb = token_len[best_b];
        token_str[new_id] = (char *)malloc(la + lb + 1);
        memcpy(token_str[new_id], token_str[best_a], la);
        memcpy(token_str[new_id] + la, token_str[best_b], lb);
        token_str[new_id][la + lb] = '\0';
        token_len[new_id] = la + lb;

        num_merges++;

        /* Apply merge to sequence */
        int *new_toks = (int *)malloc(n * sizeof(int));
        int m = 0;
        int i = 0;
        while (i < n) {
            if (i < n - 1 && toks[i] == best_a && toks[i + 1] == best_b) {
                new_toks[m++] = new_id;
                i += 2;
            } else {
                new_toks[m++] = toks[i];
                i++;
            }
        }
        free(toks);
        toks = new_toks;
        n = m;
    }
    free(toks);
}

/* ---------- Encode ---------- */
/* Apply merges in order to convert text to token ids. */
int bpe_encode(const char *text, int *out_ids, int max_out) {
    if (!initialized) bpe_init();
    int len = (int)strlen(text);
    if (len == 0) return 0;

    /* Start with bytes */
    int *toks = (int *)malloc(len * sizeof(int));
    int n = len;
    for (int i = 0; i < len; i++) toks[i] = (unsigned char)text[i];

    /* Apply each merge */
    for (int mi = 0; mi < num_merges; mi++) {
        int a = merge_left[mi];
        int b = merge_right[mi];
        int r = merge_result[mi];
        int *new_toks = (int *)malloc(n * sizeof(int));
        int m = 0;
        int i = 0;
        while (i < n) {
            if (i < n - 1 && toks[i] == a && toks[i + 1] == b) {
                new_toks[m++] = r;
                i += 2;
            } else {
                new_toks[m++] = toks[i];
                i++;
            }
        }
        free(toks);
        toks = new_toks;
        n = m;
    }

    int count = n < max_out ? n : max_out;
    for (int i = 0; i < count; i++) out_ids[i] = toks[i];
    free(toks);
    return count;
}

/* ---------- Decode ---------- */
/* Convert token ids to text. Returns number of chars written. */
int bpe_decode(const int *ids, int n, char *out, int max_out) {
    if (!initialized) bpe_init();
    int pos = 0;
    for (int i = 0; i < n; i++) {
        int id = ids[i];
        if (id < 0 || id >= MAX_VOCAB || token_str[id] == NULL) continue;
        int tl = token_len[id];
        if (pos + tl >= max_out) break;
        memcpy(out + pos, token_str[id], tl);
        pos += tl;
    }
    out[pos] = '\0';
    return pos;
}

int bpe_vocab_size(void) { return BASE_VOCAB + num_merges; }
int bpe_num_merges(void) { return num_merges; }