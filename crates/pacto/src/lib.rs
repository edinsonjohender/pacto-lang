//! The Pacto toolchain: the language core plus Z3, rustc, generators and state on disk.

#![allow(clippy::result_large_err)]

pub use pacto_core::{ast, body, check, compile, diag, ir, lexer, limits, parser, prompt, rustgen, smt, verify};

pub mod assemble;
pub mod commands;
pub mod config;
pub mod doctor;
pub mod exceptions;
pub mod generate;
pub mod init;
pub mod judge;
pub mod lock;
pub mod mcp;
pub mod metrics;
pub mod project;
pub mod secrets;
pub mod session;
pub mod setup;
pub mod solver_install;
pub mod z3;
