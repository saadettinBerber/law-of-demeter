use std::collections::HashMap;

use type_model::classification::Types;
use type_model::type_shape::{TypeRef, TypeShape};

pub const OBJECT: &str = "java.lang.Object";
pub const ARRAY_SUPERTYPES: [&str; 3] = [OBJECT, "java.lang.Cloneable", "java.io.Serializable"];

pub fn lineage<'t>(types: &'t Types, receiver: &TypeRef) -> Vec<Ancestor<'t>> {
    let supertypes = closure(types, receiver);
    let mut ancestors: Vec<_> = supertypes
        .iter()
        .filter_map(|supertype| Ancestor::of(types, supertype))
        .collect();
    if !supertypes
        .iter()
        .any(|known| class_name(known) == Some(OBJECT))
    {
        ancestors.extend(Ancestor::of(types, &TypeRef::class(OBJECT)));
    }
    ancestors
}

pub fn closure(types: &Types, receiver: &TypeRef) -> Vec<TypeRef> {
    let mut queue = vec![receiver.clone()];
    let mut index = 0;
    while index < queue.len() {
        if let Some(ancestor) = Ancestor::of(types, &queue[index]) {
            let unseen: Vec<_> = ancestor
                .supertypes()
                .into_iter()
                .filter(|supertype| !queue.iter().any(|known| same_class(known, supertype)))
                .collect();
            queue.extend(unseen);
        }
        index += 1;
    }
    queue
}

pub struct Ancestor<'t> {
    pub shape: &'t TypeShape,
    bindings: HashMap<String, TypeRef>,
    pub erased: bool,
}

impl<'t> Ancestor<'t> {
    fn of(types: &'t Types, type_ref: &TypeRef) -> Option<Self> {
        let shape = types.shape(class_name(type_ref)?)?;
        let arguments = arguments_of(type_ref);
        let bindings = shape
            .type_parameters()
            .iter()
            .cloned()
            .zip(arguments.iter().cloned())
            .collect();
        let erased = arguments.is_empty() && !shape.type_parameters().is_empty();
        Some(Self {
            shape,
            bindings,
            erased,
        })
    }

    fn supertypes(&self) -> Vec<TypeRef> {
        self.shape
            .supertypes()
            .iter()
            .map(|supertype| {
                if self.erased {
                    erase(supertype)
                } else {
                    substitute(supertype, &|name| self.bound(name))
                }
            })
            .collect()
    }

    pub fn bound(&self, name: &str) -> Option<TypeRef> {
        self.bindings.get(name).cloned()
    }
}

pub fn substitute(type_ref: &TypeRef, binding: &dyn Fn(&str) -> Option<TypeRef>) -> TypeRef {
    match type_ref {
        TypeRef::Variable(name) => binding(name).unwrap_or_else(|| type_ref.clone()),
        TypeRef::Array(element) => TypeRef::array(substitute(element, binding)),
        TypeRef::Class { name, arguments } => TypeRef::generic(
            name,
            arguments
                .iter()
                .map(|argument| substitute(argument, binding))
                .collect(),
        ),
        TypeRef::Primitive(_) => type_ref.clone(),
    }
}

pub fn erased(type_ref: &TypeRef, bound: &dyn Fn(&str) -> Option<TypeRef>) -> TypeRef {
    match type_ref {
        TypeRef::Variable(name) => bound(name).map_or_else(
            || TypeRef::class(OBJECT),
            |declared| erased(&declared, bound),
        ),
        TypeRef::Array(element) => TypeRef::array(erased(element, bound)),
        TypeRef::Class { name, .. } => TypeRef::class(name),
        TypeRef::Primitive(_) => type_ref.clone(),
    }
}

fn erase(type_ref: &TypeRef) -> TypeRef {
    class_name(type_ref).map_or_else(|| type_ref.clone(), TypeRef::class)
}

pub fn arguments_of(type_ref: &TypeRef) -> &[TypeRef] {
    match type_ref {
        TypeRef::Class { arguments, .. } => arguments,
        _ => &[],
    }
}

fn same_class(left: &TypeRef, right: &TypeRef) -> bool {
    class_name(left) == class_name(right)
}

pub fn has_variable(type_ref: &TypeRef) -> bool {
    match type_ref {
        TypeRef::Variable(_) => true,
        TypeRef::Array(element) => has_variable(element),
        TypeRef::Class { arguments, .. } => arguments.iter().any(has_variable),
        TypeRef::Primitive(_) => false,
    }
}

pub fn class_name(type_ref: &TypeRef) -> Option<&str> {
    match type_ref {
        TypeRef::Class { name, .. } => Some(name),
        _ => None,
    }
}
