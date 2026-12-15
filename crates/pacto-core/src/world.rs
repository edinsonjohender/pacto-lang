//! Every module checked together, and how a name written in one of them finds its declaration.

use crate::ast::{EntityDef, File, ListDef, Op, Param, StoreDef, TypeDef, TypeName};
use std::collections::BTreeSet;

/// An entity held as a field of another: where, as a path of field names, and which.
#[derive(Clone)]
pub struct Inner<'a> {
    pub at: String,
    pub home: &'a File,
    pub entity: &'a EntityDef,
}

impl Inner<'_> {
    pub fn id(&self) -> String {
        format!("{}.{}", self.home.module.text, self.entity.name.text)
    }
}

/// One plain field of an entity, with the path of field names that reaches it.
pub struct Leaf<'a> {
    pub path: String,
    /// The file that declares the entity the field is written in.
    pub home: &'a File,
    pub field: &'a Param,
    /// The entities passed through to reach it, outermost first.
    pub within: Vec<Inner<'a>>,
}

pub struct World<'a> {
    files: Vec<&'a File>,
    /// Whether operations may only return errors of the catalog: true for a project, false for a lone file.
    closed: bool,
}

impl<'a> World<'a> {
    pub fn project(files: Vec<&'a File>) -> Self {
        World { files, closed: true }
    }

    pub fn single(file: &'a File) -> Self {
        World { files: vec![file], closed: false }
    }

    /// The file a name lives in and its bare name: `money.Amount` is `Amount` in module `money`.
    fn home<'n>(&self, from: &'a File, name: &'n str) -> Option<(&'a File, &'n str)> {
        match name.split_once('.') {
            None => Some((from, name)),
            Some((module, bare)) => self.files.iter().find(|file| file.module.text == module).map(|file| (*file, bare)),
        }
    }

    /// The declaration of a type named in `from`, with the file that declares it.
    pub fn type_def(&self, from: &'a File, name: &str) -> Option<(&'a File, &'a TypeDef)> {
        let (file, bare) = self.home(from, name)?;
        file.types.iter().find(|def| def.name.text == bare).map(|def| (file, def))
    }

    /// The declaration of an entity named in `from`, with the file that declares it.
    pub fn entity(&self, from: &'a File, name: &str) -> Option<(&'a File, &'a EntityDef)> {
        let (file, bare) = self.home(from, name)?;
        file.entities.iter().find(|def| def.name.text == bare).map(|def| (file, def))
    }

    /// The declaration of a list type named in `from`, with the file that declares it.
    pub fn list(&self, from: &'a File, name: &str) -> Option<(&'a File, &'a ListDef)> {
        let (file, bare) = self.home(from, name)?;
        file.lists.iter().find(|def| def.name.text == bare).map(|def| (file, def))
    }

    /// The plain values one position of a list holds: itself, or the plain fields of its entity.
    pub fn element(&self, home: &'a File, def: &'a ListDef) -> Vec<Leaf<'a>> {
        let entity = match &def.element.ty.name {
            TypeName::Alias(alias) => self.entity(home, alias),
            TypeName::Base(_) => None,
        };
        match entity {
            Some((file, entity)) => self.leaves(file, entity),
            None => vec![Leaf { path: String::new(), home, field: &def.element, within: Vec::new() }],
        }
    }

    /// Every plain field of an entity, through its fields that are entities: `age`, `task.kind`.
    /// An entity that holds itself is not followed twice; the checker reports it.
    pub fn leaves(&self, home: &'a File, entity: &'a EntityDef) -> Vec<Leaf<'a>> {
        let mut found = Vec::new();
        self.descend(home, entity, &mut Vec::new(), &mut found);
        found
    }

    fn descend(&self, home: &'a File, entity: &'a EntityDef, within: &mut Vec<Inner<'a>>, found: &mut Vec<Leaf<'a>>) {
        let prefix = within.last().map(|inner| format!("{}.", inner.at)).unwrap_or_default();
        for field in &entity.fields {
            let path = format!("{prefix}{}", field.name.text);
            let nested = match &field.ty.name {
                TypeName::Alias(alias) => self.entity(home, alias),
                TypeName::Base(_) => None,
            };
            match nested {
                None => found.push(Leaf { path, home, field, within: within.clone() }),
                Some((_, def)) if std::ptr::eq(def, entity) || within.iter().any(|inner| std::ptr::eq(inner.entity, def)) => {}
                Some((file, def)) => {
                    within.push(Inner { at: path, home: file, entity: def });
                    self.descend(file, def, within, found);
                    within.pop();
                }
            }
        }
    }

    /// The capability named in `from`, as `module.Name`.
    pub fn capability(&self, from: &'a File, name: &str) -> Option<String> {
        let (file, bare) = self.home(from, name)?;
        file.capabilities.iter().any(|known| known.text == bare).then(|| format!("{}.{bare}", file.module.text))
    }

    /// A store of `from`. Stores are used only by the module that declares them.
    pub fn store(&self, from: &'a File, name: &str) -> Option<&'a StoreDef> {
        from.stores.iter().find(|def| def.name.text == name)
    }

    /// The declaration of an operation named in `from`, with the file that declares it.
    pub fn op(&self, from: &'a File, name: &str) -> Option<(&'a File, &'a Op)> {
        let (file, bare) = self.home(from, name)?;
        file.ops.iter().find(|op| op.name.text == bare).map(|op| (file, op))
    }

    /// Whether an operation may write to storage: an external one unless it says `storage(read)`,
    /// any other if something it uses may.
    pub fn writes(&self, from: &'a File, op: &'a Op) -> bool {
        self.writes_within(from, op, 0)
    }

    fn writes_within(&self, from: &'a File, op: &'a Op, depth: usize) -> bool {
        if !op.effects.iter().any(|effect| effect.text == "storage") {
            return false;
        }
        if op.external {
            return !op.modes.iter().any(|(effect, mode)| effect.text == "storage" && mode.text == "read");
        }
        // Operations that call each other in a circle are an error of their own; the depth only ends the walk.
        // A chain too long to follow is taken to write: not knowing must never read as "does not write".
        let used = op.uses.iter().filter_map(|name| self.op(from, &name.text));
        depth >= 64 || used.into_iter().any(|(home, used)| self.writes_within(home, used, depth + 1))
    }

    /// The errors operations may return, if the world restricts them.
    pub fn catalog(&self) -> Option<BTreeSet<&'a str>> {
        self.closed.then(|| self.files.iter().flat_map(|file| &file.errors).map(|name| name.text.as_str()).collect())
    }
}
