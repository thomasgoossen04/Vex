//! `vex` compiler and `vmm` package manager shared library.

pub mod ai_setup;
pub mod analyzer;
pub mod ast;
pub mod binder;
pub mod c_emitter;
pub mod c_import;
pub mod cfg;
pub mod cpp_import;
pub mod cpp_shim;
pub mod diagnostics;
pub mod doc;
pub mod doctest;
pub mod driver;
pub mod embed;
pub mod fmt;
pub mod lexer;
pub mod lsp;
pub mod lsp_imports;
pub mod lsp_index;
pub mod module_ir;
pub mod module_kinds;
pub mod parser;
pub mod progress;
pub mod reach;
pub mod span;
pub mod subset;
pub mod token;
pub mod toolchain;
pub mod types;
pub mod version;
pub mod vexup;
pub mod vmm;

#[cfg(test)]
mod tests;
