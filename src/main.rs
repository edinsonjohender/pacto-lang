use pacto::commands::{self, Options, Outcome};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
pacto: the human specifies, the AI implements, the verifier decides

usage:
  pacto check <spec>                     validate a specification
  pacto build <spec>                     generate, verify and compile
  pacto verify <spec> <op> <body.rs>     verify an existing implementation
  pacto explain <code>                   explain an error code
  pacto prompt <spec> <op>               show what the generator receives
  pacto submit <spec> <op> <body.rs>     judge a body and record the attempt
  pacto bench <dir>                      run the cycle over every spec and report metrics
  pacto mcp                              serve these commands to an agent over MCP

options:
  --json               machine-readable output
  --generator <cmd>    command that reads a prompt on stdin and answers {\"body\": ...}
                       (default: the PACTO_GENERATOR variable)
  --fixtures <dir>     replay recorded attempts instead of calling a generator
  --out <dir>          where `build` writes (default: out/ next to the spec)
  --state <dir>        where attempts are recorded (default: .pacto/ next to the spec)
  --attempts <n>       attempt limit per operation (default: 5)
  --fresh              forget recorded attempts
";

struct Args {
    positional: Vec<String>,
    options: Options,
    json: bool,
}

fn parse(raw: Vec<String>) -> Result<Args, String> {
    let mut args = Args { positional: Vec::new(), options: Options::default(), json: false };
    let mut raw = raw.into_iter();
    while let Some(arg) = raw.next() {
        let mut value = || raw.next().ok_or(format!("`{arg}` needs a value"));
        match arg.as_str() {
            "--json" => args.json = true,
            "--fresh" => args.options.fresh = true,
            "--generator" => args.options.generator = Some(value()?),
            "--fixtures" => args.options.fixtures = Some(PathBuf::from(value()?)),
            "--out" => args.options.out = Some(PathBuf::from(value()?)),
            "--state" => args.options.state = Some(PathBuf::from(value()?)),
            "--attempts" => args.options.attempts = Some(value()?.parse().map_err(|_| "`--attempts` needs a number")?),
            flag if flag.starts_with("--") => return Err(format!("unknown option `{flag}`")),
            _ => args.positional.push(arg),
        }
    }
    Ok(args)
}

fn with_body(file: &str, run: impl FnOnce(&str) -> Outcome) -> Result<Outcome, String> {
    std::fs::read_to_string(file).map(|body| run(&body)).map_err(|error| format!("{file}: {error}"))
}

fn run(args: &Args) -> Result<Outcome, String> {
    let words: Vec<&str> = args.positional.iter().map(String::as_str).collect();
    let options = &args.options;
    match words[..] {
        ["check", spec] => Ok(commands::check(Path::new(spec))),
        ["build", spec] => Ok(commands::build(Path::new(spec), options)),
        ["verify", spec, op, file] => with_body(file, |body| commands::verify_body(Path::new(spec), op, body)),
        ["submit", spec, op, file] => with_body(file, |body| commands::submit(Path::new(spec), op, body, "cli", options)),
        ["explain", code] => Ok(commands::explain(code)),
        ["prompt", spec, op] => Ok(commands::prompt(Path::new(spec), op, options)),
        ["bench", dir] => Ok(commands::bench(Path::new(dir), options)),
        _ => Err("unrecognized command".to_string()),
    }
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.first().map(String::as_str) == Some("mcp") {
        return if pacto::mcp::serve().is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let outcome = parse(raw).and_then(|args| run(&args).map(|outcome| (outcome, args.json)));
    match outcome {
        Ok((outcome, json)) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&outcome.json).expect("outcomes serialize"));
            } else {
                print!("{}", outcome.text);
            }
            if outcome.ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(why) => {
            eprintln!("error: {why}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
