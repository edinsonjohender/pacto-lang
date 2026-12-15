//! Operations over machine words in the IR.
//!
//! In a wrapping operation every integer variable is a word: the proof is over bit-vectors. The
//! variables say so, and so does each place a clause names one, so that a clause can be translated
//! knowing nothing else.

use super::*;
use std::collections::BTreeMap;

fn each(op: &mut Operation, change: &dyn Fn(&mut Clause)) {
    let vars = op.inputs.iter_mut().chain(&mut op.outputs).flat_map(|var| &mut var.refinements);
    let cases = op.errors.iter_mut().map(|case| &mut case.when);
    vars.chain(&mut op.requires).chain(&mut op.ensures).chain(&mut op.never).chain(cases).for_each(change);
}

fn rewrite(term: &Term, leaf: &dyn Fn(&Term) -> Option<Term>) -> Term {
    match term {
        Term::Un { op, arg } => Term::Un { op: *op, arg: Box::new(rewrite(arg, leaf)) },
        Term::Bin { op, lhs, rhs } => Term::bin(*op, rewrite(lhs, leaf), rewrite(rhs, leaf)),
        other => leaf(other).unwrap_or_else(|| other.clone()),
    }
}

/// The operation with its integers as words.
pub(super) fn lifted(mut op: Operation) -> Operation {
    let ints = op.inputs.iter().chain(&op.outputs).filter_map(|var| match var.ty {
        Base::Int(int) => Some((var.name.clone(), int.bits)),
        Base::Bool => None,
    });
    let widths: BTreeMap<String, u32> = ints.collect();
    let word = |term: &Term| match term {
        Term::Var(name) => widths.get(name).map(|bits| Term::Word { name: name.clone(), bits: *bits }),
        _ => None,
    };
    each(&mut op, &|clause| clause.term = rewrite(&clause.term, &word));
    for var in op.inputs.iter_mut().chain(&mut op.outputs) {
        var.word = var.ty != Base::Bool;
    }
    Operation { wrapping: true, ..op }
}

/// Names, constants, comparisons and logic: a clause that reads the same over words and over integers.
fn plain(term: &Term) -> bool {
    match term {
        Term::Un { op, arg } => *op == UnOp::Not && plain(arg),
        Term::Bin { op, lhs, rhs } => !op.is_arithmetic() && !op.is_bitwise() && plain(lhs) && plain(rhs),
        Term::Round { .. } => false,
        _ => true,
    }
}

/// A wrapping operation as one over integers sees it: its variables are integers again, and of what
/// it promises only the clauses that mean the same on both sides are left.
pub(super) fn exported(mut op: Operation) -> Operation {
    op.ensures.retain(|clause| plain(&clause.term));
    op.never.retain(|clause| plain(&clause.term));
    for var in op.inputs.iter_mut().chain(&mut op.outputs) {
        var.refinements.retain(|clause| plain(&clause.term));
        var.word = false;
    }
    let integer = |term: &Term| match term {
        Term::Word { name, .. } => Some(Term::Var(name.clone())),
        _ => None,
    };
    each(&mut op, &|clause| clause.term = rewrite(&clause.term, &integer));
    Operation { wrapping: false, ..op }
}
