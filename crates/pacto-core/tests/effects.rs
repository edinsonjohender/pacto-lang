//! Effects and secrets in the front end and in the generated crate. No solver here.

use pacto_core::project::{self, Rules, Source};
use pacto_core::{rustgen, surface};

const HEAD: &str = "module vault
extern op now() -> (seconds: u64 where value <= 4_000_000_000)
  effects: time
extern op audit(event: u32) -> (done: bool)
  effects: log
";

fn codes(rest: &str) -> Vec<&'static str> {
    pacto_core::compile(&format!("{HEAD}{rest}")).err().unwrap_or_default().iter().map(|e| e.code).collect()
}

fn details(rest: &str) -> Vec<String> {
    pacto_core::compile(&format!("{HEAD}{rest}")).err().unwrap_or_default().iter().map(|e| e.detail.clone()).collect()
}

#[test]
fn an_operation_declares_exactly_the_effects_it_has() {
    let ok = "op age(born: u64) -> (seconds: u64)\n  uses: now\n  effects: time\n";
    assert_eq!(codes(ok), Vec::<&str>::new());
    // Missing: the error names the effect and where it comes from.
    let missing = details("op age(born: u64) -> (seconds: u64)\n  uses: now\n");
    assert_eq!(missing, ["`age` has effect `time` through `now`; declare it with `effects: time`"]);
    // Through another operation of the project, not only directly.
    let through =
        "op age(born: u64) -> (seconds: u64)\n  uses: now\n  effects: time\nop report(born: u64) -> (seconds: u64)\n  uses: age\n";
    assert_eq!(details(through), ["`report` has effect `time` through `age`; declare it with `effects: time`"]);
    // Too many is as wrong as too few.
    assert_eq!(codes("op age(born: u64) -> (seconds: u64)\n  uses: now\n  effects: time, network\n"), ["E0420"]);
    assert_eq!(codes("op double(a: u8) -> (r: u16)\n  effects: log\n"), ["E0420"]);
    assert_eq!(codes("op age(born: u64) -> (seconds: u64)\n  uses: now\n  effects: weather\n"), ["E0420", "E0420"]);
}

#[test]
fn what_an_external_operation_can_and_cannot_say() {
    assert_eq!(codes("extern op read(key: u32) -> (content: u64)\n"), ["E0420"]);
    assert_eq!(codes("extern op read(key: u32) -> (content: u64)\n  uses: now\n  effects: storage, time\n"), ["E0420"]);
    assert_eq!(codes("extern op read(key: u32) -> (content: u64)\n  effects: storage\n  error: Missing when key == 0\n"), ["E0420"]);
    assert_eq!(
        codes("extern op read(key: u32) -> (found: bool, content: u64)\n  effects: storage\n  ensures: !found ==> content == 0\n"),
        Vec::<&str>::new()
    );
}

#[test]
fn secrets_are_marked_on_values_and_survive_lowering() {
    let module = pacto_core::compile(&format!(
        "{HEAD}entity Card\n  number: secret u64\n  limit: u32\nop check(pin: secret u32, card: Card, tries: u8) -> (ok: bool, token: secret u64)\n  uses: audit\n  effects: log\n  reveals: pin == 0\n"
    ))
    .unwrap();
    let op = &module.ops[0];
    let secret: Vec<&str> = op.inputs.iter().chain(&op.outputs).filter(|var| var.secret).map(|var| var.name.as_str()).collect();
    assert_eq!(secret, ["pin", "card.number", "token"]);
    assert_eq!(op.reveals[0].id, "vault.check.reveals.0");
    assert_eq!(rustgen::contract(op), ["effects: log", "secret: pin, card.number, token", "reveals: pin == 0"]);
    // Externals are not operations to implement, and the host an operation needs follows from what it uses.
    assert_eq!(module.externals.iter().map(|op| op.name.as_str()).collect::<Vec<_>>(), ["now", "audit"]);
    assert_eq!(rustgen::signature(op), "pub fn check<H: Host>(host: &mut H, pin: u32, card: Card, tries: u8) -> (bool, u64)");
    // `secret` goes on a value, not on a whole entity.
    assert_eq!(codes("entity Card\n  number: u64\nop f(card: secret Card) -> (r: u8)\n"), ["E0214"]);
}

#[test]
fn the_public_surface_checks_the_call_and_wraps_the_secrets() {
    let module = pacto_core::compile(&format!(
        "{HEAD}op check(pin: secret u32, tries: u8 where value < 3) -> (left: u8, token: secret u64)\n  uses: audit\n  effects: log\n  requires: tries != 1\n  error: Locked when tries == 2\n"
    ))
    .unwrap();
    let public = surface::public_module(&module);
    assert!(
        public.contains("pub fn check<H: Host>(host: &mut H, pin: Secret<u32>, tries: u8) -> Result<(u8, Secret<u64>), Error> {"),
        "{public}"
    );
    assert!(public.contains("    let pin = pin.0;\n    if !guard::holds(&[\n        guard::lt(guard::int(tries as i128), guard::int(3)),\n        guard::ne(guard::int(tries as i128), guard::int(1)),\n    ]) {\n        return Err(Error::Rejected);\n    }\n"), "{public}");
    assert!(public.contains("    let (left, token) = proved::check(host, pin, tries)?;\n    Ok((left, Secret(token)))\n"), "{public}");
    assert!(public.contains("pub use crate::proved::vault::{CheckError, Host};"), "{public}");
    // Behind it: the host as a trait, and each external result checked before proved code sees it.
    let proved = surface::proved_module(&module, &["Ok((0, 0))".to_string()]);
    assert!(
        proved.contains("pub trait Host {\n    /// effects: time\n    /// where: seconds <= 4000000000\n    fn now(&mut self) -> u64;\n"),
        "{proved}"
    );
    assert!(proved.contains("    let seconds = host.now();\n    assert!(guard::holds(&[\n        guard::le(guard::int(seconds as i128), guard::int(4000000000)),\n    ]), \"the host broke the contract of `vault.now`\");\n    seconds\n"), "{proved}");
}

#[test]
fn every_project_can_refuse_a_call() {
    assert!(surface::errors_module(&[], false).contains("    Rejected,\n"));
    let declared = surface::errors_module(&["Rejected".to_string(), "Locked".to_string()], false);
    assert_eq!(declared.matches("    Rejected,\n").count(), 1);
    assert!(syn::parse_file(surface::SECRET).is_ok());
    assert!(!surface::SECRET.contains("Display for"));
}

#[test]
fn a_module_cannot_take_a_name_of_the_generated_crate() {
    let file = |path: &str, text: &str| Source { path: path.to_string(), text: text.to_string() };
    let compiled = project::compile(&[file("guard.pacto", "module guard\nop f(a: u8) -> (r: u8)\n")], &Rules::default());
    assert_eq!(compiled.unwrap_err().iter().map(|e| e.code).collect::<Vec<_>>(), ["E0210"]);
    let catalog_only = project::compile(&[file("errors/errors.pacto", "module errors\nerror Locked\n")], &Rules::default());
    assert!(catalog_only.is_ok());
}

#[test]
fn a_call_is_never_refused_because_of_a_secret() {
    // The public surface refuses a call outside the contract, and anyone can see that it did.
    let refined = details("op check(pin: secret u32 where value >= 1000) -> (ok: bool)\n");
    assert_eq!(refined.len(), 1);
    assert!(refined[0].starts_with("`pin` is secret and its type has a `where`"), "{refined:?}");
    let by_type = "type Pin = u32 where value >= 1000\nop check(pin: secret Pin) -> (ok: bool)\n";
    assert_eq!(codes(by_type), ["E0550"]);
    assert_eq!(codes("op check(pin: secret u32, tries: u8) -> (ok: bool)\n  requires: pin >= 1000 && tries < 3\n"), ["E0550"]);
    // A condition on what is public is still a precondition, and a secret output may be refined.
    assert_eq!(codes("op check(pin: secret u32, tries: u8 where value < 3) -> (ok: bool)\n  requires: tries > 0\n"), Vec::<&str>::new());
    assert_eq!(codes("op mask(pin: secret u32) -> (masked: secret u32 where value < 100)\n"), Vec::<&str>::new());
}

#[test]
fn a_host_that_receives_a_secret_says_what_it_gives_back() {
    let silent = details("extern op hash(pin: secret u32) -> (digest: u64)\n  effects: secrets\n");
    assert_eq!(
        silent,
        ["external operation `hash` receives the secret `pin` and returns `digest`, which is public: mark it `secret`, or state with `reveals` what it may show"]
    );
    assert_eq!(codes("extern op hash(pin: secret u32) -> (digest: secret u64)\n  effects: secrets\n"), Vec::<&str>::new());
    assert_eq!(
        codes("extern op is_weak(pin: secret u32) -> (weak: bool)\n  effects: secrets\n  reveals: pin < 1000\n"),
        Vec::<&str>::new()
    );
}

#[test]
fn an_observation_names_plain_public_results_of_a_host_it_uses() {
    let head = "module m\nextern op now() -> (seconds: u64)\n  effects: time\nextern op peek(key: u32) -> (pin: secret u32)\n  effects: storage(read)\nop pure(a: u64) -> (r: u64)\n";
    let errors = |clauses: &str| {
        let text = format!("{head}op f(a: u64) -> (r: bool)\n  uses: now, peek, pure\n  effects: time, storage\n{clauses}");
        let file = pacto_core::parser::parse(&text).unwrap();
        pacto_core::check::check(&file).into_iter().map(|error| (error.code, error.detail)).collect::<Vec<_>>()
    };
    assert_eq!(errors("  observes: at = now()\n  ensures: r == (at > a)\n"), vec![]);
    let detail = |clauses: &str| errors(clauses).into_iter().map(|(_, detail)| detail).next().unwrap_or_default();
    assert_eq!(detail("  observes: at = clock()\n"), "`clock` is not listed under `uses`");
    assert_eq!(detail("  observes: x = pure(a)\n"), "`pure` has a body: only what the outside answers is observed");
    // The same operation can be observed again: the second line names its second call.
    assert_eq!(errors("  observes: at = now()\n  observes: again = now()\n  ensures: r == (again >= at)\n"), vec![]);
    assert_eq!(detail("  observes: at, more = now()\n"), "`now` takes 0 argument(s) and returns 1 result(s)");
    assert_eq!(
        detail("  observes: pin = peek(7)\n"),
        "`pin` would name a result that is secret or an entity: only plain public results are observed"
    );
    assert_eq!(errors("  observes: a = now()\n")[0].0, "E0202");
    // What was observed is not known before the call: `requires` cannot speak of it.
    assert_eq!(errors("  observes: at = now()\n  requires: at > 0\n"), [("E0201", "`at` is neither an input nor an output".to_string())]);
}
