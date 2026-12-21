//! Lingua Omnibus Bin-Addon
//!
//! Un addon CLI pentru compilatorul Lingua Omnibus care permite
//! apelarea de cod binar (ASM) din cod LO prin FFI (Foreign Function Interface).
//!
//! Addon-ul:
//!   1. Citește un fișier `signatures.json` cu semnături de funcții binare.
//!   2. Compilează fișiere ASM (x86_64 / ARM64) în fișiere obiect (.o).
//!   3. Generează automat declarații `extern function` pentru LO.
//!   4. Se integrează în fluxul `loc build` pentru linkare.

pub mod compiler;
pub mod codegen;
pub mod integrate;
pub mod parser;

pub use parser::{parse_signatures, validate, SignatureFile, Function, Parameter, ParseError, ValidationError};
