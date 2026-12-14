//! `pacto.toml`: the name of the project, its generator and its limits.

use crate::session::Config;
use pacto_core::architecture::Layer;
use pacto_core::diag::Diagnostic;
use pacto_core::limits::Limits;
use pacto_core::project::Rules;
use serde::Deserialize;
use std::path::Path;

pub const FILE: &str = "pacto.toml";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub project: Package,
    #[serde(default)]
    pub generator: GeneratorConfig,
    #[serde(default)]
    pub limits: LimitConfig,
    /// The architecture: `[[layer]]` tables. None declared, none enforced.
    #[serde(default, rename = "layer")]
    pub layers: Vec<LayerConfig>,
    #[serde(default)]
    pub atomicity: AtomicityConfig,
}

/// What a write that can stop halfway is: an error (`deny`, the default) or a note (`warn`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtomicityConfig {
    #[serde(default)]
    pub level: Level,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Deny,
    Warn,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerConfig {
    pub name: String,
    pub modules: Vec<String>,
    /// The other layers this one may depend on.
    #[serde(default)]
    pub uses: Vec<String>,
    /// The effects its operations may have. Left out: any.
    pub effects: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratorConfig {
    /// Reads a prompt on stdin and prints `{"body": "..."}`.
    pub command: Option<String>,
    /// Informative: which model the command calls.
    pub model: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitConfig {
    pub function_lines: usize,
    pub complexity: usize,
    pub patch_growth: usize,
    pub attempts: u32,
    pub contract_lines: usize,
    pub operations_per_module: usize,
}

impl Default for LimitConfig {
    fn default() -> Self {
        let (limits, rules, config) = (Limits::default(), Rules::default(), Config::default());
        LimitConfig {
            function_lines: limits.max_lines,
            complexity: limits.max_complexity,
            patch_growth: limits.max_growth,
            attempts: config.max_attempts,
            contract_lines: rules.max_file_lines,
            operations_per_module: rules.max_operations,
        }
    }
}

/// A name that works as a Rust crate name: the generated library is called this.
fn valid_name(name: &str) -> bool {
    let first = name.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    first && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub fn parse(text: &str) -> Result<Manifest, Diagnostic> {
    let manifest: Manifest = toml::from_str(text).map_err(|error| Diagnostic::new("E0003", format!("{FILE}: {}", error.message())))?;
    if !valid_name(&manifest.project.name) {
        let detail = format!("{FILE}: `{}` is not a valid name; use lowercase letters, digits and `_`", manifest.project.name);
        return Err(Diagnostic::new("E0003", detail));
    }
    Ok(manifest)
}

pub fn read(root: &Path) -> Result<Manifest, Diagnostic> {
    let file = root.join(FILE);
    let text = std::fs::read_to_string(&file).map_err(|error| Diagnostic::new("E0003", format!("{}: {error}", file.display())))?;
    parse(&text)
}

impl Manifest {
    pub fn config(&self) -> Config {
        let limits = Limits {
            max_lines: self.limits.function_lines,
            max_complexity: self.limits.complexity,
            max_growth: self.limits.patch_growth,
            warn_non_atomic: self.atomicity.level == Level::Warn,
        };
        Config { max_attempts: self.limits.attempts, limits }
    }

    pub fn rules(&self) -> Rules {
        let layer = |layer: &LayerConfig| Layer {
            name: layer.name.clone(),
            modules: layer.modules.clone(),
            uses: layer.uses.clone(),
            effects: layer.effects.clone(),
        };
        let layers = self.layers.iter().map(layer).collect();
        Rules { max_file_lines: self.limits.contract_lines, max_operations: self.limits.operations_per_module, layers }
    }
}
