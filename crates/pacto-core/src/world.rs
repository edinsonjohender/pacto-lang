//! Every module checked together, and how a name written in one of them finds its declaration.

use crate::ast::{EntityDef, File, Op, TypeDef};
use std::collections::BTreeSet;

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

    /// The capability named in `from`, as `module.Name`.
    pub fn capability(&self, from: &'a File, name: &str) -> Option<String> {
        let (file, bare) = self.home(from, name)?;
        file.capabilities.iter().any(|known| known.text == bare).then(|| format!("{}.{bare}", file.module.text))
    }

    /// The declaration of an operation named in `from`, with the file that declares it.
    pub fn op(&self, from: &'a File, name: &str) -> Option<(&'a File, &'a Op)> {
        let (file, bare) = self.home(from, name)?;
        file.ops.iter().find(|op| op.name.text == bare).map(|op| (file, op))
    }

    /// The errors operations may return, if the world restricts them.
    pub fn catalog(&self) -> Option<BTreeSet<&'a str>> {
        self.closed.then(|| self.files.iter().flat_map(|file| &file.errors).map(|name| name.text.as_str()).collect())
    }
}
