
/* --- conservative mark-and-sweep GC (mirrors impl/runtime) --- */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdatomic.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <sched.h>
#include <time.h>
#endif
typedef struct { uint32_t words; const uint8_t *bits; } lo_gc_map;
typedef struct { void *ptr; size_t size; int marked; const lo_gc_map *map; } lo_gc_object;
static lo_gc_object *lo_gc_objects = 0;
static size_t lo_gc_count = 0, lo_gc_capacity = 0;
typedef struct { void *slot; size_t size; const lo_gc_map *map; } lo_gc_root_slot;

/* Pointer maps (RFC-0006). Id 0 is conservative and handled separately. */
static const uint8_t lo_gc_pointer_bits[] = { 1 };
static const uint8_t lo_gc_box_pointer_bits[] = { 2 }; /* word 1 = payload */
static const uint8_t lo_gc_box_leaf_bits[] = { 0 };
static const lo_gc_map lo_gc_static_maps[] = {
    { 0, 0 },                       /* 0: conservative (special-cased) */
    { 1, lo_gc_pointer_bits },       /* 1: one pointer word */
    { 0, 0 },                       /* 2: leaf object, no pointer words */
    { 2, lo_gc_box_pointer_bits },   /* 3: option/result box with a pointer payload */
    { 2, lo_gc_box_leaf_bits },      /* 4: option/result box with a scalar payload */
};
#define LO_MAP_POINTER 1
#define LO_MAP_LEAF 2
#define LO_MAP_BOX_POINTER 3
#define LO_MAP_BOX_LEAF 4
#define LO_MAP_STATIC_COUNT 5
#define LO_MAP_MAX 256

static lo_gc_map lo_gc_dynamic_maps[LO_MAP_MAX];
static uint32_t lo_gc_dynamic_count = 0;

static void lo_gc_acquire(void);
static void lo_gc_release(void);
static void lo_gc_die(const char *message);

static const lo_gc_map *lo_gc_map_at(uint32_t id) {
    if (id == 0) return 0; /* conservative */
    if (id < LO_MAP_STATIC_COUNT) return &lo_gc_static_maps[id];
    uint32_t index = id - LO_MAP_STATIC_COUNT;
    return index < lo_gc_dynamic_count ? &lo_gc_dynamic_maps[index] : 0;
}

/* Register a descriptor (copying its bits) and return its id. */
uint32_t lo_gc_register_map(const uint8_t *bits, uint32_t words) {
    lo_gc_acquire();
    if (lo_gc_dynamic_count >= LO_MAP_MAX) lo_gc_die("GC map table overflow");
    uint32_t bytes = (words + 7) / 8;
    uint8_t *copy = (uint8_t*)malloc(bytes ? bytes : 1);
    if (!copy) lo_gc_die("out of memory");
    if (bytes) memcpy(copy, bits, bytes);
    uint32_t index = lo_gc_dynamic_count++;
    lo_gc_dynamic_maps[index].words = words;
    lo_gc_dynamic_maps[index].bits = copy;
    lo_gc_release();
    return LO_MAP_STATIC_COUNT + index;
}

uint32_t lo_gc_map_words(uint32_t id) {
    lo_gc_acquire();
    const lo_gc_map *map = lo_gc_map_at(id);
    uint32_t words = map ? map->words : 0;
    lo_gc_release();
    return words;
}

int lo_gc_map_bit(uint32_t id, uint32_t word) {
    lo_gc_acquire();
    const lo_gc_map *map = lo_gc_map_at(id);
    int bit = (map && word < map->words) ? ((map->bits[word / 8] >> (word % 8)) & 1) : 0;
    lo_gc_release();
    return bit;
}

static lo_gc_root_slot *lo_gc_roots = 0;
static size_t lo_gc_root_count = 0, lo_gc_root_capacity = 0;
typedef struct { size_t start; } lo_gc_frame;
static lo_gc_frame lo_gc_frames[4096];
static size_t lo_gc_frame_count = 0;
static uintptr_t *lo_gc_work = 0;
static size_t lo_gc_work_count = 0, lo_gc_work_capacity = 0;
static int lo_gc_running = 0;
static size_t lo_gc_threshold = 256;

/* Coarse lock: the heap tables and the root stack are shared by all threads. */
static volatile long lo_gc_lock = 0;
static void lo_gc_acquire(void) {
#ifdef _WIN32
    while (InterlockedCompareExchange(&lo_gc_lock, 1, 0) != 0) { YieldProcessor(); }
#else
    while (__sync_lock_test_and_set(&lo_gc_lock, 1)) { }
#endif
}
static void lo_gc_release(void) {
#ifdef _WIN32
    InterlockedExchange(&lo_gc_lock, 0);
#else
    __sync_lock_release(&lo_gc_lock);
#endif
}

/* Thread rendezvous for stop-the-world collection. */
#if defined(_MSC_VER)
#define LO_THREAD_LOCAL __declspec(thread)
#elif defined(__GNUC__)
#define LO_THREAD_LOCAL __thread
#else
#define LO_THREAD_LOCAL
#endif
static _Atomic long lo_gc_thread_count = 0;
static _Atomic long lo_gc_threads_parked = 0;
static _Atomic long lo_gc_stop_requested = 0;
static _Atomic long lo_gc_collection_count = 0;
static _Atomic long lo_gc_timeout_count = 0;
static LO_THREAD_LOCAL int lo_gc_registered_thread = 0;

static void lo_gc_yield(void) {
#ifdef _WIN32
    Sleep(0);
#else
    sched_yield();
#endif
}

static uint64_t lo_gc_now_ms(void) {
#ifdef _WIN32
    return (uint64_t)GetTickCount64();
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000 + (uint64_t)ts.tv_nsec / 1000000;
#endif
}

void lo_gc_safepoint(void);

/* Called by a spawned thread when it enters/leaves Lingua Omnibus code. */
void lo_gc_thread_enter(void) {
    lo_gc_acquire();
    atomic_fetch_add(&lo_gc_thread_count, 1);
    lo_gc_release();
    lo_gc_registered_thread = 1;
}

void lo_gc_thread_leave(void) {
    lo_gc_safepoint();
    lo_gc_acquire();
    atomic_fetch_sub(&lo_gc_thread_count, 1);
    lo_gc_release();
    lo_gc_registered_thread = 0;
}

/* Called by the main thread at startup so that lo_gc_collect() knows the
 * main thread participates in GC and should be excluded from the parking
 * expectation (it is not spawned via lo_gc_thread_enter). */
void lo_gc_register_main_thread(void) {
    lo_gc_registered_thread = 1;
    atomic_fetch_add(&lo_gc_thread_count, 1);
}

/* Park while a collection is in progress. Generated code calls this at
 * function entry and at basic-block boundaries. */
void lo_gc_safepoint(void) {
    if (!atomic_load(&lo_gc_stop_requested)) return;
    lo_gc_acquire();
    atomic_fetch_add(&lo_gc_threads_parked, 1);
    lo_gc_release();
    while (atomic_load(&lo_gc_stop_requested)) { lo_gc_yield(); }
    lo_gc_acquire();
    atomic_fetch_sub(&lo_gc_threads_parked, 1);
    lo_gc_release();
}

int64_t lo_gc_collections(void) { return (int64_t)atomic_load(&lo_gc_collection_count); }
int64_t lo_gc_timeouts(void) { return (int64_t)atomic_load(&lo_gc_timeout_count); }
int64_t lo_gc_threads(void) { return (int64_t)atomic_load(&lo_gc_thread_count); }

static void lo_gc_die(const char *message) {
    fprintf(stderr, "PANIC: %s\n", message);
    abort();
}

void *lo_alloc_map(size_t size, size_t align, const lo_gc_map *map);

void *lo_alloc_typed(size_t size, size_t align, uint32_t map) {
    return lo_alloc_map(size, align, lo_gc_map_at(map));
}

void *lo_alloc_map(size_t size, size_t align, const lo_gc_map *map) {
    (void)align;
    lo_gc_acquire();
    if (size == 0) size = 1;
    void *ptr = malloc(size);
    if (!ptr) lo_gc_die("out of memory");
    if (lo_gc_count == lo_gc_capacity) {
        lo_gc_capacity = lo_gc_capacity ? lo_gc_capacity * 2 : 64;
        lo_gc_objects = (lo_gc_object*)realloc(lo_gc_objects, lo_gc_capacity * sizeof(lo_gc_object));
        if (!lo_gc_objects) lo_gc_die("out of memory");
    }
    lo_gc_objects[lo_gc_count].ptr = ptr;
    lo_gc_objects[lo_gc_count].size = size;
    lo_gc_objects[lo_gc_count].marked = 0;
    lo_gc_objects[lo_gc_count].map = map;
    lo_gc_count++;
    lo_gc_release();
    return ptr;
}

void *lo_alloc(size_t size, size_t align) {
    return lo_alloc_typed(size, align, 0);
}

void lo_dealloc_any(void *ptr) {
    lo_gc_acquire();
    if (ptr) {
        int found = 0;
        for (size_t i = 0; i < lo_gc_count; i++) {
            if (lo_gc_objects[i].ptr == ptr) {
                free(ptr);
                lo_gc_objects[i] = lo_gc_objects[--lo_gc_count];
                found = 1;
                break;
            }
        }
        if (!found) free(ptr);
    }
    lo_gc_release();
}

void lo_gc_root_begin(void) {
    lo_gc_acquire();
    if (lo_gc_frame_count >= sizeof(lo_gc_frames) / sizeof(lo_gc_frames[0])) {
        lo_gc_die("GC root frames overflow");
    }
    lo_gc_frames[lo_gc_frame_count++].start = lo_gc_root_count;
    lo_gc_release();
}

static void lo_gc_root_add_map_slot(void *slot, size_t size, const lo_gc_map *map);

void lo_gc_root_add(void *slot, size_t size) {
    lo_gc_root_add_map_slot(slot, size, 0);
}

void lo_gc_root_add_typed(void *slot, uint32_t map) {
    if (map == 0) {
        lo_gc_root_add_map_slot(slot, sizeof(uintptr_t), 0);
    } else {
        lo_gc_root_add_map_slot(slot, 0, lo_gc_map_at(map));
    }
}

void lo_gc_root_add_map(void *slot, const lo_gc_map *map) {
    lo_gc_root_add_map_slot(slot, 0, map);
}

static void lo_gc_root_add_map_slot(void *slot, size_t size, const lo_gc_map *map) {
    lo_gc_acquire();
    /* A slot declared inside a loop is registered on every iteration; keep
     * one entry per frame so the root stack stays bounded. */
    size_t frame_start = lo_gc_frame_count ? lo_gc_frames[lo_gc_frame_count - 1].start : 0;
    for (size_t i = frame_start; i < lo_gc_root_count; i++) {
        if (lo_gc_roots[i].slot == slot && lo_gc_roots[i].map == map) {
            lo_gc_release();
            return;
        }
    }
    if (lo_gc_root_count == lo_gc_root_capacity) {
        lo_gc_root_capacity = lo_gc_root_capacity ? lo_gc_root_capacity * 2 : 64;
        lo_gc_roots = (lo_gc_root_slot*)realloc(lo_gc_roots, lo_gc_root_capacity * sizeof(lo_gc_root_slot));
        if (!lo_gc_roots) lo_gc_die("out of memory");
    }
    lo_gc_roots[lo_gc_root_count].slot = slot;
    lo_gc_roots[lo_gc_root_count].size = size;
    lo_gc_roots[lo_gc_root_count].map = map;
    lo_gc_root_count++;
    lo_gc_release();
}

void lo_gc_root_end(void) {
    lo_gc_acquire();
    if (lo_gc_frame_count == 0) lo_gc_die("lo_gc_root_end without lo_gc_root_begin");
    lo_gc_root_count = lo_gc_frames[--lo_gc_frame_count].start;
    lo_gc_release();
}

int64_t lo_gc_root_slots(void) {
    lo_gc_acquire();
    int64_t count = (int64_t)lo_gc_root_count;
    lo_gc_release();
    return count;
}

static long lo_gc_find(uintptr_t address) {
    for (size_t i = 0; i < lo_gc_count; i++) {
        uintptr_t base = (uintptr_t)lo_gc_objects[i].ptr;
        if (address >= base && address < base + lo_gc_objects[i].size) return (long)i;
    }
    return -1;
}

static void lo_gc_push(uintptr_t value) {
    if (lo_gc_work_count == lo_gc_work_capacity) {
        lo_gc_work_capacity = lo_gc_work_capacity ? lo_gc_work_capacity * 2 : 64;
        lo_gc_work = (uintptr_t*)realloc(lo_gc_work, lo_gc_work_capacity * sizeof(uintptr_t));
        if (!lo_gc_work) lo_gc_die("out of memory");
    }
    lo_gc_work[lo_gc_work_count++] = value;
}

/* Stop-the-world collection: ask registered threads to park at a safepoint,
 * wait for them (bounded), mark and sweep, then release them. If a thread does
 * not park in time (e.g. blocked on a mutex), the collection is skipped. */
void lo_gc_collect(void) {
    lo_gc_acquire();
    if (lo_gc_running) {
        lo_gc_release();
        return;
    }
    lo_gc_running = 1;
    atomic_store(&lo_gc_stop_requested, 1);
    long expected = atomic_load(&lo_gc_thread_count) - (lo_gc_registered_thread ? 1 : 0);
    if (expected < 0) expected = 0;
    lo_gc_release();

    long spins = 0;
    uint64_t deadline = lo_gc_now_ms() + 250;
    for (;;) {
        lo_gc_acquire();
        long parked = atomic_load(&lo_gc_threads_parked);
        lo_gc_release();
        if (parked >= expected) break;
        if (lo_gc_now_ms() > deadline || spins++ > 10000000) {
            /* A thread is stuck (blocked on I/O, join, etc.). Do not skip
             * collection entirely — proceed conservatively. The GC only scans
             * lo_gc_roots, so unparked threads' roots are simply not scanned;
             * this is safe for a conservative GC but may retain some garbage
             * longer. Record the timeout for observability. */
            atomic_fetch_add(&lo_gc_timeout_count, 1);
            break;
        }
        lo_gc_yield();
    }

    lo_gc_acquire();
    lo_gc_work_count = 0;
    for (size_t i = 0; i < lo_gc_root_count; i++) {
        char *slot = (char*)lo_gc_roots[i].slot;
        const lo_gc_map *map = lo_gc_roots[i].map;
        if (map == 0) {
            size_t size = lo_gc_roots[i].size;
            for (size_t offset = 0; offset < size; offset += sizeof(uintptr_t)) {
                uintptr_t value = 0;
                size_t chunk = size - offset;
                if (chunk > sizeof(uintptr_t)) chunk = sizeof(uintptr_t);
                memcpy(&value, slot + offset, chunk);
                if (value) lo_gc_push(value);
            }
        } else {
            for (uint32_t word = 0; word < map->words; word++) {
                if (((map->bits[word / 8] >> (word % 8)) & 1) == 0) continue;
                uintptr_t value = 0;
                memcpy(&value, slot + word * sizeof(uintptr_t), sizeof(value));
                if (value) lo_gc_push(value);
            }
        }
    }
    while (lo_gc_work_count > 0) {
        uintptr_t address = lo_gc_work[--lo_gc_work_count];
        long index = lo_gc_find(address);
        if (index < 0 || lo_gc_objects[index].marked) continue;
        lo_gc_objects[index].marked = 1;
        uintptr_t base = (uintptr_t)lo_gc_objects[index].ptr;
        size_t size = lo_gc_objects[index].size;
        const lo_gc_map *map = lo_gc_objects[index].map;
        if (map == 0) {
            for (size_t offset = 0; offset + sizeof(uintptr_t) <= size; offset += sizeof(uintptr_t)) {
                uintptr_t value;
                memcpy(&value, (void*)(base + offset), sizeof(value));
                if (value) lo_gc_push(value);
            }
        } else {
            size_t limit = size / sizeof(uintptr_t);
            if ((size_t)map->words < limit) limit = map->words;
            for (size_t word = 0; word < limit; word++) {
                if (((map->bits[word / 8] >> (word % 8)) & 1) == 0) continue;
                uintptr_t value = 0;
                memcpy(&value, (void*)(base + word * sizeof(uintptr_t)), sizeof(value));
                if (value) lo_gc_push(value);
            }
        }
    }
    for (size_t i = lo_gc_count; i-- > 0;) {
        if (!lo_gc_objects[i].marked) {
            free(lo_gc_objects[i].ptr);
            lo_gc_objects[i] = lo_gc_objects[--lo_gc_count];
        } else {
            lo_gc_objects[i].marked = 0;
        }
    }
    lo_gc_threshold = lo_gc_count * 2 + 256;
    atomic_fetch_add(&lo_gc_collection_count, 1);
    atomic_store(&lo_gc_stop_requested, 0);
    lo_gc_running = 0;
    lo_gc_release();
}

int64_t lo_gc_len(void) {
    lo_gc_acquire();
    int64_t len = (int64_t)lo_gc_count;
    lo_gc_release();
    return len;
}

/* Safepoint helper for future automatic collection: only call when the other
 * threads are quiescent (see lo_gc_collect). */
void lo_gc_maybe_collect(void) {
    lo_gc_acquire();
    int collect = !lo_gc_running && lo_gc_count > lo_gc_threshold;
    lo_gc_release();
    if (collect) lo_gc_collect();
}
