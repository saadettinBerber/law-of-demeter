use std::collections::HashMap;

use type_model::type_shape::TypeRef;

use super::returns::Invocation;

#[derive(Default)]
pub struct Memo {
    pub invocations: HashMap<usize, Option<Invocation>>,
    pub calls: HashMap<(usize, Option<TypeRef>), Option<TypeRef>>,
    pub lambda_results: HashMap<(usize, Option<TypeRef>), Option<TypeRef>>,
}

pub fn address<T>(node: &T) -> usize {
    std::ptr::from_ref(node) as usize
}
