//! Pacto: an AI-first specification language.

#![allow(clippy::result_large_err)]

pub mod ast;
pub mod body;
pub mod check;
pub mod commands;
pub mod diag;
pub mod generate;
pub mod ir;
pub mod judge;
pub mod lexer;
pub mod limits;
pub mod mcp;
pub mod metrics;
pub mod parser;
pub mod rustgen;
pub mod session;
pub mod smt;
pub mod verify;

/// Text → checked IR, or every error found.
pub fn compile(src: &str) -> Result<ir::Module, Vec<diag::Diagnostic>> {
    let file = parser::parse(src).map_err(|error| vec![error])?;
    let errors = check::check(&file);
    if errors.is_empty() {
        Ok(ir::lower(&file))
    } else {
        Err(errors)
    }
}
