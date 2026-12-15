//! The Pacto language: text to checked IR, proof obligations and Rust.
//!
//! This crate is pure: it never touches the file system, starts a process or reads the clock.
//! Solvers, compilers and generators reach it through traits.

#![allow(clippy::result_large_err)]

pub mod architecture;
pub mod ast;
pub mod atomic;
pub mod body;
pub mod check;
pub mod depends;
pub mod diag;
pub mod flow;
pub mod guard;
pub mod ir;
pub mod judge;
pub mod lexer;
pub mod limits;
pub mod map;
pub mod observe;
pub mod parser;
pub mod project;
pub mod prompt;
pub mod quota;
pub mod rules;
pub mod rustgen;
pub mod scale;
pub mod smt;
pub mod store_rules;
pub mod surface;
pub mod transaction;
pub mod verify;
pub mod world;

/// Text → checked IR, or every error found.
pub fn compile(src: &str) -> Result<ir::Module, Vec<diag::Diagnostic>> {
    let mut file = parser::parse(src).map_err(|error| vec![error])?;
    let wrong = scale::resolve_alone(&mut file);
    if !wrong.is_empty() {
        return Err(wrong);
    }
    let errors = check::check(&file);
    if errors.is_empty() {
        Ok(ir::lower(&file))
    } else {
        Err(errors)
    }
}
