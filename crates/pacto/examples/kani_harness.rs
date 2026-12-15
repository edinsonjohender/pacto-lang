//! Writes a crate that asks Kani what Pacto already answered: does each accepted body keep its contract?
//!
//! Kani reads the compiled Rust with machine integers and knows nothing of Pacto's symbolic executor or of
//! Z3's unbounded ones. A body both accept has been read twice, by two tools that share no code.
//!
//! usage: cargo run --example kani_harness -- <specs dir> <fixtures dir> <out dir>

use pacto::ast::Base;
use pacto::ir::{self, Module, Operation, Var};
use pacto_core::{guard, rustgen};
use std::path::Path;

/// The end of every harness name. Kani picks harnesses by a piece of their name: with this ending,
/// `reserve` is no longer a piece of `reserve_kit`.
const KEPT: &str = "_keeps_its_contract";

/// Why an operation gets no harness, or `None` if it gets one.
fn left_out(op: &Operation, body: &str) -> Option<&'static str> {
    let looped = |text: &str| ["while ", "for ", "loop "].iter().any(|word| text.contains(word));
    if !op.hosts().is_empty() {
        Some("reaches the outside: a harness would need a model of the host")
    } else if op.inputs.iter().chain(&op.outputs).any(|var| var.part.is_some()) {
        Some("takes or returns an entity")
    } else if op.wrapping {
        Some("is a wrapping operation: the harness evaluates contracts over integers, and its contract is over words")
    } else if looped(body) {
        Some("has a loop: Kani needs a bound that the contract does not give")
    } else {
        None
    }
}

fn condition(term: &ir::Term, vars: &[&Var]) -> String {
    let lookup = |name: &str| (name.to_string(), vars.iter().any(|var| var.name == name && var.ty == Base::Bool));
    guard::expr(term, &lookup)
}

fn list(terms: &[&ir::Term], vars: &[&Var]) -> String {
    let all: Vec<String> = terms.iter().map(|term| condition(term, vars)).collect();
    format!("&[{}]", all.join(", "))
}

/// What must hold of the outputs once the operation returns values.
fn returned(op: &Operation, vars: &[&Var]) -> String {
    let errors: Vec<&ir::Term> = op.errors.iter().map(|case| &case.when.term).collect();
    let kept: Vec<&ir::Term> = op.outputs.iter().flat_map(|var| &var.refinements).chain(&op.ensures).map(|clause| &clause.term).collect();
    let never: Vec<&ir::Term> = op.never.iter().map(|clause| &clause.term).collect();
    format!(
        "assert!(guard::none({}), \"an error applied\");\n            assert!(guard::holds({}), \"ensures\");\n            assert!(guard::none({}), \"never\");",
        list(&errors, vars),
        list(&kept, vars),
        list(&never, vars)
    )
}

/// One arm per declared error: it applies, and none declared before it does.
fn failed(op: &Operation, vars: &[&Var]) -> String {
    let mut arms = String::new();
    for (index, case) in op.errors.iter().enumerate() {
        let earlier: Vec<&ir::Term> = op.errors[..index].iter().map(|case| &case.when.term).collect();
        arms.push_str(&format!(
            "        Err(super::{}::{}) => {{\n            assert!(guard::none({}), \"an earlier error applied\");\n            assert!(guard::holds({}), \"error without its condition\");\n        }}\n",
            rustgen::error_enum_name(op),
            case.name,
            list(&earlier, vars),
            list(&[&case.when.term], vars)
        ));
    }
    arms
}

fn harness(op: &Operation) -> String {
    let vars: Vec<&Var> = op.inputs.iter().chain(&op.outputs).collect();
    let inputs: String = op.inputs.iter().map(|var| format!("    let {}: {} = kani::any();\n", var.name, var.ty.name())).collect();
    let assumed: Vec<&ir::Term> =
        op.inputs.iter().flat_map(|var| &var.refinements).chain(&op.requires).map(|clause| &clause.term).collect();
    let names: Vec<&str> = op.outputs.iter().map(|var| var.name.as_str()).collect();
    let pattern = if names.len() == 1 { names[0].to_string() } else { format!("({})", names.join(", ")) };
    let args: Vec<&str> = op.inputs.iter().map(|var| var.name.as_str()).collect();
    let call = format!("super::{}({})", op.name, args.join(", "));
    let checks = returned(op, &vars);
    let judged = if op.errors.is_empty() {
        format!("    let {pattern} = {call};\n    {{\n            {checks}\n    }}\n")
    } else {
        format!("    match {call} {{\n        Ok({pattern}) => {{\n            {checks}\n        }}\n{}    }}\n", failed(op, &vars))
    };
    format!("#[kani::proof]\nfn {}{KEPT}() {{\n{inputs}    kani::assume(guard::holds({}));\n{judged}}}\n", op.name, list(&assumed, &vars))
}

/// The accepted body of every operation of a module, or `None` if one is missing.
fn bodies(module: &Module, fixtures: &Path) -> Option<Vec<String>> {
    let last = |op: &Operation| (1..).map_while(|n| std::fs::read_to_string(fixtures.join(&op.name).join(format!("{n}.rs"))).ok()).last();
    module.ops.iter().map(last).collect()
}

struct Written {
    harnesses: Vec<String>,
    skipped: Vec<String>,
}

fn module_file(stem: &str, module: &Module, bodies: &[String], written: &mut Written) -> String {
    let mut proofs = String::new();
    for (op, body) in module.ops.iter().zip(bodies) {
        match left_out(op, body) {
            Some(reason) => written.skipped.push(format!("{}\t{reason}", op.id)),
            None => {
                written.harnesses.push(format!("m_{stem}::proofs::{}{KEPT}", op.name));
                proofs.push_str(&harness(op));
            }
        }
    }
    let source = rustgen::module(module, bodies);
    format!("{source}\n#[cfg(kani)]\n#[allow(unused_variables, unused_parens)]\nmod proofs {{\nuse crate::guard;\n\n{proofs}}}\n")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [specs, fixtures, out] = args.as_slice() else { panic!("usage: kani_harness <specs dir> <fixtures dir> <out dir>") };
    let (fixtures, out) = (Path::new(fixtures), Path::new(out));
    std::fs::create_dir_all(out.join("src")).unwrap();
    let mut paths: Vec<_> = std::fs::read_dir(specs).unwrap().map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    let mut written = Written { harnesses: Vec::new(), skipped: Vec::new() };
    let mut root = String::from("#![allow(dead_code, clippy::all)]\nmod guard;\n");
    for path in paths {
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        let module = pacto::compile(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // A module with stores has generated code beyond its operations: out of reach of a lone file.
        let Some(bodies) = bodies(&module, &fixtures.join(&stem)).filter(|_| module.stores.is_empty()) else {
            written.skipped.extend(module.ops.iter().map(|op| format!("{}\tits module has stores", op.id)));
            continue;
        };
        std::fs::write(out.join(format!("src/m_{stem}.rs")), module_file(&stem, &module, &bodies, &mut written)).unwrap();
        root.push_str(&format!("mod m_{stem};\n"));
    }
    let manifest = "[package]\nname = \"pacto-kani\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n\n[lints.rust]\nunexpected_cfgs = { level = \"allow\" }\n";
    std::fs::write(out.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(out.join("src/guard.rs"), guard::RUNTIME).unwrap();
    std::fs::write(out.join("src/lib.rs"), root).unwrap();
    std::fs::write(out.join("harnesses.txt"), written.harnesses.join("\n") + "\n").unwrap();
    std::fs::write(out.join("skipped.tsv"), written.skipped.join("\n") + "\n").unwrap();
    println!("{} harnesses, {} operations left out", written.harnesses.len(), written.skipped.len());
}
