//! The verifier, measured: accepted bodies are changed in small ways and proved again.
//!
//! A change the verifier rejects is a mutant killed. One it accepts is either a different body that
//! also meets the contract, or a hole in the verifier. The survivors are listed in a reviewed file,
//! so a new one fails this test until someone has looked at it.

use pacto::ir::Operation;
use pacto::limits::Limits;
use pacto::z3::Solver;
use pacto_core::judge::prove;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every operation with the body that was accepted for it.
fn accepted() -> Vec<(Operation, String)> {
    let mut found = Vec::new();
    let mut specs: Vec<PathBuf> = std::fs::read_dir(root().join("specs/valid")).unwrap().map(|e| e.unwrap().path()).collect();
    specs.sort();
    for spec in specs {
        let stem = spec.file_stem().unwrap().to_string_lossy().to_string();
        for op in pacto::compile(&std::fs::read_to_string(&spec).unwrap()).unwrap().ops {
            let dir = root().join("fixtures").join(&stem).join(&op.name);
            let last = (1..).map_while(|n| std::fs::read_to_string(dir.join(format!("{n}.rs"))).ok()).last();
            found.push((op, last.unwrap().replace("\r\n", "\n")));
        }
    }
    found
}

const SWAPS: [(&str, &str); 13] = [
    (" + ", " - "),
    (" - ", " + "),
    (" * ", " + "),
    (" / ", " * "),
    (" % ", " / "),
    (" < ", " <= "),
    (" <= ", " < "),
    (" > ", " >= "),
    (" >= ", " > "),
    (" == ", " != "),
    (" != ", " == "),
    (" && ", " || "),
    (" || ", " && "),
];

/// Where a whole number starts in `line`, and how long it is: not part of a name or a type.
fn numbers(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at].is_ascii_digit() && (at == 0 || !word(bytes[at - 1])) {
            let end = (at..bytes.len()).find(|&i| !bytes[i].is_ascii_digit()).unwrap_or(bytes.len());
            if end == bytes.len() || !word(bytes[end]) {
                found.push((at, end - at));
            }
            at = end;
        }
        at += 1;
    }
    found
}

/// The body with its lines in another order, if that is a different body.
fn reordered(lines: &[&str], order: impl Iterator<Item = usize>) -> Option<String> {
    let moved: Vec<&str> = order.map(|index| lines[index]).collect();
    (moved != lines).then(|| moved.join("\n"))
}

/// Statements in another order: two neighbours swapped, or one moved to the start of the body.
/// What a body does first matters once it has effects: a write before a check is a different program.
fn moved(body: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = body.lines().collect();
    let statement = |index: usize| lines[index].trim_end().ends_with(';') && !lines[index].trim_start().starts_with("///");
    let indent = |index: usize| lines[index].len() - lines[index].trim_start().len();
    let mut found = Vec::new();
    for index in (1..lines.len()).filter(|&index| statement(index)) {
        if statement(index - 1) && indent(index) == indent(index - 1) {
            let order = (0..lines.len()).map(|at| {
                if at == index {
                    index - 1
                } else if at == index - 1 {
                    index
                } else {
                    at
                }
            });
            found.extend(reordered(&lines, order).map(|text| (format!("line {}: swapped with the line before", index + 1), text)));
        }
        if indent(index) == 0 && index > 1 {
            let order = std::iter::once(index).chain((0..lines.len()).filter(|&at| at != index));
            found.extend(reordered(&lines, order).map(|text| (format!("line {}: moved to the start", index + 1), text)));
        }
    }
    found
}

/// `text` with every whole-word use of `name` replaced.
fn renamed(text: &str, name: &str, to: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().next_back().is_some_and(word);
        let after = rest[at + name.len()..].chars().next().is_some_and(word);
        out.push_str(&rest[..at]);
        out.push_str(if before || after { name } else { to });
        rest = &rest[at + name.len()..];
    }
    out + rest
}

/// The answer of a call to the outside, named and then never listened to: the name becomes `_name`
/// and every later use of it becomes `true`.
fn deafened(body: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = body.lines().collect();
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate().filter(|(_, line)| line.contains("(host")) {
        let Some(name) = line.trim_start().strip_prefix("let ").and_then(|rest| rest.split([':', ' ', '=']).next()) else { continue };
        if name.is_empty() || name.starts_with(['_', '(']) || name == "mut" {
            continue;
        }
        let mut copy: Vec<String> = lines.iter().map(|other| renamed(other, name, "true")).collect();
        copy[index] = renamed(line, name, &format!("_{name}"));
        found.push((format!("line {}: the answer is not listened to", index + 1), copy.join("\n")));
    }
    found
}

/// One change per mutant: an operator swapped, a number moved by one, a boolean flipped, a statement dropped.
/// Loop annotations are left alone: they are part of the proof, not of what the code does.
fn mutants(body: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = body.lines().collect();
    let mut found = Vec::new();
    let mut with = |index: usize, changed: String, what: String| {
        let mut copy: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        copy[index] = changed;
        found.push((format!("line {}: {what}", index + 1), copy.join("\n")));
    };
    for (index, line) in lines.iter().enumerate().filter(|(_, line)| !line.trim_start().starts_with("///")) {
        for (from, to) in SWAPS.iter().chain(&[("true", "false"), ("false", "true")]) {
            for (at, _) in line.match_indices(from) {
                with(index, format!("{}{to}{}", &line[..at], &line[at + from.len()..]), format!("`{}` to `{}`", from.trim(), to.trim()));
            }
        }
        if line.trim_end().ends_with(';') {
            with(index, String::new(), "statement removed".to_string());
        }
        // A call to the outside made twice: what "at most one write" is there to refuse.
        if line.trim_end().ends_with(';') && line.contains("(host") {
            with(index, format!("{line}\n{line}"), "call repeated".to_string());
        }
        for (at, len) in numbers(line) {
            let Ok(value) = line[at..at + len].parse::<u64>() else { continue };
            with(index, format!("{}{}{}", &line[..at], value + 1, &line[at + len..]), format!("{value} to {}", value + 1));
        }
    }
    found
}

#[test]
fn a_changed_body_is_rejected_unless_it_still_meets_the_contract() {
    let solver = Solver::locate().unwrap();
    let (mut total, mut by_proof, mut survivors) = (0, 0, Vec::new());
    let mut by_rule = std::collections::BTreeMap::new();
    for (op, body) in accepted() {
        assert!(prove(&op, &body, &solver, &Limits::default()).accepted(), "{}", op.id);
        for (what, mutant) in mutants(&body).into_iter().chain(moved(&body)).chain(deafened(&body)) {
            total += 1;
            let report = prove(&op, &mutant, &solver, &Limits::default());
            match report.errors.first() {
                None => survivors.push(format!("{} {what}", op.id)),
                // E05xx: the solver refuted an obligation. Anything else never reached it.
                Some(error) => {
                    by_proof += usize::from(error.code.starts_with("E05"));
                    if ["E0560", "E0570", "E0571", "E0574", "E0580"].contains(&error.code) {
                        *by_rule.entry(error.code).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    let early = total - by_proof - survivors.len();
    let counts = format!(
        "{total} mutants: {by_proof} refuted by the solver, {early} rejected before it, {} accepted; by the rules on effects: {by_rule:?}",
        survivors.len()
    );
    let listing = format!("{counts}\n{}\n", survivors.join("\n"));
    let path = root().join("crates/pacto/tests/mutation-survivors.txt");
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    let lines =
        |notes: bool| kept.lines().filter(|line| line.starts_with('#') == notes).map(|line| format!("{line}\n")).collect::<String>();
    if std::env::var_os("PACTO_BLESS").is_some() {
        // The review notes stay; only the listing is replaced.
        std::fs::write(&path, format!("{}{listing}", lines(true))).unwrap();
    }
    let reviewed = lines(false);
    assert_eq!(listing, reviewed.replace("\r\n", "\n"), "review the new survivors, then run with PACTO_BLESS=1");
}
