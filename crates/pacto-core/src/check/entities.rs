//! Entities in the checker. A parameter that is an entity stands for its fields, and for the fields
//! of its fields that are entities: `ant.age`, `ant.task.kind`.

use super::*;

/// Whether `entity` holds, at any depth, a field that is the entity `target`.
fn holds(world: &World, home: &File, entity: &EntityDef, target: &str, seen: &mut BTreeSet<String>) -> bool {
    let inner = entity.fields.iter().filter_map(|field| match &field.ty.name {
        TypeName::Alias(alias) => world.entity(home, alias),
        TypeName::Base(_) => None,
    });
    inner.into_iter().any(|(file, def)| {
        let id = format!("{}.{}", file.module.text, def.name.text);
        id == target || (seen.insert(id) && holds(world, file, def, target, seen))
    })
}

impl<'a> Checker<'a> {
    pub(super) fn declare_entities(&mut self, file: &'a File) {
        for def in &file.entities {
            self.unique(def.fields.iter().map(|field| &field.name), "field");
            if let Some(reserved) = def.fields.iter().find(|field| field.name.text == "new") {
                let detail = "`new` is reserved: it is the name of the generated constructor";
                self.errors.push(Diagnostic::new("E0202", detail).at(reserved.name.span));
            }
            let id = format!("{}.{}", file.module.text, def.name.text);
            if holds(self.world, file, def, &id, &mut BTreeSet::new()) {
                let detail = format!("`{}` holds itself: a value of it would have no end", def.name.text);
                self.errors.push(Diagnostic::new("E0214", detail).at(def.name.span));
            }
            let fields = self.params(&def.fields);
            let outputs = BTreeMap::new();
            let scope = Scope { inputs: &fields, outputs: &outputs, outputs_visible: false, value: None };
            for invariant in &def.invariants {
                self.expect(invariant, Ty::Bool, &scope);
            }
        }
    }

    /// The type of a field, looked up where its entity is declared. Its errors are reported there.
    fn field_ty(&self, home: &File, field: &Param) -> Option<Ty> {
        match &field.ty.name {
            TypeName::Base(base) => Some(Ty::of(*base)),
            TypeName::Alias(alias) => self.world.type_def(home, alias).map(|(_, def)| Ty::of(def.base)),
        }
    }

    /// Declares `name.field` for every field, at every depth, if the parameter is an entity.
    pub(super) fn entity_param(&mut self, param: &Param, scope: &mut BTreeMap<String, Option<Ty>>) -> bool {
        let TypeName::Alias(alias) = &param.ty.name else { return false };
        let Some((home, entity)) = self.world.entity(self.file, alias) else { return false };
        if param.ty.refinement.is_some() {
            let detail = "`where` cannot refine an entity; state the condition with `requires` or as an invariant";
            self.errors.push(Diagnostic::new("E0214", detail).at(param.ty.span));
        }
        if param.secret {
            let detail = "`secret` marks a value; mark the fields of the entity that are secret";
            self.errors.push(Diagnostic::new("E0214", detail).at(param.ty.span));
        }
        let name = &param.name.text;
        scope.insert(name.clone(), Some(Ty::Entity));
        for leaf in self.world.leaves(home, entity) {
            for inner in &leaf.within {
                scope.insert(format!("{name}.{}", inner.at), Some(Ty::Entity));
            }
            scope.insert(format!("{name}.{}", leaf.path), self.field_ty(leaf.home, leaf.field));
        }
        true
    }
}
