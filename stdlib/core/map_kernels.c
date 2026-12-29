/* map_kernels.c - string-keyed maps for Lingua Omnibus.
 *
 * Values are 8-byte words (strings and pointers are stored as int64_t).
 * The map object and its entry array are GC-managed; keys and values are
 * traced conservatively through the entry array.
 */
#include <stdint.h>
#include <string.h>

typedef struct {
    const char *key;
    int64_t value;
} lo_map_entry;

typedef struct {
    lo_map_entry *entries;
    int32_t len;
    int32_t cap;
} lo_map;

int64_t lo_map_new(void) {
    lo_map *map = (lo_map *)lo_alloc(sizeof(lo_map), 8);
    if (!map) return 0;
    map->entries = 0;
    map->len = 0;
    map->cap = 0;
    return (int64_t)(intptr_t)map;
}

static void lo_map_reserve(lo_map *map, int32_t need) {
    if (need <= map->cap) return;
    int32_t cap = map->cap ? map->cap * 2 : 8;
    while (cap < need) cap *= 2;
    lo_map_entry *entries = (lo_map_entry *)lo_alloc(
        (size_t)cap * sizeof(lo_map_entry), 8);
    if (!entries) return;
    memset(entries, 0, (size_t)cap * sizeof(lo_map_entry));
    for (int32_t i = 0; i < map->len; i++) entries[i] = map->entries[i];
    map->entries = entries;
    map->cap = cap;
}

void lo_map_set(int64_t handle, const char *key, int64_t value) {
    lo_map *map = (lo_map *)(intptr_t)handle;
    if (!map) return;
    for (int32_t i = 0; i < map->len; i++) {
        if (strcmp(map->entries[i].key, key) == 0) {
            map->entries[i].value = value;
            return;
        }
    }
    lo_map_reserve(map, map->len + 1);
    if (map->len >= map->cap) return;
    map->entries[map->len].key = key;
    map->entries[map->len].value = value;
    map->len++;
}

int64_t lo_map_get(int64_t handle, const char *key) {
    lo_map *map = (lo_map *)(intptr_t)handle;
    if (!map) return 0;
    for (int32_t i = 0; i < map->len; i++) {
        if (strcmp(map->entries[i].key, key) == 0) return map->entries[i].value;
    }
    return 0;
}

int32_t lo_map_has(int64_t handle, const char *key) {
    lo_map *map = (lo_map *)(intptr_t)handle;
    if (!map) return 0;
    for (int32_t i = 0; i < map->len; i++) {
        if (strcmp(map->entries[i].key, key) == 0) return 1;
    }
    return 0;
}

int32_t lo_map_len(int64_t handle) {
    lo_map *map = (lo_map *)(intptr_t)handle;
    return map ? map->len : 0;
}

const char *lo_map_key_at(int64_t handle, int32_t index) {
    lo_map *map = (lo_map *)(intptr_t)handle;
    if (!map || index < 0 || index >= map->len) return "";
    return map->entries[index].key;
}

int32_t lo_map_remove(int64_t handle, const char *key) {
    lo_map *map = (lo_map *)(intptr_t)handle;
    if (!map) return 0;
    for (int32_t i = 0; i < map->len; i++) {
        if (strcmp(map->entries[i].key, key) == 0) {
            map->entries[i] = map->entries[map->len - 1];
            map->len--;
            return 1;
        }
    }
    return 0;
}
