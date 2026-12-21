/* free_message.c — Funcții companion pentru gestionarea memoriei string-uri
 * 
 * Implementă alocare/eliberare/lungime pentru string-uri returnate din cod binar (ASM).
 * Folosește un header de metadate pentru a ține evidența mărimii și starea alocării.
 */

#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* Magic values pentru validarea pointerelor */
#define ALLOC_MAGIC  0x4C4F4F4Fu  /* "LOOM" */
#define FREED_MAGIC  0xDEADBEEFu

typedef struct {
    uint32_t magic;   /* ALLOC_MAGIC sau FREED_MAGIC */
    uint32_t flags;   /* Flag-uri pentru extensii viitoare */
    size_t  len;      /* Lungimea datelor (în octeți) */
} alloc_header_t;

/* Alocă un bloc de memorie cu header de metadate.
 * Returnează pointerul către datele utilizatorului (după header). */
void* get_message_alloc(const char* msg, size_t len) {
    if (msg == NULL && len > 0) {
        return NULL;
    }

    size_t total_size = sizeof(alloc_header_t) + len;
    alloc_header_t* header = (alloc_header_t*)malloc(total_size);
    if (header == NULL) {
        return NULL;
    }

    header->magic = ALLOC_MAGIC;
    header->flags = 0;
    header->len = len;

    if (msg != NULL) {
        memcpy(header + 1, msg, len);
    }

    /* Returnează pointerul după header */
    return (void*)(header + 1);
}

/* Eliberă un bloc alocat anterior cu get_message_alloc.
 * Returnează 0=OK, -1=invalid, -2=double-free. */
int free_message(void* ptr) {
    if (ptr == NULL) {
        return 0; /* free(NULL) este permis */
    }

    alloc_header_t* header = (alloc_header_t*)ptr - 1;

    if (header->magic == FREED_MAGIC) {
        return -2; /* Double-free */
    }

    if (header->magic != ALLOC_MAGIC) {
        return -1; /* Pointer invalid */
    }

    header->magic = FREED_MAGIC;
    free(header);
    return 0;
}

/* Returnează lungimea datelor alocate sau 0 dacă pointerul este invalid. */
size_t get_message_len(const void* ptr) {
    if (ptr == NULL) {
        return 0;
    }

    alloc_header_t* header = (alloc_header_t*)ptr - 1;

    if (header->magic != ALLOC_MAGIC && header->magic != FREED_MAGIC) {
        return 0;
    }

    return header->len;
}
