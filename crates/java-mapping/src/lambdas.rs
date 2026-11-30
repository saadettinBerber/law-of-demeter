use std::mem;

use law_of_demeter_core::domain::method::Lambda;
use law_of_demeter_core::domain::type_shape::TypeRef;

use law_of_demeter_java_source::{self as model};

use super::MethodMapper;
use law_of_demeter_java_source::resolution::Typed;
use law_of_demeter_java_source::resolution::address;

fn typed_on(typed: &Typed, lambda: Lambda) -> Lambda {
    match (&typed.declared, &typed.resolved) {
        (Some(declared), _) => lambda.declaring(&typed.name, declared.clone()),
        (None, Some(resolved)) => lambda.resolving(&typed.name, resolved.clone()),
        (None, None) => lambda,
    }
}

impl MethodMapper<'_> {
    pub(crate) fn lambda(&mut self, lambda: &model::Lambda, target: Option<&TypeRef>) -> Lambda {
        let key = (address(lambda), target.cloned());
        if let Some(known) = self.lambdas.get(&key) {
            return known.clone();
        }
        let outer = self.resolver.isolate_memo();
        let outer_lambdas = mem::take(&mut self.lambdas);
        let outer_exact_calls = mem::take(&mut self.exact_calls);
        let mapped = self.map_lambda(lambda, target);
        self.resolver.restore_memo(outer);
        self.lambdas = outer_lambdas;
        self.exact_calls = outer_exact_calls;
        self.lambdas.insert(key, mapped.clone());
        mapped
    }

    fn map_lambda(&mut self, lambda: &model::Lambda, target: Option<&TypeRef>) -> Lambda {
        let typed = self.resolver.typed_parameters(lambda, target);
        let names: Vec<&str> = lambda
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect();
        let (result, body) = match lambda.body.split_last() {
            Some((model::Statement::Return(Some(result)), earlier)) => (Some(result), earlier),
            _ => (None, lambda.body.as_slice()),
        };
        let outer_steps = mem::take(&mut self.steps);
        let outer_returns = self.returns.take();
        let outer_parameters = self.resolver.enter_scope(&typed);
        let outer_exact = self.exact_locals.clone();
        self.exact_locals
            .retain(|name| !names.contains(&name.as_str()));
        self.statements(body);
        let result = result.map(|result| self.expression(result));
        self.resolver.leave_scope(outer_parameters);
        self.exact_locals = outer_exact;
        self.returns = outer_returns;
        let mapped = mem::replace(&mut self.steps, outer_steps).into_lambda(Lambda::new(&names));
        let mapped = typed
            .iter()
            .fold(mapped, |mapped, typed| typed_on(typed, mapped));
        match result {
            Some(value) => mapped.yielding(value),
            None => mapped,
        }
    }
}
