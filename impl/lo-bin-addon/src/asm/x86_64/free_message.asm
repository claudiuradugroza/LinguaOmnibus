; free_message.asm — Implementare ASM x86_64 pentru free_message
; System V AMD64 ABI
; 
; int free_message(void* ptr)
;   - ptr în RDI
;   - Returnează 0=OK, -1=invalid, -2=double-free în RAX

section .rodata
align 8
ALLOC_MAGIC  equ 0x4C4F4F4F   ; "LOOM"
FREED_MAGIC  equ 0xDEADBEEF

section .text
global free_message

free_message:
    ; Verifică NULL
    test   rdi, rdi
    jz     .return_zero

    ; Calculează adresa header-ului (ptr - sizeof(alloc_header_t))
    ; alloc_header_t are 12 octeți (3 * uint32_t)
    lea    rax, [rdi - 12]
    
    ; Verifică magic
    cmp    dword [rax], ALLOC_MAGIC
    je     .is_allocated
    cmp    dword [rax], FREED_MAGIC
    je     .is_freed
    ; Pointer invalid
    mov    eax, -1
    ret

.is_freed:
    ; Double-free
    mov    eax, -2
    ret

.is_allocated:
    ; Marchează ca eliberat
    mov    dword [rax], FREED_MAGIC
    
    ; Eliberază memoria
    mov    rdi, rax
    call   free wrt ..plt
    
    mov    eax, 0
    ret

.return_zero:
    mov    eax, 0
    ret
