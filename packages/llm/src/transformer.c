/* transformer.c - A minimal but real transformer inference engine
 *
 * Implements a Llama-style decoder-only transformer:
 *   - RMSNorm
 *   - Rotary Positional Embeddings (RoPE)
 *   - Grouped-Query Attention (GQA) with KV cache
 *   - SwiGLU feed-forward network
 *   - Final RMSNorm + linear lm_head
 *
 * Char-level tokenizer (vocab 256) for demonstration. Weights are
 * initialized with small random values so the model runs end-to-end
 * without external weight files. A real deployment would load GGUF/
 * safetensors weights via transformer_load_weights().
 *
 * Compile: cc -O2 -march=native transformer.c -o libtransformer.so -shared -lm
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

/* ---------- Model config ---------- */
typedef struct {
    int vocab;
    int dim;
    int n_heads;
    int n_kv_heads;
    int n_layers;
    int seq_len;
    int head_dim;
    int kv_dim;
} Config;

static Config CFG;
static int initialized = 0;

/* ---------- Weight storage ---------- */
/* Per-layer weights */
typedef struct {
    float *wq;   /* [dim, dim] */
    float *wk;   /* [kv_dim, dim] */
    float *wv;   /* [kv_dim, dim] */
    float *wo;   /* [dim, kv_dim] */
    float *w1;   /* FFN gate [ffn, dim] */
    float *w2;   /* FFN down  [dim, ffn] */
    float *w3;   /* FFN up    [ffn, dim] */
    float *rms_att; /* [dim] */
    float *rms_ffn; /* [dim] */
} LayerWeights;

static LayerWeights *layers;
static float *tok_emb;   /* [vocab, dim] */
static float *rms_final; /* [dim] */
static float *lm_head;   /* [vocab, dim] (tied to tok_emb in many models) */

/* ---------- KV cache ---------- */
static float *k_cache; /* [n_layers, seq_len, kv_dim] */
static float *v_cache; /* [n_layers, seq_len, kv_dim] */
static int cache_len = 0;

/* ---------- Activations ---------- */
static float *x;        /* [dim] current hidden state */
static float *xb;       /* [dim] */
static float *xb2;      /* [dim] */
static float *hb;       /* [ffn] */
static float *hb2;      /* [ffn] */
static float *q;        /* [dim] */
static float *k;        /* [kv_dim] */
static float *v;        /* [kv_dim] */
static float *att;      /* [n_heads, seq_len] */
static float *logits;   /* [vocab] */

static int ffn_dim;

/* ---------- RNG (deterministic init) ---------- */
static unsigned int rng_state = 42;
static float randf(void) {
    rng_state = rng_state * 1103515245u + 12345u;
    return ((rng_state >> 16) & 0x7fff) / 32768.0f - 0.5f;
}
static void randn(float *w, int n, float scale) {
    for (int i = 0; i < n; i++) w[i] = randf() * scale;
}

/* ---------- Math helpers ---------- */
static void rmsnorm(float *out, const float *in, const float *w, int n) {
    float ss = 0.0f;
    for (int i = 0; i < n; i++) ss += in[i] * in[i];
    ss = 1.0f / sqrtf(ss / n + 1e-5f);
    for (int i = 0; i < n; i++) out[i] = in[i] * ss * w[i];
}

static void softmax(float *x, int n) {
    float m = x[0];
    for (int i = 1; i < n; i++) if (x[i] > m) m = x[i];
    float s = 0.0f;
    for (int i = 0; i < n; i++) { x[i] = expf(x[i] - m); s += x[i]; }
    for (int i = 0; i < n; i++) x[i] /= s;
}

static void matvec(float *out, const float *W, const float *in, int rows, int cols) {
    /* Threshold: only parallelize for sufficiently large matrices. */
    if (rows >= 64) {
#ifdef _OPENMP
        #pragma omp parallel for schedule(static)
#endif
        for (int i = 0; i < rows; i++) {
            float s = 0.0f;
            for (int j = 0; j < cols; j++) s += W[i * cols + j] * in[j];
            out[i] = s;
        }
    } else {
        for (int i = 0; i < rows; i++) {
            float s = 0.0f;
            for (int j = 0; j < cols; j++) s += W[i * cols + j] * in[j];
            out[i] = s;
        }
    }
}

static void rope(float *q, float *k, int pos, int head_dim, int n_heads, int n_kv_heads) {
    for (int h = 0; h < n_heads; h++) {
        for (int i = 0; i < head_dim; i += 2) {
            float freq = 1.0f / powf(10000.0f, (float)i / (float)head_dim);
            float angle = pos * freq;
            float c = cosf(angle), s = sinf(angle);
            float q0 = q[h * head_dim + i];
            float q1 = q[h * head_dim + i + 1];
            q[h * head_dim + i]     = q0 * c - q1 * s;
            q[h * head_dim + i + 1] = q0 * s + q1 * c;
        }
    }
    for (int h = 0; h < n_kv_heads; h++) {
        for (int i = 0; i < head_dim; i += 2) {
            float freq = 1.0f / powf(10000.0f, (float)i / (float)head_dim);
            float angle = pos * freq;
            float c = cosf(angle), s = sinf(angle);
            float k0 = k[h * head_dim + i];
            float k1 = k[h * head_dim + i + 1];
            k[h * head_dim + i]     = k0 * c - k1 * s;
            k[h * head_dim + i + 1] = k0 * s + k1 * c;
        }
    }
}

/* ---------- Init ---------- */
void transformer_init(int dim, int n_heads, int n_kv_heads, int n_layers, int seq_len, int vocab) {
    CFG.dim = dim;
    CFG.n_heads = n_heads;
    CFG.n_kv_heads = n_kv_heads;
    CFG.n_layers = n_layers;
    CFG.seq_len = seq_len;
    CFG.vocab = vocab;
    CFG.head_dim = dim / n_heads;
    CFG.kv_dim = n_kv_heads * CFG.head_dim;
    ffn_dim = dim * 4;

    layers = (LayerWeights *)calloc(n_layers, sizeof(LayerWeights));
    for (int l = 0; l < n_layers; l++) {
        LayerWeights *L = &layers[l];
        L->wq = (float *)malloc(dim * dim * sizeof(float));
        L->wk = (float *)malloc(CFG.kv_dim * dim * sizeof(float));
        L->wv = (float *)malloc(CFG.kv_dim * dim * sizeof(float));
        L->wo = (float *)malloc(dim * CFG.kv_dim * sizeof(float));
        L->w1 = (float *)malloc(ffn_dim * dim * sizeof(float));
        L->w2 = (float *)malloc(dim * ffn_dim * sizeof(float));
        L->w3 = (float *)malloc(ffn_dim * dim * sizeof(float));
        L->rms_att = (float *)malloc(dim * sizeof(float));
        L->rms_ffn = (float *)malloc(dim * sizeof(float));
        for (int i = 0; i < dim; i++) { L->rms_att[i] = 1.0f; L->rms_ffn[i] = 1.0f; }
        randn(L->wq, dim * dim, 0.02f);
        randn(L->wk, CFG.kv_dim * dim, 0.02f);
        randn(L->wv, CFG.kv_dim * dim, 0.02f);
        randn(L->wo, dim * CFG.kv_dim, 0.02f);
        randn(L->w1, ffn_dim * dim, 0.02f);
        randn(L->w2, dim * ffn_dim, 0.02f);
        randn(L->w3, ffn_dim * dim, 0.02f);
    }
    tok_emb = (float *)malloc(vocab * dim * sizeof(float));
    rms_final = (float *)malloc(dim * sizeof(float));
    lm_head = (float *)malloc(vocab * dim * sizeof(float));
    for (int i = 0; i < dim; i++) rms_final[i] = 1.0f;
    randn(tok_emb, vocab * dim, 0.02f);
    /* tie lm_head to tok_emb */
    memcpy(lm_head, tok_emb, vocab * dim * sizeof(float));

    k_cache = (float *)calloc(n_layers * seq_len * CFG.kv_dim, sizeof(float));
    v_cache = (float *)calloc(n_layers * seq_len * CFG.kv_dim, sizeof(float));

    x = (float *)malloc(dim * sizeof(float));
    xb = (float *)malloc(dim * sizeof(float));
    xb2 = (float *)malloc(dim * sizeof(float));
    hb = (float *)malloc(ffn_dim * sizeof(float));
    hb2 = (float *)malloc(ffn_dim * sizeof(float));
    q = (float *)malloc(dim * sizeof(float));
    k = (float *)malloc(CFG.kv_dim * sizeof(float));
    v = (float *)malloc(CFG.kv_dim * sizeof(float));
    att = (float *)malloc(n_heads * seq_len * sizeof(float));
    logits = (float *)malloc(vocab * sizeof(float));

    cache_len = 0;
    initialized = 1;
}

void transformer_reset(void) {
    cache_len = 0;
    memset(k_cache, 0, CFG.n_layers * CFG.seq_len * CFG.kv_dim * sizeof(float));
    memset(v_cache, 0, CFG.n_layers * CFG.seq_len * CFG.kv_dim * sizeof(float));
}

/* ---------- Forward pass for a single new token ---------- */
/* Returns argmax over logits for the last position. */
int transformer_step(int token) {
    if (!initialized) return -1;
    int pos = cache_len;
    if (pos >= CFG.seq_len) { transformer_reset(); pos = 0; }

    /* token embedding */
    for (int i = 0; i < CFG.dim; i++) x[i] = tok_emb[token * CFG.dim + i];

    for (int l = 0; l < CFG.n_layers; l++) {
        LayerWeights *L = &layers[l];
        /* attention block */
        rmsnorm(xb, x, L->rms_att, CFG.dim);
        matvec(q, L->wq, xb, CFG.dim, CFG.dim);
        matvec(k, L->wk, xb, CFG.kv_dim, CFG.dim);
        matvec(v, L->wv, xb, CFG.kv_dim, CFG.dim);
        rope(q, k, pos, CFG.head_dim, CFG.n_heads, CFG.n_kv_heads);

        /* store in cache */
        for (int i = 0; i < CFG.kv_dim; i++) {
            k_cache[(l * CFG.seq_len + pos) * CFG.kv_dim + i] = k[i];
            v_cache[(l * CFG.seq_len + pos) * CFG.kv_dim + i] = v[i];
        }

        /* multi-head attention */
        int kv_mul = CFG.n_heads / CFG.n_kv_heads;
        for (int h = 0; h < CFG.n_heads; h++) {
            int kv_h = h / kv_mul;
            /* compute attention scores */
            for (int t = 0; t <= pos; t++) {
                float s = 0.0f;
                for (int i = 0; i < CFG.head_dim; i++) {
                    s += q[h * CFG.head_dim + i] *
                         k_cache[(l * CFG.seq_len + t) * CFG.kv_dim + kv_h * CFG.head_dim + i];
                }
                att[h * CFG.seq_len + t] = s / sqrtf((float)CFG.head_dim);
            }
            softmax(&att[h * CFG.seq_len], pos + 1);
            /* weighted sum of values */
            for (int i = 0; i < CFG.head_dim; i++) {
                float s = 0.0f;
                for (int t = 0; t <= pos; t++) {
                    s += att[h * CFG.seq_len + t] *
                         v_cache[(l * CFG.seq_len + t) * CFG.kv_dim + kv_h * CFG.head_dim + i];
                }
                xb[i + h * CFG.head_dim] = s; /* reuse xb as attn output */
            }
        }
        /* output projection */
        matvec(xb2, L->wo, xb, CFG.dim, CFG.kv_dim);
        /* residual */
        for (int i = 0; i < CFG.dim; i++) x[i] += xb2[i];

        /* FFN block */
        rmsnorm(xb, x, L->rms_ffn, CFG.dim);
        matvec(hb, L->w1, xb, ffn_dim, CFG.dim);
        matvec(hb2, L->w3, xb, ffn_dim, CFG.dim);
        /* SwiGLU */
        for (int i = 0; i < ffn_dim; i++) {
            float silu = hb[i] / (1.0f + expf(-hb[i]));
            hb[i] = silu * hb2[i];
        }
        matvec(xb2, L->w2, hb, CFG.dim, ffn_dim);
        for (int i = 0; i < CFG.dim; i++) x[i] += xb2[i];
    }

    /* final norm */
    rmsnorm(xb, x, rms_final, CFG.dim);
    /* logits */
    matvec(logits, lm_head, xb, CFG.vocab, CFG.dim);

    cache_len = pos + 1;

    /* argmax */
    int best = 0;
    for (int i = 1; i < CFG.vocab; i++) if (logits[i] > logits[best]) best = i;
    return best;
}

/* ---------- Generate text ---------- */
int transformer_generate(const char *seed, int n, char *out) {
    if (!initialized) return -1;
    transformer_reset();
    int len = (int)strlen(seed);
    if (len == 0) return -1;
    /* process seed tokens */
    int last = 0;
    for (int i = 0; i < len; i++) {
        last = transformer_step((unsigned char)seed[i]);
    }
    /* copy seed */
    strcpy(out, seed);
    int pos = len;
    int cur = (unsigned char)seed[len - 1];
    for (int i = 0; i < n && pos < 4095; i++) {
        int next = transformer_step(cur);
        if (next < 0) break;
        /* avoid repeating newline */
        if (next == '\n' && pos > 0 && out[pos - 1] == '\n') break;
        out[pos++] = (char)next;
        cur = next;
    }
    out[pos] = '\0';
    return 0;
}

int transformer_vocab(void) { return initialized ? CFG.vocab : 0; }
int transformer_dim(void) { return initialized ? CFG.dim : 0; }

/* ---------- Weight loading / saving ---------- */
/* Flat binary format:
 *   [int32] vocab, dim, n_heads, n_kv_heads, n_layers, seq_len
 *   then all weight arrays in order.
 */
int transformer_save_weights(const char *path) {
    if (!initialized) return -1;
    FILE *f = fopen(path, "wb");
    if (!f) return -1;
    int hdr[6] = { CFG.vocab, CFG.dim, CFG.n_heads, CFG.n_kv_heads, CFG.n_layers, CFG.seq_len };
    fwrite(hdr, sizeof(int), 6, f);
    /* tok_emb */
    fwrite(tok_emb, sizeof(float), CFG.vocab * CFG.dim, f);
    /* rms_final */
    fwrite(rms_final, sizeof(float), CFG.dim, f);
    /* lm_head */
    fwrite(lm_head, sizeof(float), CFG.vocab * CFG.dim, f);
    for (int l = 0; l < CFG.n_layers; l++) {
        LayerWeights *L = &layers[l];
        fwrite(L->wq, sizeof(float), CFG.dim * CFG.dim, f);
        fwrite(L->wk, sizeof(float), CFG.kv_dim * CFG.dim, f);
        fwrite(L->wv, sizeof(float), CFG.kv_dim * CFG.dim, f);
        fwrite(L->wo, sizeof(float), CFG.dim * CFG.kv_dim, f);
        fwrite(L->w1, sizeof(float), ffn_dim * CFG.dim, f);
        fwrite(L->w2, sizeof(float), CFG.dim * ffn_dim, f);
        fwrite(L->w3, sizeof(float), ffn_dim * CFG.dim, f);
        fwrite(L->rms_att, sizeof(float), CFG.dim, f);
        fwrite(L->rms_ffn, sizeof(float), CFG.dim, f);
    }
    fclose(f);
    return 0;
}

int transformer_load_weights(const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f) return -1;
    int hdr[6];
    if (fread(hdr, sizeof(int), 6, f) != 6) { fclose(f); return -1; }
    if (hdr[0] != CFG.vocab || hdr[1] != CFG.dim || hdr[2] != CFG.n_heads ||
        hdr[3] != CFG.n_kv_heads || hdr[4] != CFG.n_layers || hdr[5] != CFG.seq_len) {
        fclose(f); return -2; /* config mismatch */
    }
    fread(tok_emb, sizeof(float), CFG.vocab * CFG.dim, f);
    fread(rms_final, sizeof(float), CFG.dim, f);
    fread(lm_head, sizeof(float), CFG.vocab * CFG.dim, f);
    for (int l = 0; l < CFG.n_layers; l++) {
        LayerWeights *L = &layers[l];
        fread(L->wq, sizeof(float), CFG.dim * CFG.dim, f);
        fread(L->wk, sizeof(float), CFG.kv_dim * CFG.dim, f);
        fread(L->wv, sizeof(float), CFG.kv_dim * CFG.dim, f);
        fread(L->wo, sizeof(float), CFG.dim * CFG.kv_dim, f);
        fread(L->w1, sizeof(float), ffn_dim * CFG.dim, f);
        fread(L->w2, sizeof(float), CFG.dim * ffn_dim, f);
        fread(L->w3, sizeof(float), ffn_dim * CFG.dim, f);
        fread(L->rms_att, sizeof(float), CFG.dim, f);
        fread(L->rms_ffn, sizeof(float), CFG.dim, f);
    }
    fclose(f);
    return 0;
}

/* Train now loads weights if a path is given, else keeps random init. */
int transformer_train(const char *path) {
    if (!path || path[0] == '\0') return 0;
    return transformer_load_weights(path);
}

const char *transformer_generate_text(const char *seed, int n) {
    static char buf[8192];
    transformer_generate(seed, n, buf);
    return buf;
}