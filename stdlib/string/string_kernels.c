/* Extended std.string kernels.
 *
 * Shared by the C and LLVM backends: the C backend embeds this file in its
 * translation unit; the LLVM backend compiles and links it next to the IR.
 * Indices and lengths are Unicode code points, matching len() (STD-004).
 */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Byte length of the UTF-8 sequence starting at p (1 for invalid bytes). */
int lo_utf8_seq_len(const unsigned char* p) {
    if (*p < 0x80) return 1;
    if ((*p >> 5) == 0x6) return 2;
    if ((*p >> 4) == 0xE) return 3;
    if ((*p >> 3) == 0x1E) return 4;
    return 1;
}

/* i-th Unicode code point of a UTF-8 string (TYPE-004: char is a code point). */
int32_t lo_str_char_at(const char* s, int32_t idx) {
    const unsigned char* p;
    int32_t n = 0;
    if (!s || idx < 0) return 0;
    p = (const unsigned char*)s;
    while (*p) {
        int32_t cp;
        int32_t bytes;
        if (*p < 0x80) { cp = *p; bytes = 1; }
        else if ((*p >> 5) == 0x6) { cp = ((*p & 0x1F) << 6) | (p[1] & 0x3F); bytes = 2; }
        else if ((*p >> 4) == 0xE) { cp = ((*p & 0x0F) << 12) | ((p[1] & 0x3F) << 6) | (p[2] & 0x3F); bytes = 3; }
        else if ((*p >> 3) == 0x1E) { cp = ((*p & 0x07) << 18) | ((p[1] & 0x3F) << 12) | ((p[2] & 0x3F) << 6) | (p[3] & 0x3F); bytes = 4; }
        else { cp = *p; bytes = 1; }
        if (n == idx) return cp;
        p += bytes;
        n++;
    }
    return 0;
}

/* Strip leading/trailing ASCII whitespace; freshly allocated. */
char* lo_str_trim(const char* s) {
    size_t start = 0;
    size_t end;
    char* out;
    if (!s) return (char*)"";
    end = strlen(s);
    while (start < end && (s[start] == ' ' || s[start] == '\t' || s[start] == '\n' || s[start] == '\r')) start++;
    while (end > start && (s[end - 1] == ' ' || s[end - 1] == '\t' || s[end - 1] == '\n' || s[end - 1] == '\r')) end--;
    out = (char*)malloc(end - start + 1);
    if (!out) return (char*)"";
    memcpy(out, s + start, end - start);
    out[end - start] = '\0';
    return out;
}

/* Code-point index of the first occurrence of sub in s, or -1. */
int32_t lo_str_index_of(const char* s, const char* sub) {
    const char* hit;
    const unsigned char* p;
    int32_t n = 0;
    if (!s || !sub) return -1;
    hit = strstr(s, sub);
    if (!hit) return -1;
    p = (const unsigned char*)s;
    while ((const char*)p < hit) {
        p += lo_utf8_seq_len(p);
        n++;
    }
    return n;
}

/* len code points starting at code-point index start; freshly allocated. */
char* lo_str_substring(const char* s, int32_t start, int32_t len) {
    const unsigned char* p;
    const unsigned char* begin;
    int32_t n = 0;
    int32_t bytes;
    char* out;
    if (!s || start < 0 || len < 0) return (char*)"";
    p = (const unsigned char*)s;
    while (*p && n < start) {
        p += lo_utf8_seq_len(p);
        n++;
    }
    begin = p;
    n = 0;
    while (*p && n < len) {
        p += lo_utf8_seq_len(p);
        n++;
    }
    bytes = (int32_t)(p - begin);
    out = (char*)malloc((size_t)bytes + 1);
    if (!out) return (char*)"";
    memcpy(out, begin, (size_t)bytes);
    out[bytes] = '\0';
    return out;
}

/* s repeated n times; freshly allocated. */
char* lo_str_repeat(const char* s, int32_t n) {
    size_t len;
    char* out;
    int32_t i;
    if (!s || n <= 0) return (char*)"";
    len = strlen(s);
    out = (char*)malloc(len * (size_t)n + 1);
    if (!out) return (char*)"";
    for (i = 0; i < n; i++) memcpy(out + (size_t)i * len, s, len);
    out[len * (size_t)n] = '\0';
    return out;
}

/* Decimal representation of an integer; freshly allocated. */
char* lo_i64_to_str(int64_t n) {
    char tmp[32];
    char* out;
    int written = snprintf(tmp, sizeof(tmp), "%lld", (long long)n);
    if (written < 0) return (char*)"";
    out = (char*)malloc((size_t)written + 1);
    if (!out) return (char*)"";
    memcpy(out, tmp, (size_t)written + 1);
    return out;
}

/* Parse a decimal integer; 0 when no digits are found. */
int32_t lo_str_parse_int(const char* s) {
    if (!s) return 0;
    return (int32_t)strtoll(s, NULL, 10);
}
