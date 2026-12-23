//! Architecture emitters for Lingua Omnibus.
//!
//! These targets emit assembly only at spec-0.1; they are not runnable
//! without a cross-linker and emulator.
pub mod arm64;
pub mod powerpc;
pub mod riscv64;
