/* simd_kernels.c — Real SIMD intrinsics for std.simd
 *
 * Uses SSE/AVX intrinsics for actual vector operations.
 * Compile: cc -O3 -march=native -mavx2 -mfma -shared -o libsimd.so simd_kernels.c
 *
 * Lingua Omnibus calls these via FFI (extern function declarations).
 * Pointers are passed as int (cast to float* in C).
 */

#include <immintrin.h>
#include <stdint.h>
#include <string.h>
#include <math.h>

/* Load 4 floats from memory */
void simd_load_f32x4(float* dst, const float* src) {
    __m128 v = _mm_loadu_ps(src);
    _mm_storeu_ps(dst, v);
}

/* Store 4 floats to memory */
void simd_store_f32x4(float* dst, const float* src) {
    __m128 v = _mm_loadu_ps(src);
    _mm_storeu_ps(dst, v);
}

/* Add two f32x4 vectors */
void simd_add_f32x4(float* dst, const float* a, const float* b) {
    __m128 va = _mm_loadu_ps(a);
    __m128 vb = _mm_loadu_ps(b);
    __m128 vr = _mm_add_ps(va, vb);
    _mm_storeu_ps(dst, vr);
}

/* Subtract two f32x4 vectors */
void simd_sub_f32x4(float* dst, const float* a, const float* b) {
    __m128 va = _mm_loadu_ps(a);
    __m128 vb = _mm_loadu_ps(b);
    __m128 vr = _mm_sub_ps(va, vb);
    _mm_storeu_ps(dst, vr);
}

/* Multiply two f32x4 vectors */
void simd_mul_f32x4(float* dst, const float* a, const float* b) {
    __m128 va = _mm_loadu_ps(a);
    __m128 vb = _mm_loadu_ps(b);
    __m128 vr = _mm_mul_ps(va, vb);
    _mm_storeu_ps(dst, vr);
}

/* Divide two f32x4 vectors */
void simd_div_f32x4(float* dst, const float* a, const float* b) {
    __m128 va = _mm_loadu_ps(a);
    __m128 vb = _mm_loadu_ps(b);
    __m128 vr = _mm_div_ps(va, vb);
    _mm_storeu_ps(dst, vr);
}

/* FMA: a * b + c */
void simd_fma_f32x4(float* dst, const float* a, const float* b, const float* c) {
    __m128 va = _mm_loadu_ps(a);
    __m128 vb = _mm_loadu_ps(b);
    __m128 vc = _mm_loadu_ps(c);
    __m128 vr = _mm_fmadd_ps(va, vb, vc);
    _mm_storeu_ps(dst, vr);
}

/* Horizontal sum of f32x4 */
float simd_hsum_f32x4(const float* a) {
    __m128 va = _mm_loadu_ps(a);
    __m128 shuf = _mm_movehdup_ps(va);
    __m128 sums = _mm_add_ps(va, shuf);
    shuf = _mm_movehl_ps(shuf, sums);
    sums = _mm_add_ss(sums, shuf);
    return _mm_cvtss_f32(sums);
}

/* Dot product of two float arrays (length n) */
float simd_dot_f32(const float* a, const float* b, int n) {
    __m128 acc = _mm_setzero_ps();
    int i = 0;
    for (; i + 4 <= n; i += 4) {
        __m128 va = _mm_loadu_ps(a + i);
        __m128 vb = _mm_loadu_ps(b + i);
        acc = _mm_fmadd_ps(va, vb, acc);
    }
    float sum = simd_hsum_f32x4((float*)&acc);
    for (; i < n; i++) sum += a[i] * b[i];
    return sum;
}

/* RMSNorm: y = x / sqrt(mean(x^2) + eps) */
void simd_rms_norm(float* x, int n, float eps) {
    __m128 acc = _mm_setzero_ps();
    int i = 0;
    for (; i + 4 <= n; i += 4) {
        __m128 v = _mm_loadu_ps(x + i);
        acc = _mm_fmadd_ps(v, v, acc);
    }
    float sq = simd_hsum_f32x4((float*)&acc);
    for (; i < n; i++) sq += x[i] * x[i];
    float inv = 1.0f / sqrtf(sq / n + eps);
    __m128 vinv = _mm_set1_ps(inv);
    i = 0;
    for (; i + 4 <= n; i += 4) {
        __m128 v = _mm_loadu_ps(x + i);
        v = _mm_mul_ps(v, vinv);
        _mm_storeu_ps(x + i, v);
    }
    for (; i < n; i++) x[i] *= inv;
}

/* Softmax over array of n floats */
void simd_softmax(float* x, int n) {
    float m = x[0];
    for (int i = 1; i < n; i++) if (x[i] > m) m = x[i];
    __m128 vm = _mm_set1_ps(m);
    float sum = 0.0f;
    int i = 0;
    for (; i + 4 <= n; i += 4) {
        __m128 v = _mm_loadu_ps(x + i);
        v = _mm_sub_ps(v, vm);
        /* _mm_exp_ps not available in SSE; use scalar expf */
        float _tmp[4];
        _mm_storeu_ps(_tmp, v);
        for (int _i = 0; _i < 4; _i++) _tmp[_i] = expf(_tmp[_i]);
        v = _mm_loadu_ps(_tmp);
        _mm_storeu_ps(x + i, v);
    }
    /* fallback for remainder and sum */
    for (i = 0; i < n; i++) {
        if (i >= (n / 4) * 4) x[i] = expf(x[i] - m);
        sum += x[i];
    }
    __m128 vsum = _mm_set1_ps(sum);
    i = 0;
    for (; i + 4 <= n; i += 4) {
        __m128 v = _mm_loadu_ps(x + i);
        v = _mm_div_ps(v, vsum);
        _mm_storeu_ps(x + i, v);
    }
    for (; i < n; i++) x[i] /= sum;
}

/* ReLU: y = max(0, x) */
void simd_relu_f32x4(float* dst, const float* src) {
    __m128 v = _mm_loadu_ps(src);
    __m128 zero = _mm_setzero_ps();
    v = _mm_max_ps(v, zero);
    _mm_storeu_ps(dst, v);
}

/* SiLU: y = x * sigmoid(x) */
void simd_silu_f32x4(float* dst, const float* src) {
    __m128 v = _mm_loadu_ps(src);
    /* sigmoid approx: 1/(1+exp(-x)) — use scalar fallback for simplicity */
    float tmp[4];
    _mm_storeu_ps(tmp, v);
    for (int i = 0; i < 4; i++) tmp[i] = tmp[i] / (1.0f + expf(-tmp[i]));
    __m128 s = _mm_loadu_ps(tmp);
    v = _mm_mul_ps(v, s);
    _mm_storeu_ps(dst, v);
}