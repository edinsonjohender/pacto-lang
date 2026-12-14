//! Layers, capabilities and quotas, as far as the contracts alone decide them. No solver here.

use pacto_core::architecture::Layer;
use pacto_core::project::{self, Rules, Source};
use pacto_core::{rustgen, surface};

fn file(path: &str, text: &str) -> Source {
    Source { path: path.to_string(), text: text.to_string() }
}

fn layer(name: &str, modules: &[&str], uses: &[&str], effects: Option<&[&str]>) -> Layer {
    let owned = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
    Layer { name: name.to_string(), modules: owned(modules), uses: owned(uses), effects: effects.map(owned) }
}

const MONEY: &str = "module money\ntype Amount = u64 where value <= 1000\nop half(a: Amount) -> (r: u64)\n";
const STORE: &str = "module store\nextern op read(key: u32) -> (found: bool, amount: money.Amount)\n  effects: storage\n";
const TELLER: &str = "module teller\nop peek(key: u32) -> (amount: u64)\n  uses: store.read\n  effects: storage\n";

fn sources() -> Vec<Source> {
    vec![file("shared/money.pacto", MONEY), file("store.pacto", STORE), file("teller.pacto", TELLER)]
}

fn compiled(layers: Vec<Layer>, sources: &[Source]) -> Vec<(String, String)> {
    let rules = Rules { layers, ..Rules::default() };
    let errors = project::compile(sources, &rules).err().unwrap_or_default();
    errors.iter().map(|e| (e.code.to_string(), e.detail.clone())).collect()
}

fn good() -> Vec<Layer> {
    vec![
        layer("core", &["money"], &[], Some(&[])),
        layer("ports", &["store"], &["core"], None),
        layer("services", &["teller"], &["core", "ports"], Some(&["storage"])),
    ]
}

#[test]
fn a_project_that_follows_its_layers_compiles_and_records_them() {
    let project = project::compile(&sources(), &Rules { layers: good(), ..Rules::default() }).unwrap();
    let layers: Vec<Option<&str>> = project.units.iter().map(|unit| unit.layer.as_deref()).collect();
    assert_eq!(layers, [Some("core"), Some("ports"), Some("services")]);
    // No layers declared: nothing to follow.
    assert_eq!(compiled(Vec::new(), &sources()), []);
}

#[test]
fn a_dependency_against_the_layers_is_an_error_where_it_is_written() {
    let mut layers = good();
    layers[2].uses = vec!["core".to_string()];
    let rules = Rules { layers, ..Rules::default() };
    let errors = project::compile(&sources(), &rules).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].detail, "`teller` is in layer `services`, which may not depend on layer `ports` (`store`)");
    assert_eq!((errors[0].file.as_deref(), errors[0].span.map(|span| span.line)), (Some("teller.pacto"), Some(3)));
}

#[test]
fn a_layer_only_has_the_effects_it_is_allowed() {
    let mut layers = good();
    layers[2].effects = Some(Vec::new());
    assert_eq!(compiled(layers, &sources()), [("E0440".to_string(), "layer `services` may not have effect `storage`".to_string())]);
}

#[test]
fn every_module_with_code_is_in_exactly_one_layer() {
    let mut layers = good();
    layers.remove(1);
    layers[1].uses = vec!["core".to_string()];
    assert_eq!(compiled(layers, &sources())[0].1, "module `store` belongs to no layer; add it to one in pacto.toml");
    let mut twice = good();
    twice[0].modules.push("store".to_string());
    assert_eq!(compiled(twice, &sources())[0].1, "module `store` belongs to more than one layer");
}

#[test]
fn a_wrong_declaration_is_reported_as_configuration() {
    let codes = |layers: Vec<Layer>| compiled(layers, &sources()).into_iter().map(|(code, _)| code).collect::<Vec<_>>();
    let with = |change: fn(&mut Vec<Layer>)| {
        let mut layers = good();
        change(&mut layers);
        layers
    };
    assert_eq!(codes(with(|layers| layers[0].modules.push("ghost".to_string()))), ["E0003"]);
    assert_eq!(codes(with(|layers| layers[1].uses.push("ghost".to_string()))), ["E0003"]);
    // The unknown effect, and then `store`, whose real effect that list no longer allows.
    assert_eq!(codes(with(|layers| layers[1].effects = Some(vec!["weather".to_string()]))), ["E0003", "E0440"]);
    // core -> services -> core
    assert!(codes(with(|layers| layers[0].uses.push("services".to_string()))).contains(&"E0003".to_string()));
}

#[test]
fn a_shared_module_depends_only_on_shared_modules() {
    let leaning = "module money\ntype Amount = u64 where value <= 1000\nop half(a: Amount) -> (r: u64)\n  uses: tools.twice\n";
    let tools = "module tools\nop twice(a: u8) -> (r: u16)\n";
    let errors = compiled(Vec::new(), &[file("shared/money.pacto", leaning), file("tools.pacto", tools)]);
    assert_eq!(errors, [("E0440".to_string(), "shared module `money` depends on `tools`, which is not shared".to_string())]);
    assert_eq!(compiled(Vec::new(), &[file("shared/money.pacto", leaning), file("shared/tools.pacto", tools)]), []);
}

const HEAD: &str = "module teller
capability Session
extern op write(key: u32) -> (saved: bool)
  effects: storage
";

fn codes(rest: &str) -> Vec<&'static str> {
    pacto_core::compile(&format!("{HEAD}{rest}")).err().unwrap_or_default().iter().map(|e| e.code).collect()
}

#[test]
fn whoever_reaches_an_operation_holds_what_it_needs() {
    let withdraw = "op withdraw(a: u8) -> (r: u8)\n  needs: Session\n";
    assert_eq!(codes(withdraw), Vec::<&str>::new());
    assert_eq!(codes(&format!("{withdraw}op drain(a: u8) -> (r: u8)\n  uses: withdraw\n")), ["E0430"]);
    assert_eq!(codes(&format!("{withdraw}op drain(a: u8) -> (r: u8)\n  uses: withdraw\n  needs: Session\n")), Vec::<&str>::new());
    assert_eq!(codes("op withdraw(a: u8) -> (r: u8)\n  needs: Admin\n"), ["E0201"]);
    assert_eq!(codes("extern op wipe(key: u32) -> (done: bool)\n  effects: storage\n  needs: Session\n"), ["E0430"]);
    // Handed out on every call, to anyone: there is no `error` it could return and nothing it needs.
    assert_eq!(codes("op open(a: u8) -> (r: u8)\n  grants: Session\n"), ["E0430"]);
    assert_eq!(codes("op open(a: u8) -> (r: u8)\n  grants: Session\n  error: Locked when a == 0\n"), Vec::<&str>::new());
    assert_eq!(codes("capability Admin\nop open(a: u8) -> (r: u8)\n  needs: Admin\n  grants: Session\n"), Vec::<&str>::new());
    // A capability is a name like any type of the module.
    assert_eq!(codes("entity Session\n  id: u8\n"), ["E0202"]);
}

#[test]
fn a_quota_is_on_an_effect_the_operation_has() {
    assert_eq!(codes("op save(key: u32) -> (saved: bool)\n  uses: write\n  effects: storage\n  quota: storage <= 1\n"), Vec::<&str>::new());
    assert_eq!(codes("op save(key: u32) -> (saved: bool)\n  uses: write\n  effects: storage\n  quota: network <= 1\n"), ["E0420"]);
}

#[test]
fn a_capability_is_a_parameter_nobody_else_can_build() {
    let module = pacto_core::compile(&format!(
        "{HEAD}op login(pin: u32) -> (left: u8)\n  grants: Session\n  error: Locked when pin == 0\nop save(key: u32) -> (saved: bool)\n  uses: write\n  effects: storage\n  quota: storage <= 1\n  needs: Session\n"
    ))
    .unwrap();
    assert_eq!(rustgen::contract(&module.ops[1]), ["effects: storage(write)", "quota: storage <= 1", "needs: teller.Session"]);
    let public = surface::public_module(&module);
    assert!(public.contains("pub fn login(pin: u32) -> Result<(u8, crate::teller::Session), Error> {"), "{public}");
    assert!(public.contains("    Ok((left, crate::teller::Session::granted()))\n"), "{public}");
    assert!(
        public.contains("pub fn save<H: Host>(host: &mut H, _held0: &crate::teller::Session, key: u32) -> Result<bool, Error> {"),
        "{public}"
    );
    // The proved code knows nothing of capabilities; the type has one private field and a constructor only the crate sees.
    let proved = surface::proved_module(&module, &["Ok(0)".to_string(), "write(host, key)".to_string()]);
    assert!(proved.contains("pub struct Session {\n    _granted: (),\n}"), "{proved}");
    assert!(proved.contains("    pub(crate) fn granted() -> Self {"), "{proved}");
    assert!(proved.contains("pub fn save<H: Host>(host: &mut H, key: u32) -> bool {"), "{proved}");
}
