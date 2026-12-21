; fast_add.asm — Adună două numere întregi pe 32 de biți
; System V AMD64 ABI
;   RDI = a, RSI = b
;   Returnează RAX = a + b

section .text
global fast_add

fast_add:
    mov eax, edi    ; a → EAX
    add eax, esi    ; EAX += b
    ret             ; Returnează EAX
