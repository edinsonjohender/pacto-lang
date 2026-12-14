//! MCP server over stdio: the same commands as the CLI, as tools for an external agent.

use crate::commands::{self, Options, Outcome};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::Path;

const PROTOCOL: &str = "2025-06-18";

/// (name, description, required string arguments).
const TOOLS: &[(&str, &str, &[&str])] = &[
    ("check", "Validate a project directory or a specification file: grammar, types, contracts that are well defined and not contradictory; for a project, also that generated code is untouched and no secret is in the repository.", &["spec"]),
    ("map", "The map of a project: modules, types, errors, every operation with its contract, what it uses, what uses it and whether it is implemented. Read this instead of the source tree. Never shows an implementation.", &["spec"]),
    ("prompt", "Get the contract, rules and feedback needed to write the next attempt for one operation. Minimal context: nothing about the rest of the project. In a project, `spec` is the project directory and `operation` is `module.operation`.", &["spec", "operation"]),
    ("submit", "Submit a Rust body for one operation. It is judged (limits, Z3 proof, rustc) and recorded as an attempt. On rejection the structured errors carry a counterexample; write a new body from scratch.", &["spec", "operation", "body"]),
    ("verify", "Judge a Rust body for one operation without recording an attempt.", &["spec", "operation", "body"]),
    ("build", "Produce the Rust module and its compiled library. Fails unless every operation has an accepted, verified implementation.", &["spec"]),
    ("explain", "Explain an error code such as E0520.", &["code"]),
];

fn tool_list() -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|(name, description, arguments)| {
            let properties: serde_json::Map<String, Value> =
                arguments.iter().map(|argument| (argument.to_string(), json!({ "type": "string" }))).collect();
            json!({
                "name": name, "description": description,
                "inputSchema": { "type": "object", "properties": properties, "required": arguments },
            })
        })
        .collect();
    json!({ "tools": tools })
}

fn call(name: &str, arguments: &Value) -> Result<Outcome, String> {
    let (_, _, required) = TOOLS.iter().find(|tool| tool.0 == name).ok_or(format!("unknown tool `{name}`"))?;
    if let Some(missing) = required.iter().find(|argument| !arguments[**argument].is_string()) {
        return Err(format!("missing string argument `{missing}`"));
    }
    let text = |key: &str| arguments[key].as_str().unwrap_or_default();
    let (spec, options) = (Path::new(text("spec")), Options::default());
    Ok(match name {
        "check" => commands::check(spec, &options),
        "map" => crate::project::map(spec),
        "prompt" => commands::prompt(spec, text("operation"), &options),
        "submit" => commands::submit(spec, text("operation"), text("body"), "mcp", &options),
        "verify" => commands::verify_body(spec, text("operation"), text("body")),
        "build" => commands::build(spec, &options),
        _ => commands::explain(text("code")),
    })
}

fn tool_result(params: &Value) -> Value {
    let name = params["name"].as_str().unwrap_or_default();
    match call(name, &params["arguments"]) {
        Ok(outcome) => json!({ "content": [{ "type": "text", "text": outcome.json.to_string() }], "isError": !outcome.ok }),
        Err(why) => json!({ "content": [{ "type": "text", "text": why }], "isError": true }),
    }
}

/// Answers one JSON-RPC message; `None` for notifications, which get no answer.
pub fn handle(message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": message["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "pacto", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => tool_list(),
        "tools/call" => tool_result(&message["params"]),
        other => {
            let error = json!({ "code": -32601, "message": format!("method not found: {other}") });
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// Serves newline-delimited JSON-RPC until stdin closes.
pub fn serve() -> std::io::Result<()> {
    let mut stdout = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(message) => handle(&message),
            Err(error) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": error.to_string() } })),
        };
        if let Some(answer) = answer {
            writeln!(stdout, "{answer}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}
