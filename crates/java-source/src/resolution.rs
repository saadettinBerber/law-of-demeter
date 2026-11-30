mod arguments;
mod conversions;
mod fields;
mod inference;
mod lambda_results;
mod lineage;
mod memo;
mod overloads;
mod references;
mod returns;
mod types;

use std::collections::{HashMap, HashSet};
use std::mem;

use type_model::classification::Types;
use type_model::type_shape::TypeRef;

use crate::{Class, DeclaredType, Method as ParsedMethod, SourceFile};

pub use arguments::Resolved;
pub use lambda_results::{Functional, Typed, functional_method};
pub use lineage::{class_name, lineage, substitute};
pub use memo::{Memo, address};
pub use returns::{Dispatch, Invocation, Selected};
pub use types::named_type;
use types::{Bounds, object};

pub struct Resolver<'a> {
    file: &'a SourceFile,
    types: &'a Types,
    class: &'a Class,
    bounds: Bounds,
    parameters: HashMap<&'a str, TypeRef>,
    locals: HashMap<String, Option<TypeRef>>,
    lambda_parameters: HashMap<String, TypeRef>,
    memo: Memo,
}

impl<'a> Resolver<'a> {
    pub fn new(
        file: &'a SourceFile,
        types: &'a Types,
        class: &'a Class,
        method: &'a ParsedMethod,
    ) -> Self {
        let bounds = bounds_of(file, class, method);
        let parameters = method
            .parameters
            .iter()
            .map(|parameter| {
                (
                    parameter.name.as_str(),
                    types::type_ref_or_object(&parameter.declared_type, &bounds),
                )
            })
            .collect();
        Self {
            file,
            types,
            class,
            bounds,
            parameters,
            locals: HashMap::new(),
            lambda_parameters: HashMap::new(),
            memo: Memo::default(),
        }
    }

    pub fn types(&self) -> &'a Types {
        self.types
    }

    pub fn class(&self) -> &'a Class {
        self.class
    }

    pub fn declare_local(&mut self, name: &str, type_ref: Option<TypeRef>) {
        self.locals.insert(name.to_owned(), type_ref);
    }

    pub fn local_type(&self, name: &str) -> Option<TypeRef> {
        self.locals.get(name).cloned().flatten()
    }

    pub fn local_names(&self) -> HashSet<String> {
        self.locals.keys().cloned().collect()
    }

    pub fn isolate_memo(&mut self) -> Memo {
        mem::take(&mut self.memo)
    }

    pub fn restore_memo(&mut self, outer: Memo) {
        self.memo = outer;
    }

    pub fn leave_scope(&mut self, outer: HashMap<String, TypeRef>) {
        self.lambda_parameters = outer;
    }

    pub fn type_ref(&self, declared: &DeclaredType) -> Option<TypeRef> {
        types::type_ref(declared, &self.bounds)
    }

    pub fn type_ref_or_object(&self, declared: &DeclaredType) -> TypeRef {
        types::type_ref_or_object(declared, &self.bounds)
    }

    pub fn class_literal_type(&self, named: &DeclaredType) -> TypeRef {
        TypeRef::generic("java.lang.Class", vec![self.type_ref_or_object(named)])
    }

    pub fn parameter_type(&self, name: &str) -> TypeRef {
        self.parameters.get(name).cloned().unwrap_or_else(object)
    }

    pub fn field_type(&self, class_name: &str, field: &str) -> TypeRef {
        self.file
            .classes
            .iter()
            .find(|class| class.name == class_name)
            .and_then(|class| {
                class
                    .fields
                    .iter()
                    .find(|candidate| candidate.name == field)
            })
            .map_or_else(object, |field| {
                self.type_ref_or_object(&field.declared_type)
            })
    }

    pub fn captured_type(&self, name: &str) -> TypeRef {
        self.class
            .captured
            .iter()
            .rfind(|variable| variable.name == name)
            .map_or_else(object, |variable| {
                self.type_ref_or_object(&variable.declared_type)
            })
    }
}

fn bounds_of(file: &SourceFile, class: &Class, method: &ParsedMethod) -> Bounds {
    let mut enclosing = Vec::new();
    let mut current = Some(class);
    while let Some(found) = current {
        enclosing.push(found);
        current = found.outer.as_ref().and_then(|outer| {
            file.classes
                .iter()
                .find(|candidate| &candidate.name == outer)
        });
    }
    enclosing
        .iter()
        .rev()
        .flat_map(|found| &found.type_parameters)
        .chain(&method.type_parameters)
        .fold(Bounds::new(), |mut bounds, parameter| {
            match &parameter.bound {
                Some(bound) => {
                    bounds.insert(
                        parameter.name.clone(),
                        types::type_ref_or_object(bound, &Bounds::new()),
                    );
                }
                None => {
                    bounds.remove(&parameter.name);
                }
            }
            bounds
        })
}
