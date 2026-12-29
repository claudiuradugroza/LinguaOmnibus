/* transformer.c - A real, trainable decoder-only transformer for Lingua Omnibus
 *
 * This is a complete, small GPT-style language model in portable C:
 *   - byte-level tokenizer (vocabulary of 256 byte tokens)
 *   - learned token + positional embeddings
 *   - pre-LayerNorm transformer blocks with causal multi-head self-attention
 *   - GELU feed-forward network (4x expansion)
 *   - cross-entropy next-token loss with manual backpropagation
 *   - AdamW optimizer with warmup + cosine learning-rate decay
 *   - temperature / top-k sampling for generation
 *   - binary weight save/load
 *   - built-in gradient check + training self-test
 *
 * It trains on any text file and generates text. No external dependencies.
 *
 * Compile: cc -O3 -march=native transformer.c -o libtransformer.so -shared -lm
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

#if defined(_OPENMP)
#include <omp.h>
#endif

/* ================= Config ================= */

typedef struct {
    int vocab;
    int dim;
    int n_heads;
    int n_layers;
    int seq_len;
    int ffn_dim;
    int head_dim;
} Config;

static Config CFG;
static int initialized = 0;

/* ================= Parameter registry =================
 * Every trainable tensor is registered here. The registry owns the
 * parameter, gradient and Adam moment buffers, so zeroing gradients and
 * optimizer steps can iterate over everything uniformly.
 */

typedef struct {
    float *p;  /* parameter */
    float *g;  /* gradient */
    float *m;  /* Adam first moment */
    float *v;  /* Adam second moment */
    int n;
} Param;

static Param *PARAMS = NULL;
static int N_PARAMS = 0;

static void *xmalloc(size_t n) {
    void *p = malloc(n ? n : 1);
    if (!p) { fprintf(stderr, "transformer: out of memory\n"); exit(1); }
    return p;
}

static void *xcalloc(size_t n, size_t sz) {
    void *p = calloc(n ? n : 1, sz);
    if (!p) { fprintf(stderr, "transformer: out of memory\n"); exit(1); }
    return p;
}

static float *reg_param(int n) {
    PARAMS = (Param *)realloc(PARAMS, (size_t)(N_PARAMS + 1) * sizeof(Param));
    if (!PARAMS) { fprintf(stderr, "transformer: out of memory\n"); exit(1); }
    Param *q = &PARAMS[N_PARAMS++];
    q->p = (float *)xcalloc((size_t)n, sizeof(float));
    q->g = (float *)xcalloc((size_t)n, sizeof(float));
    q->m = (float *)xcalloc((size_t)n, sizeof(float));
    q->v = (float *)xcalloc((size_t)n, sizeof(float));
    q->n = n;
    return q->p;
}

static float *grad_of(const float *p) {
    for (int i = 0; i < N_PARAMS; i++)
        if (PARAMS[i].p == p) return PARAMS[i].g;
    return NULL;
}

static void zero_grads(void) {
    for (int i = 0; i < N_PARAMS; i++)
        memset(PARAMS[i].g, 0, (size_t)PARAMS[i].n * sizeof(float));
}

/* AdamW update over every registered parameter. */
static void adam_step(float lr, int step, float beta1, float beta2,
                      float eps, float weight_decay) {
    float bc1 = 1.0f - powf(beta1, (float)step);
    float bc2 = 1.0f - powf(beta2, (float)step);
    for (int i = 0; i < N_PARAMS; i++) {
        Param *q = &PARAMS[i];
        for (int j = 0; j < q->n; j++) {
            float g = q->g[j];
            q->m[j] = beta1 * q->m[j] + (1.0f - beta1) * g;
            q->v[j] = beta2 * q->v[j] + (1.0f - beta2) * g * g;
            float mh = q->m[j] / bc1;
            float vh = q->v[j] / bc2;
            q->p[j] -= lr * (mh / (sqrtf(vh) + eps) + weight_decay * q->p[j]);
        }
    }
}

/* ================= Weights ================= */

typedef struct {
    float *ln1g, *ln1b;
    float *wq, *bq;
    float *wk, *bk;
    float *wv, *bv;
    float *wo, *bo;
    float *ln2g, *ln2b;
    float *w1, *b1;
    float *w2, *b2;
} LayerWeights;

typedef struct {
    float *tok_emb;  /* [vocab, dim] */
    float *pos_emb;  /* [seq_len, dim] */
    float *lnfg, *lnfb;
    float *lm_head;  /* [vocab, dim] */
    LayerWeights *layers;
} Weights;

static Weights W;

/* ================= RNG ================= */

static unsigned long long rng_state = 0x9E3779B97F4A7C15ull;

static unsigned int rng_next(void) {
    rng_state ^= rng_state << 13;
    rng_state ^= rng_state >> 7;
    rng_state ^= rng_state << 17;
    return (unsigned int)(rng_state >> 32);
}

static float rng_uniform(void) {
    return (float)(rng_next() >> 8) * (1.0f / 16777216.0f);
}

static float rng_normal(void) {
    float u1 = rng_uniform();
    float u2 = rng_uniform();
    if (u1 < 1e-7f) u1 = 1e-7f;
    return sqrtf(-2.0f * logf(u1)) * cosf(6.28318530718f * u2);
}

static void init_normal(float *w, int n, float std) {
    for (int i = 0; i < n; i++) w[i] = rng_normal() * std;
}

/* ================= Math kernels ================= */

static void layernorm_forward(float *out, float *mean, float *rstd,
                              const float *x, const float *g, const float *b,
                              int rows, int d) {
    const float eps = 1e-5f;
    for (int r = 0; r < rows; r++) {
        const float *xr = x + (size_t)r * d;
        float *or_ = out + (size_t)r * d;
        float mu = 0.0f;
        for (int i = 0; i < d; i++) mu += xr[i];
        mu /= (float)d;
        float var = 0.0f;
        for (int i = 0; i < d; i++) {
            float t = xr[i] - mu;
            var += t * t;
        }
        var /= (float)d;
        float rs = 1.0f / sqrtf(var + eps);
        mean[r] = mu;
        rstd[r] = rs;
        for (int i = 0; i < d; i++)
            or_[i] = (xr[i] - mu) * rs * g[i] + b[i];
    }
}

/* Accumulates into dx; accumulates into dg and db. */
static void layernorm_backward(float *dx, float *dg, float *db,
                               const float *dy, const float *x,
                               const float *g, const float *mean,
                               const float *rstd, int rows, int d) {
    for (int r = 0; r < rows; r++) {
        const float *xr = x + (size_t)r * d;
        const float *dyr = dy + (size_t)r * d;
        float *dxr = dx + (size_t)r * d;
        float mu = mean[r];
        float rs = rstd[r];
        float m1 = 0.0f, m2 = 0.0f;
        for (int i = 0; i < d; i++) {
            float xn = (xr[i] - mu) * rs;
            float dyhat = dyr[i] * g[i];
            m1 += dyhat;
            m2 += dyhat * xn;
            dg[i] += dyr[i] * xn;
            db[i] += dyr[i];
        }
        m1 /= (float)d;
        m2 /= (float)d;
        for (int i = 0; i < d; i++) {
            float xn = (xr[i] - mu) * rs;
            float dyhat = dyr[i] * g[i];
            dxr[i] += rs * (dyhat - m1 - xn * m2);
        }
    }
}

/* y = x W^T + b, with x [rows, in], W [out, in], y [rows, out]. */
static void linear_forward(float *y, const float *x, const float *w,
                           const float *b, int rows, int in, int out) {
#if defined(_OPENMP)
    #pragma omp parallel for schedule(static) if (rows >= 32)
#endif
    for (int r = 0; r < rows; r++) {
        const float *xr = x + (size_t)r * in;
        float *yr = y + (size_t)r * out;
        for (int o = 0; o < out; o++) {
            const float *wo = w + (size_t)o * in;
            float s = b ? b[o] : 0.0f;
            for (int i = 0; i < in; i++) s += wo[i] * xr[i];
            yr[o] = s;
        }
    }
}

/* Accumulates into dx, dW, db. */
static void linear_backward(float *dx, float *dw, float *db,
                            const float *dy, const float *x, const float *w,
                            int rows, int in, int out) {
    /* dW and db */
#if defined(_OPENMP)
    #pragma omp parallel for schedule(static) if (out >= 32)
#endif
    for (int o = 0; o < out; o++) {
        float *dwo = dw + (size_t)o * in;
        for (int r = 0; r < rows; r++) {
            float d = dy[(size_t)r * out + o];
            const float *xr = x + (size_t)r * in;
            for (int i = 0; i < in; i++) dwo[i] += d * xr[i];
        }
        if (db) {
            float s = 0.0f;
            for (int r = 0; r < rows; r++) s += dy[(size_t)r * out + o];
            db[o] += s;
        }
    }
    /* dx */
#if defined(_OPENMP)
    #pragma omp parallel for schedule(static) if (rows >= 32)
#endif
    for (int r = 0; r < rows; r++) {
        const float *dyr = dy + (size_t)r * out;
        float *dxr = dx + (size_t)r * in;
        for (int o = 0; o < out; o++) {
            float d = dyr[o];
            if (d == 0.0f) continue;
            const float *wo = w + (size_t)o * in;
            for (int i = 0; i < in; i++) dxr[i] += d * wo[i];
        }
    }
}

static float gelu(float x) {
    const float c = 0.7978845608f; /* sqrt(2/pi) */
    return 0.5f * x * (1.0f + tanhf(c * (x + 0.044715f * x * x * x)));
}

static float gelu_grad(float x) {
    const float c = 0.7978845608f;
    float x3 = x * x * x;
    float u = tanhf(c * (x + 0.044715f * x3));
    return 0.5f * (1.0f + u) +
           0.5f * x * (1.0f - u * u) * c * (1.0f + 3.0f * 0.044715f * x * x);
}

static void softmax_row(float *x, int n) {
    float m = x[0];
    for (int i = 1; i < n; i++) if (x[i] > m) m = x[i];
    float s = 0.0f;
    for (int i = 0; i < n; i++) { x[i] = expf(x[i] - m); s += x[i]; }
    if (s <= 0.0f) s = 1.0f;
    for (int i = 0; i < n; i++) x[i] /= s;
}

/* ================= Activations ================= */

typedef struct {
    /* capacity */
    int cap_B, cap_T, cap_N;

    /* current shape */
    int B, T, N;

    int *tokens;  /* [cap_N] */
    int *targets; /* [cap_N] */

    float *x;      /* [cap_N, dim] */
    float *xfinal; /* [cap_N, dim] */

    /* per-layer caches */
    float **x0;       /* [n_layers][cap_N, dim] layer input */
    float **ln1;      /* [n_layers][cap_N, dim] */
    float **ln1_mean; /* [n_layers][cap_N] */
    float **ln1_rstd;
    float **q;
    float **k;
    float **v;
    float **attn;     /* [n_layers][B, H, T, T] */
    float **attn_out; /* [n_layers][cap_N, dim] */
    float **x1;       /* [n_layers][cap_N, dim] */
    float **ln2;
    float **ln2_mean;
    float **ln2_rstd;
    float **h1;       /* [n_layers][cap_N, ffn] */
    float **h2;       /* [n_layers][cap_N, ffn] */

    float *lnf;
    float *lnf_mean;
    float *lnf_rstd;
    float *logits; /* [cap_N, vocab] */
    float *probs;  /* [cap_N, vocab] */
    float loss;

    /* forward scratch */
    float *scratch_proj; /* [cap_N, dim] */
    float *scratch_ffn;  /* [cap_N, dim] */

    /* gradient scratch */
    float *dx;       /* [cap_N, dim] */
    float *dlogits;  /* [cap_N, vocab] */
    float *dlnf;     /* [cap_N, dim] */
    float *dh1;      /* [cap_N, ffn] */
    float *dh2;      /* [cap_N, ffn] */
    float *dln2;     /* [cap_N, dim] */
    float *dattn_out;/* [cap_N, dim] */
    float *dq;       /* [cap_N, dim] */
    float *dk;       /* [cap_N, dim] */
    float *dv;       /* [cap_N, dim] */
    float *dscore;   /* [cap_T] */
} Activations;

static float **alloc_layers(int n_layers, int n) {
    float **arr = (float **)xcalloc((size_t)n_layers, sizeof(float *));
    for (int l = 0; l < n_layers; l++) arr[l] = (float *)xcalloc((size_t)n, sizeof(float));
    return arr;
}

static void free_layers(float **arr, int n_layers) {
    if (!arr) return;
    for (int l = 0; l < n_layers; l++) free(arr[l]);
    free(arr);
}

static Activations *activations_alloc(int B, int T) {
    int d = CFG.dim, V = CFG.vocab, F = CFG.ffn_dim, L = CFG.n_layers;
    int N = B * T;
    Activations *A = (Activations *)xcalloc(1, sizeof(Activations));
    A->cap_B = B; A->cap_T = T; A->cap_N = N;
    A->B = B; A->T = T; A->N = N;

    A->tokens = (int *)xcalloc((size_t)N, sizeof(int));
    A->targets = (int *)xcalloc((size_t)N, sizeof(int));
    A->x = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->xfinal = (float *)xcalloc((size_t)N * d, sizeof(float));

    A->ln1 = alloc_layers(L, N * d);
    A->x0 = alloc_layers(L, N * d);
    A->ln1_mean = alloc_layers(L, N);
    A->ln1_rstd = alloc_layers(L, N);
    A->q = alloc_layers(L, N * d);
    A->k = alloc_layers(L, N * d);
    A->v = alloc_layers(L, N * d);
    A->attn = alloc_layers(L, B * CFG.n_heads * T * T);
    A->attn_out = alloc_layers(L, N * d);
    A->x1 = alloc_layers(L, N * d);
    A->ln2 = alloc_layers(L, N * d);
    A->ln2_mean = alloc_layers(L, N);
    A->ln2_rstd = alloc_layers(L, N);
    A->h1 = alloc_layers(L, N * F);
    A->h2 = alloc_layers(L, N * F);

    A->lnf = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->lnf_mean = (float *)xcalloc((size_t)N, sizeof(float));
    A->lnf_rstd = (float *)xcalloc((size_t)N, sizeof(float));
    A->logits = (float *)xcalloc((size_t)N * V, sizeof(float));
    A->probs = (float *)xcalloc((size_t)N * V, sizeof(float));
    A->scratch_proj = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->scratch_ffn = (float *)xcalloc((size_t)N * d, sizeof(float));

    A->dx = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->dlogits = (float *)xcalloc((size_t)N * V, sizeof(float));
    A->dlnf = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->dh1 = (float *)xcalloc((size_t)N * F, sizeof(float));
    A->dh2 = (float *)xcalloc((size_t)N * F, sizeof(float));
    A->dln2 = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->dattn_out = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->dq = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->dk = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->dv = (float *)xcalloc((size_t)N * d, sizeof(float));
    A->dscore = (float *)xcalloc((size_t)T, sizeof(float));
    return A;
}

static void activations_free(Activations *A) {
    if (!A) return;
    int L = CFG.n_layers;
    free(A->tokens); free(A->targets);
    free(A->x); free(A->xfinal);
    free_layers(A->ln1, L); free_layers(A->x0, L); free_layers(A->ln1_mean, L); free_layers(A->ln1_rstd, L);
    free_layers(A->q, L); free_layers(A->k, L); free_layers(A->v, L);
    free_layers(A->attn, L); free_layers(A->attn_out, L); free_layers(A->x1, L);
    free_layers(A->ln2, L); free_layers(A->ln2_mean, L); free_layers(A->ln2_rstd, L);
    free_layers(A->h1, L); free_layers(A->h2, L);
    free(A->lnf); free(A->lnf_mean); free(A->lnf_rstd);
    free(A->logits); free(A->probs);
    free(A->scratch_proj); free(A->scratch_ffn);
    free(A->dx); free(A->dlogits); free(A->dlnf);
    free(A->dh1); free(A->dh2); free(A->dln2); free(A->dattn_out);
    free(A->dq); free(A->dk); free(A->dv); free(A->dscore);
    free(A);
}

/* Reshape for generation (T may shrink below capacity). */
static void act_set_shape(Activations *A, int B, int T) {
    if (B * T > A->cap_N || T > A->cap_T || B > A->cap_B) return;
    A->B = B;
    A->T = T;
    A->N = B * T;
}

/* ================= Attention ================= */

static void attention_forward(Activations *A, int l) {
    int B = A->B, T = A->T, d = CFG.dim, H = CFG.n_heads, hd = CFG.head_dim;
    float *q = A->q[l], *k = A->k[l], *v = A->v[l];
    float *attn = A->attn[l], *out = A->attn_out[l];
    float scale = 1.0f / sqrtf((float)hd);

    for (int b = 0; b < B; b++) {
        for (int h = 0; h < H; h++) {
            int qoff = h * hd;
            for (int t = 0; t < T; t++) {
                const float *qt = q + ((size_t)b * T + t) * d + qoff;
                float *scores = attn + (((size_t)(b * H + h) * T) + t) * T;
                for (int s = 0; s <= t; s++) {
                    const float *ks = k + ((size_t)b * T + s) * d + qoff;
                    float dot = 0.0f;
                    for (int i = 0; i < hd; i++) dot += qt[i] * ks[i];
                    scores[s] = dot * scale;
                }
                softmax_row(scores, t + 1);
                float *ot = out + ((size_t)b * T + t) * d + qoff;
                for (int i = 0; i < hd; i++) ot[i] = 0.0f;
                for (int s = 0; s <= t; s++) {
                    const float *vs = v + ((size_t)b * T + s) * d + qoff;
                    float p = scores[s];
                    for (int i = 0; i < hd; i++) ot[i] += p * vs[i];
                }
            }
        }
    }
}

static void attention_backward(Activations *A, int l) {
    int B = A->B, T = A->T, d = CFG.dim, H = CFG.n_heads, hd = CFG.head_dim;
    float *q = A->q[l], *k = A->k[l], *v = A->v[l];
    float *attn = A->attn[l], *dout = A->dattn_out;
    float *dq = A->dq, *dk = A->dk, *dv = A->dv;
    float *dscore = A->dscore;
    float scale = 1.0f / sqrtf((float)hd);

    memset(dq, 0, (size_t)A->N * d * sizeof(float));
    memset(dk, 0, (size_t)A->N * d * sizeof(float));
    memset(dv, 0, (size_t)A->N * d * sizeof(float));

    for (int b = 0; b < B; b++) {
        for (int h = 0; h < H; h++) {
            int off = h * hd;
            for (int t = 0; t < T; t++) {
                const float *qt = q + ((size_t)b * T + t) * d + off;
                const float *dot_ = dout + ((size_t)b * T + t) * d + off;
                float *p = attn + (((size_t)(b * H + h) * T) + t) * T;

                float sum = 0.0f;
                for (int s = 0; s <= t; s++) {
                    const float *vs = v + ((size_t)b * T + s) * d + off;
                    float dp = 0.0f;
                    for (int i = 0; i < hd; i++) dp += dot_[i] * vs[i];
                    dscore[s] = dp;
                    sum += p[s] * dp;
                }
                for (int s = 0; s <= t; s++)
                    dscore[s] = p[s] * (dscore[s] - sum);

                float *dqt = dq + ((size_t)b * T + t) * d + off;
                for (int s = 0; s <= t; s++) {
                    const float *ks = k + ((size_t)b * T + s) * d + off;
                    float ds = dscore[s] * scale;
                    float *dks = dk + ((size_t)b * T + s) * d + off;
                    float *dvs = dv + ((size_t)b * T + s) * d + off;
                    float ps = p[s];
                    for (int i = 0; i < hd; i++) {
                        dqt[i] += ds * ks[i];
                        dks[i] += ds * qt[i];
                        dvs[i] += ps * dot_[i];
                    }
                }
            }
        }
    }
}

/* ================= Forward ================= */

static void forward(Activations *A) {
    int N = A->N, T = A->T, d = CFG.dim, V = CFG.vocab, F = CFG.ffn_dim;
    float *x = A->x;

    /* token + positional embeddings */
    for (int r = 0; r < N; r++) {
        int tok = A->tokens[r];
        int pos = r % T;
        const float *te = W.tok_emb + (size_t)tok * d;
        const float *pe = W.pos_emb + (size_t)pos * d;
        float *xr = x + (size_t)r * d;
        for (int i = 0; i < d; i++) xr[i] = te[i] + pe[i];
    }

    for (int l = 0; l < CFG.n_layers; l++) {
        LayerWeights *L = &W.layers[l];

        memcpy(A->x0[l], x, (size_t)N * d * sizeof(float));
        layernorm_forward(A->ln1[l], A->ln1_mean[l], A->ln1_rstd[l], x,
                          L->ln1g, L->ln1b, N, d);

        linear_forward(A->q[l], A->ln1[l], L->wq, L->bq, N, d, d);
        linear_forward(A->k[l], A->ln1[l], L->wk, L->bk, N, d, d);
        linear_forward(A->v[l], A->ln1[l], L->wv, L->bv, N, d, d);

        attention_forward(A, l);

        /* projection + residual: x1 = x + attn_out @ Wo^T + bo */
        float *x1 = A->x1[l];
        linear_forward(A->scratch_proj, A->attn_out[l], L->wo, L->bo, N, d, d);
        for (int r = 0; r < N; r++) {
            const float *xr = x + (size_t)r * d;
            const float *pr = A->scratch_proj + (size_t)r * d;
            float *x1r = x1 + (size_t)r * d;
            for (int i = 0; i < d; i++) x1r[i] = xr[i] + pr[i];
        }

        layernorm_forward(A->ln2[l], A->ln2_mean[l], A->ln2_rstd[l], x1,
                          L->ln2g, L->ln2b, N, d);
        linear_forward(A->h1[l], A->ln2[l], L->w1, L->b1, N, d, F);
        for (int i = 0; i < N * F; i++) A->h2[l][i] = gelu(A->h1[l][i]);

        /* FFN output + residual: x = x1 + h2 @ W2^T + b2
         * (x1 must stay untouched: it is the cached LayerNorm-2 input) */
        linear_forward(A->scratch_ffn, A->h2[l], L->w2, L->b2, N, F, d);
        for (int r = 0; r < N; r++) {
            const float *xr = x1 + (size_t)r * d;
            const float *fr = A->scratch_ffn + (size_t)r * d;
            float *xout = x + (size_t)r * d;
            for (int i = 0; i < d; i++) xout[i] = xr[i] + fr[i];
        }
    }

    memcpy(A->xfinal, x, (size_t)N * d * sizeof(float));

    layernorm_forward(A->lnf, A->lnf_mean, A->lnf_rstd, A->xfinal,
                      W.lnfg, W.lnfb, N, d);
    linear_forward(A->logits, A->lnf, W.lm_head, NULL, N, d, V);

    /* softmax + cross-entropy */
    float loss = 0.0f;
    for (int r = 0; r < N; r++) {
        float *pr = A->probs + (size_t)r * V;
        memcpy(pr, A->logits + (size_t)r * V, (size_t)V * sizeof(float));
        softmax_row(pr, V);
        int tgt = A->targets[r];
        float p = pr[tgt];
        if (p < 1e-12f) p = 1e-12f;
        loss += -logf(p);
    }
    A->loss = loss / (float)N;
}

/* ================= Backward ================= */

static void backward(Activations *A) {
    int N = A->N, T = A->T, d = CFG.dim, V = CFG.vocab, F = CFG.ffn_dim;
    zero_grads();

    float *dx = A->dx;
    memset(dx, 0, (size_t)N * d * sizeof(float));
    memset(A->dlogits, 0, (size_t)N * V * sizeof(float));
    memset(A->dlnf, 0, (size_t)N * d * sizeof(float));
    memset(A->dh1, 0, (size_t)N * F * sizeof(float));
    memset(A->dh2, 0, (size_t)N * F * sizeof(float));
    memset(A->dln2, 0, (size_t)N * d * sizeof(float));
    memset(A->dattn_out, 0, (size_t)N * d * sizeof(float));

    /* logits: dL/dlogits = (probs - onehot) / N */
    for (int r = 0; r < N; r++) {
        float *dl = A->dlogits + (size_t)r * V;
        const float *pr = A->probs + (size_t)r * V;
        int tgt = A->targets[r];
        for (int o = 0; o < V; o++) dl[o] = pr[o] / (float)N;
        dl[tgt] -= 1.0f / (float)N;
    }

    /* lm_head + final layernorm */
    linear_backward(A->dlnf, grad_of(W.lm_head), NULL, A->dlogits,
                    A->lnf, W.lm_head, N, d, V);
    layernorm_backward(dx, grad_of(W.lnfg), grad_of(W.lnfb), A->dlnf,
                       A->xfinal, W.lnfg, A->lnf_mean, A->lnf_rstd, N, d);

    for (int l = CFG.n_layers - 1; l >= 0; l--) {
        LayerWeights *L = &W.layers[l];

        /* x2 = x1 + h3 : residual passes gradient through */
        /* FFN down projection: h3 = h2 W2^T + b2 */
        memset(A->dh2, 0, (size_t)N * F * sizeof(float));
        linear_backward(A->dh2, grad_of(L->w2), grad_of(L->b2), dx,
                        A->h2[l], L->w2, N, F, d);

        /* GELU backward into dh1 */
        for (int i = 0; i < N * F; i++)
            A->dh1[i] = A->dh2[i] * gelu_grad(A->h1[l][i]);

        /* FFN up projection: h1 = ln2 W1^T + b1 */
        memset(A->dln2, 0, (size_t)N * d * sizeof(float));
        linear_backward(A->dln2, grad_of(L->w1), grad_of(L->b1), A->dh1,
                        A->ln2[l], L->w1, N, d, F);

        /* layernorm 2 (accumulates into dx, which still holds d(x1)) */
        layernorm_backward(dx, grad_of(L->ln2g), grad_of(L->ln2b), A->dln2,
                           A->x1[l], L->ln2g, A->ln2_mean[l], A->ln2_rstd[l], N, d);

        /* attention output projection: proj = attn_out Wo^T + bo */
        memset(A->dattn_out, 0, (size_t)N * d * sizeof(float));
        linear_backward(A->dattn_out, grad_of(L->wo), grad_of(L->bo), dx,
                        A->attn_out[l], L->wo, N, d, d);

        /* attention backward -> dq, dk, dv */
        attention_backward(A, l);

        /* QKV projections all read ln1. Their gradients go into dln1,
         * kept separate from dx which already holds the residual d(x1). */
        memset(A->dln2, 0, (size_t)N * d * sizeof(float));
        linear_backward(A->dln2, grad_of(L->wq), grad_of(L->bq), A->dq,
                        A->ln1[l], L->wq, N, d, d);
        linear_backward(A->dln2, grad_of(L->wk), grad_of(L->bk), A->dk,
                        A->ln1[l], L->wk, N, d, d);
        linear_backward(A->dln2, grad_of(L->wv), grad_of(L->bv), A->dv,
                        A->ln1[l], L->wv, N, d, d);

        /* layernorm 1 (accumulates into dx alongside the residual) */
        layernorm_backward(dx, grad_of(L->ln1g), grad_of(L->ln1b), A->dln2,
                           A->x0[l], L->ln1g, A->ln1_mean[l], A->ln1_rstd[l], N, d);
    }

    /* Embedding gradients */
    {
        float *dtok = grad_of(W.tok_emb);
        float *dpos = grad_of(W.pos_emb);
        for (int r = 0; r < N; r++) {
            int tok = A->tokens[r];
            int pos = r % T;
            const float *dxr = dx + (size_t)r * d;
            for (int i = 0; i < d; i++) {
                dtok[(size_t)tok * d + i] += dxr[i];
                dpos[(size_t)pos * d + i] += dxr[i];
            }
        }
    }
}

/* ================= Init ================= */

static void free_model(void) {
    for (int i = 0; i < N_PARAMS; i++) {
        free(PARAMS[i].p); free(PARAMS[i].g);
        free(PARAMS[i].m); free(PARAMS[i].v);
    }
    free(PARAMS);
    PARAMS = NULL;
    N_PARAMS = 0;
    if (W.layers) free(W.layers);
    W.layers = NULL;
    initialized = 0;
}

int transformer_init(int dim, int n_heads, int n_kv_heads, int n_layers,
                     int seq_len, int vocab) {
    (void)n_kv_heads; /* multi-head attention: kv heads == heads */
    if (initialized) free_model();
    if (dim <= 0 || n_heads <= 0 || n_layers <= 0 || seq_len <= 0)
        return -1;
    if (dim % n_heads != 0) return -1;
    if (vocab <= 0) vocab = 256;

    CFG.vocab = vocab;
    CFG.dim = dim;
    CFG.n_heads = n_heads;
    CFG.n_layers = n_layers;
    CFG.seq_len = seq_len;
    CFG.head_dim = dim / n_heads;
    CFG.ffn_dim = 4 * dim;

    int d = CFG.dim, V = CFG.vocab, F = CFG.ffn_dim, S = CFG.seq_len;

    W.tok_emb = reg_param(V * d);
    W.pos_emb = reg_param(S * d);
    W.lnfg = reg_param(d);
    W.lnfb = reg_param(d);
    W.lm_head = reg_param(V * d);
    W.layers = (LayerWeights *)xcalloc((size_t)n_layers, sizeof(LayerWeights));

    for (int l = 0; l < n_layers; l++) {
        LayerWeights *L = &W.layers[l];
        L->ln1g = reg_param(d);
        L->ln1b = reg_param(d);
        L->wq = reg_param(d * d);
        L->bq = reg_param(d);
        L->wk = reg_param(d * d);
        L->bk = reg_param(d);
        L->wv = reg_param(d * d);
        L->bv = reg_param(d);
        L->wo = reg_param(d * d);
        L->bo = reg_param(d);
        L->ln2g = reg_param(d);
        L->ln2b = reg_param(d);
        L->w1 = reg_param(F * d);
        L->b1 = reg_param(F);
        L->w2 = reg_param(d * F);
        L->b2 = reg_param(d);
    }

    /* initialize weights */
    rng_state = 0x9E3779B97F4A7C15ull;
    init_normal(W.tok_emb, V * d, 0.02f);
    init_normal(W.pos_emb, S * d, 0.01f);
    init_normal(W.lm_head, V * d, 0.02f);
    for (int i = 0; i < d; i++) { W.lnfg[i] = 1.0f; W.lnfb[i] = 0.0f; }
    float proj_std = 0.02f / sqrtf((float)(2 * n_layers));
    for (int l = 0; l < n_layers; l++) {
        LayerWeights *L = &W.layers[l];
        for (int i = 0; i < d; i++) { L->ln1g[i] = 1.0f; L->ln2g[i] = 1.0f; }
        init_normal(L->wq, d * d, 0.02f);
        init_normal(L->wk, d * d, 0.02f);
        init_normal(L->wv, d * d, 0.02f);
        init_normal(L->wo, d * d, proj_std);
        init_normal(L->w1, F * d, 0.02f);
        init_normal(L->w2, d * F, proj_std);
    }

    initialized = 1;
    return 0;
}

/* ================= Training ================= */

static char *read_whole_file(const char *path, int *out_len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz <= 0 || sz > (long)(64 * 1024 * 1024)) { fclose(f); return NULL; }
    char *buf = (char *)xmalloc((size_t)sz);
    size_t rd = fread(buf, 1, (size_t)sz, f);
    fclose(f);
    *out_len = (int)rd;
    return buf;
}

static int env_int(const char *name, int def) {
    const char *s = getenv(name);
    if (!s || !*s) return def;
    int v = atoi(s);
    return v > 0 ? v : def;
}

static float env_float(const char *name, float def) {
    const char *s = getenv(name);
    if (!s || !*s) return def;
    float v = (float)atof(s);
    return v > 0.0f ? v : def;
}

/* Like env_float but accepts 0 (used for LLM_TEMP=0 -> greedy decoding). */
static float env_float_any(const char *name, float def) {
    const char *s = getenv(name);
    if (!s || !*s) return def;
    return (float)atof(s);
}

int transformer_train(const char *path) {
    if (!initialized) {
        if (transformer_init(64, 4, 4, 2, 128, 256) != 0) return -1;
    }
    int len = 0;
    char *corpus = read_whole_file(path, &len);
    if (!corpus) return -1;

    int T = CFG.seq_len;
    if (len < T + 2) { free(corpus); return -1; }

    int steps = env_int("LLM_STEPS", 1500);
    int B = env_int("LLM_BATCH", 8);
    float lr = env_float("LLM_LR", 6e-3f);
    int warmup = env_int("LLM_WARMUP", 50);
    unsigned long long seed = (unsigned long long)env_int("LLM_SEED", 1234);
    rng_state = seed * 0x9E3779B97F4A7C15ull + 1ull;

    Activations *A = activations_alloc(B, T);
    int max_off = len - T - 1;

    fprintf(stderr, "[transformer] corpus %d bytes | dim=%d heads=%d layers=%d ctx=%d "
                    "| batch=%d steps=%d lr=%.4f\n",
            len, CFG.dim, CFG.n_heads, CFG.n_layers, T, B, steps, (double)lr);

    float smooth = 0.0f;
    int log_every = steps / 10;
    if (log_every < 1) log_every = 1;

    for (int step = 1; step <= steps; step++) {
        for (int b = 0; b < B; b++) {
            int off = (int)(rng_next() % (unsigned int)max_off);
            for (int t = 0; t < T; t++) {
                A->tokens[(size_t)b * T + t] = (unsigned char)corpus[off + t];
                A->targets[(size_t)b * T + t] = (unsigned char)corpus[off + t + 1];
            }
        }

        forward(A);
        backward(A);

        /* warmup + cosine decay */
        float lr_t;
        if (step <= warmup) {
            lr_t = lr * (float)step / (float)warmup;
        } else {
            float prog = (float)(step - warmup) / (float)(steps - warmup > 0 ? steps - warmup : 1);
            lr_t = lr * (0.1f + 0.9f * 0.5f * (1.0f + cosf(3.14159265f * prog)));
        }
        adam_step(lr_t, step, 0.9f, 0.999f, 1e-8f, 0.01f);

        smooth = (step == 1) ? A->loss : 0.95f * smooth + 0.05f * A->loss;
        if (step % log_every == 0 || step == 1)
            fprintf(stderr, "[transformer] step %4d/%d  loss %.4f  (avg %.4f)\n",
                    step, steps, (double)A->loss, (double)smooth);
    }

    activations_free(A);
    free(corpus);
    return 0;
}

/* ================= Generation ================= */

static int sample_from_logits(const float *logits, int V, float temp, int topk) {
    if (temp <= 0.0f) {
        int best = 0;
        for (int i = 1; i < V; i++) if (logits[i] > logits[best]) best = i;
        return best;
    }
    if (topk <= 0 || topk > V) topk = V;
    if (topk > 64) topk = 64;

    float vals[64];
    int idx[64];
    float *tmp = (float *)xmalloc((size_t)V * sizeof(float));
    for (int i = 0; i < V; i++) tmp[i] = logits[i] / temp;
    int k = topk;
    for (int j = 0; j < k; j++) {
        int best = 0;
        for (int i = 1; i < V; i++) if (tmp[i] > tmp[best]) best = i;
        vals[j] = tmp[best];
        idx[j] = best;
        tmp[best] = -1e30f;
    }
    free(tmp);

    float m = vals[0];
    for (int j = 1; j < k; j++) if (vals[j] > m) m = vals[j];
    float sum = 0.0f;
    for (int j = 0; j < k; j++) { vals[j] = expf(vals[j] - m); sum += vals[j]; }
    float r = rng_uniform() * sum;
    float cum = 0.0f;
    for (int j = 0; j < k; j++) {
        cum += vals[j];
        if (r <= cum) return idx[j];
    }
    return idx[k - 1];
}

int transformer_generate(const char *seed, int n, char *out, int max_out) {
    if (!initialized) return -1;
    int T = CFG.seq_len;
    int slen = (int)strlen(seed);
    if (slen == 0) { seed = "\n"; slen = 1; }

    Activations *A = activations_alloc(1, T);
    int *ctx = (int *)xmalloc((size_t)(slen + n + 1) * sizeof(int));
    int ctxlen = 0;
    for (int i = 0; i < slen; i++) ctx[(size_t)ctxlen++] = (unsigned char)seed[i];

    int outpos = 0;
    for (int i = 0; i < slen && outpos < max_out - 1; i++) out[outpos++] = seed[i];

    float temp = env_float_any("LLM_TEMP", 0.8f);
    int topk = env_int("LLM_TOPK", 40);

    for (int i = 0; i < n && outpos < max_out - 1; i++) {
        int win = ctxlen < T ? ctxlen : T;
        int start = ctxlen - win;
        act_set_shape(A, 1, win);
        for (int t = 0; t < win; t++) {
            A->tokens[t] = ctx[(size_t)start + t];
            A->targets[t] = 0;
        }
        forward(A);
        int next = sample_from_logits(A->logits + (size_t)(win - 1) * CFG.vocab,
                                      CFG.vocab, temp, topk);
        ctx[(size_t)ctxlen++] = next;
        out[outpos++] = (char)next;
    }
    out[outpos] = '\0';

    free(ctx);
    activations_free(A);
    return 0;
}

static char gen_buf[8192];

const char *transformer_generate_text(const char *seed, int n) {
    if (n > 8000) n = 8000;
    if (transformer_generate(seed, n, gen_buf, (int)sizeof(gen_buf)) != 0)
        return "Error: transformer not initialized";
    return gen_buf;
}

int transformer_vocab(void) { return initialized ? CFG.vocab : 0; }
int transformer_dim(void) { return initialized ? CFG.dim : 0; }
int transformer_layers(void) { return initialized ? CFG.n_layers : 0; }

/* ================= Save / load ================= */

static const int WEIGHT_MAGIC = 0x54474F4C; /* "LOGT" */
static const int WEIGHT_VERSION = 2;

int transformer_save_weights(const char *path) {
    if (!initialized) return -1;
    FILE *f = fopen(path, "wb");
    if (!f) return -1;
    int hdr[9] = { WEIGHT_MAGIC, WEIGHT_VERSION, CFG.vocab, CFG.dim,
                   CFG.n_heads, CFG.n_layers, CFG.seq_len, CFG.ffn_dim,
                   N_PARAMS };
    fwrite(hdr, sizeof(int), 9, f);
    for (int i = 0; i < N_PARAMS; i++) {
        int n = PARAMS[i].n;
        fwrite(&n, sizeof(int), 1, f);
        fwrite(PARAMS[i].p, sizeof(float), (size_t)n, f);
    }
    fclose(f);
    return 0;
}

int transformer_load_weights(const char *path) {
    if (!initialized) return -1;
    FILE *f = fopen(path, "rb");
    if (!f) return -1;
    int hdr[9];
    if (fread(hdr, sizeof(int), 9, f) != 9) { fclose(f); return -1; }
    if (hdr[0] != WEIGHT_MAGIC || hdr[1] != WEIGHT_VERSION) { fclose(f); return -2; }
    if (hdr[2] != CFG.vocab || hdr[3] != CFG.dim || hdr[4] != CFG.n_heads ||
        hdr[5] != CFG.n_layers || hdr[6] != CFG.seq_len || hdr[7] != CFG.ffn_dim ||
        hdr[8] != N_PARAMS) {
        fclose(f);
        return -3; /* config mismatch */
    }
    for (int i = 0; i < N_PARAMS; i++) {
        int n = 0;
        if (fread(&n, sizeof(int), 1, f) != 1 || n != PARAMS[i].n) { fclose(f); return -1; }
        if (fread(PARAMS[i].p, sizeof(float), (size_t)n, f) != (size_t)n) { fclose(f); return -1; }
    }
    fclose(f);
    return 0;
}

/* ================= Self-test ================= */

/* Finite-difference gradient check on the current (small) model plus a
 * short overfit run. Returns 0 on success. Call after transformer_init
 * with a tiny configuration, e.g. (8, 2, 2, 1, 4, 256). */
int transformer_self_test(void) {
    if (!initialized) return -1;
    int B = 2, T = CFG.seq_len < 4 ? CFG.seq_len : 4;
    Activations *A = activations_alloc(B, T);
    for (int i = 0; i < B * T; i++) {
        A->tokens[i] = (i * 37 + 11) % CFG.vocab;
        A->targets[i] = (i * 53 + 7) % CFG.vocab;
    }

    forward(A);
    float base_loss = A->loss;
    backward(A);

    int checked = 0, failed = 0;
    const float eps = 1e-3f;
    long total_params = 0;
    for (int pi = 0; pi < N_PARAMS; pi++) total_params += PARAMS[pi].n;
    int exhaustive = total_params <= 20000;
    for (int pi = 0; pi < N_PARAMS; pi++) {
        Param *q = &PARAMS[pi];
        int samples = exhaustive ? q->n : (q->n < 3 ? q->n : 3);
        for (int s = 0; s < samples; s++) {
            int idx = exhaustive ? s : (int)(rng_next() % (unsigned int)q->n);
            float analytic = q->g[idx];
            float orig = q->p[idx];

            q->p[idx] = orig + eps;
            forward(A);
            float lp = A->loss;

            q->p[idx] = orig - eps;
            forward(A);
            float lm = A->loss;

            q->p[idx] = orig;
            float numeric = (lp - lm) / (2.0f * eps);
            float denom = fabsf(analytic) + fabsf(numeric) + 1e-3f;
            float rel = fabsf(analytic - numeric) / denom;
            checked++;
            if (rel > 2e-2f && fabsf(analytic - numeric) > 1e-3f) {
                failed++;
                fprintf(stderr, "[self-test] grad mismatch param %d idx %d: "
                                "analytic %.6f numeric %.6f rel %.3f\n",
                        pi, idx, (double)analytic, (double)numeric, (double)rel);
            }
        }
    }

    /* restore a clean forward for the overfit run */
    forward(A);
    fprintf(stderr, "[self-test] gradient check: %d checked, %d failed "
                    "(loss %.4f)\n", checked, failed, (double)base_loss);

    /* Overfit check: a handful of Adam steps on the same fixed batch must
     * clearly reduce the loss, which exercises the optimizer and the
     * training loop end to end. */
    float before = A->loss;
    for (int s = 1; s <= 20; s++) {
        forward(A);
        backward(A);
        adam_step(0.05f, s, 0.9f, 0.999f, 1e-8f, 0.0f);
    }
    forward(A);
    float after = A->loss;
    fprintf(stderr, "[self-test] overfit check: loss %.4f -> %.4f\n",
            (double)before, (double)after);
    if (!(after < before * 0.9f)) failed++;

    activations_free(A);
    return failed == 0 ? 0 : 1;
}
