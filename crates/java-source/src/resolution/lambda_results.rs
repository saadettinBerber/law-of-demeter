use std::collections::HashMap;
use std::mem;

use type_model::classification::Types;
use type_model::type_shape::{MethodShape, TypeKind, TypeRef};

use crate::{self as model, Catch, LocalVariable, PatternBinding, Statement};

use super::Resolver;
use super::inference::common_result;
use super::lineage::{class_name, has_variable, lineage, substitute};
use super::memo::address;

pub struct Typed {
    pub name: String,
    pub declared: Option<TypeRef>,
    pub resolved: Option<TypeRef>,
}

impl Typed {
    fn known(&self) -> Option<&TypeRef> {
        self.declared.as_ref().or(self.resolved.as_ref())
    }
}

type Yields = Vec<Option<TypeRef>>;

impl Resolver<'_> {
    pub fn lambda_result(&mut self, lambda: &model::Lambda, target: &TypeRef) -> Option<TypeRef> {
        let key = (address(lambda), Some(target.clone()));
        if let Some(known) = self.memo.lambda_results.get(&key) {
            return known.clone();
        }
        let outer_memo = mem::take(&mut self.memo);
        let outer_locals = self.locals.clone();
        let typed = self.typed_parameters(lambda, Some(target));
        let outer_parameters = self.enter_scope(&typed);
        let mut yields = Yields::new();
        self.yields_of(&lambda.body, &mut yields);
        self.lambda_parameters = outer_parameters;
        self.locals = outer_locals;
        self.memo = outer_memo;
        let result = common_result(self.types, &yields);
        self.memo.lambda_results.insert(key, result.clone());
        result
    }

    pub fn enter_scope(&mut self, typed: &[Typed]) -> HashMap<String, TypeRef> {
        let mut scope = self.lambda_parameters.clone();
        for parameter in typed {
            if let Some(known) = parameter.known() {
                scope.insert(parameter.name.clone(), known.clone());
            }
        }
        mem::replace(&mut self.lambda_parameters, scope)
    }

    pub fn typed_parameters(&self, lambda: &model::Lambda, target: Option<&TypeRef>) -> Vec<Typed> {
        let resolved = self.resolved_parameters(lambda, target);
        lambda
            .parameters
            .iter()
            .zip(resolved)
            .map(|(parameter, resolved)| Typed {
                name: parameter.name.clone(),
                declared: parameter
                    .declared_type
                    .as_ref()
                    .and_then(|declared| self.type_ref(declared)),
                resolved,
            })
            .collect()
    }

    fn resolved_parameters(
        &self,
        lambda: &model::Lambda,
        target: Option<&TypeRef>,
    ) -> Vec<Option<TypeRef>> {
        let count = lambda.parameters.len();
        match target.and_then(|target| functional_method(self.types, target)) {
            Some(functional) if functional.parameters.len() == count => functional
                .parameters
                .into_iter()
                .map(|parameter| Some(parameter).filter(|known| !has_variable(known)))
                .collect(),
            _ => vec![None; count],
        }
    }

    fn yields_of(&mut self, statements: &[Statement], yields: &mut Yields) {
        for statement in statements {
            self.yields_in(statement, yields);
        }
    }

    fn yields_in(&mut self, statement: &Statement, yields: &mut Yields) {
        match statement {
            Statement::Local(local) => self.record_local(local, yields),
            Statement::Expression(expression) => self.bindings_in(expression, yields),
            Statement::Return(Some(expression)) => {
                yields.push(self.type_of(expression));
                self.bindings_in(expression, yields);
            }
            Statement::Return(None) => {}
            Statement::Block(body) => self.yields_of(body, yields),
            Statement::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.bindings_in(condition, yields);
                self.yields_of(then_branch, yields);
                self.yields_of(else_branch, yields);
            }
            Statement::For {
                init,
                condition,
                update,
                body,
            } => {
                self.yields_of(init, yields);
                if let Some(condition) = condition {
                    self.bindings_in(condition, yields);
                }
                self.yields_of(body, yields);
                for update in update {
                    self.bindings_in(update, yields);
                }
            }
            Statement::ForEach {
                variable,
                iterable,
                body,
            } => {
                self.bindings_in(iterable, yields);
                let declared = self.type_ref(&variable.declared_type);
                self.locals.insert(variable.name.clone(), declared);
                self.yields_of(body, yields);
            }
            Statement::While { condition, body } => {
                self.bindings_in(condition, yields);
                self.yields_of(body, yields);
            }
            Statement::DoWhile { body, condition } => {
                self.yields_of(body, yields);
                self.bindings_in(condition, yields);
            }
            Statement::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                self.yields_of(resources, yields);
                self.yields_of(body, yields);
                for caught in catches {
                    self.caught_type(caught, yields);
                }
                self.yields_of(finally, yields);
            }
        }
    }

    fn record_local(&mut self, local: &LocalVariable, yields: &mut Yields) {
        let declared = self.type_ref(&local.declared_type);
        self.locals.insert(local.name.clone(), declared.clone());
        let Some(initializer) = &local.initializer else {
            return;
        };
        self.bindings_in(initializer, yields);
        if declared.is_none() {
            let inferred = self.type_of(initializer);
            self.locals.insert(local.name.clone(), inferred);
        }
    }

    fn caught_type(&mut self, caught: &Catch, yields: &mut Yields) {
        let declared = match caught.types.as_slice() {
            [only] => self.type_ref_or_object(only),
            _ => TypeRef::class("java.lang.Throwable"),
        };
        self.locals.insert(caught.name.clone(), Some(declared));
        self.yields_of(&caught.body, yields);
    }

    fn bindings_in(&mut self, expression: &model::Expression, yields: &mut Yields) {
        match expression {
            model::Expression::InstanceOf {
                operand, bindings, ..
            } => {
                self.bindings_in(operand, yields);
                self.bind_types(bindings);
            }
            model::Expression::Switch(switch) => {
                self.bindings_in(&switch.selector, yields);
                for branch in &switch.branches {
                    self.bind_types(&branch.bindings);
                    if let Some(guard) = &branch.guard {
                        self.bindings_in(guard, yields);
                    }
                    self.yields_of(&branch.body, yields);
                }
            }
            model::Expression::Assignment { target, value } => {
                self.bindings_in(target, yields);
                self.bindings_in(value, yields);
            }
            model::Expression::Call(call) => {
                if let Some(receiver) = &call.receiver {
                    self.bindings_in(receiver, yields);
                }
                for argument in &call.arguments {
                    self.bindings_in(argument, yields);
                }
            }
            model::Expression::New(created) => {
                for argument in &created.arguments {
                    self.bindings_in(argument, yields);
                }
            }
            model::Expression::Operation(operands) => {
                for operand in operands {
                    self.bindings_in(operand, yields);
                }
            }
            model::Expression::FieldAccess { target, .. }
            | model::Expression::MethodReference { target, .. } => {
                self.bindings_in(target, yields);
            }
            model::Expression::Cast { operand, .. } => self.bindings_in(operand, yields),
            model::Expression::Lambda(_)
            | model::Expression::This
            | model::Expression::Super
            | model::Expression::Parameter(_)
            | model::Expression::Local(_)
            | model::Expression::LambdaParameter(_)
            | model::Expression::Captured(_)
            | model::Expression::Field(_)
            | model::Expression::OuterField { .. }
            | model::Expression::Type(_)
            | model::Expression::StaticImport { .. }
            | model::Expression::OnDemandStaticImport { .. }
            | model::Expression::Unresolved(_)
            | model::Expression::ClassLiteral(_)
            | model::Expression::Literal(_) => {}
        }
    }

    fn bind_types(&mut self, bindings: &[PatternBinding]) {
        for binding in bindings {
            let declared = self.type_ref_or_object(&binding.declared_type);
            self.locals.insert(binding.name.clone(), Some(declared));
        }
    }
}

const OBJECT_METHODS: [(&str, usize); 3] = [("equals", 1), ("hashCode", 0), ("toString", 0)];

pub struct Functional {
    pub parameters: Vec<TypeRef>,
    pub returns: Option<TypeRef>,
}

pub fn functional_method(types: &Types, target: &TypeRef) -> Option<Functional> {
    let shape = types.shape(class_name(target)?)?;
    if shape.kind() != TypeKind::Interface {
        return None;
    }
    let mut declared: Vec<((&str, usize), Option<Functional>)> = Vec::new();
    for ancestor in &lineage(types, target) {
        for method in ancestor
            .shape
            .methods()
            .iter()
            .filter(|method| !is_object_method(method))
        {
            let key = (method.name(), method.parameters().len());
            if declared.iter().any(|(known, _)| *known == key) {
                continue;
            }
            let functional = (method.is_abstract() && !method.is_static()).then(|| Functional {
                parameters: method
                    .parameters()
                    .iter()
                    .map(|parameter| substitute(parameter, &|name| ancestor.bound(name)))
                    .collect(),
                returns: method
                    .returns()
                    .map(|returned| substitute(returned, &|name| ancestor.bound(name))),
            });
            declared.push((key, functional));
        }
    }
    let mut abstracts = declared
        .into_iter()
        .filter_map(|(_, functional)| functional);
    let only = abstracts.next()?;
    abstracts.next().is_none().then_some(only)
}

fn is_object_method(method: &MethodShape) -> bool {
    OBJECT_METHODS.contains(&(method.name(), method.parameters().len()))
}
