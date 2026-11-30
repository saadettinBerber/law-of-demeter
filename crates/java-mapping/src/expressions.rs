use law_of_demeter_core::domain::method::{Argument, Call, Creation, Expression, MethodReference};

use law_of_demeter_core::domain::type_shape::TypeRef;

use law_of_demeter_java_source::{self as model};

use super::MethodMapper;
use super::links::{ArgumentLinks, Declared, Flow, Yield};
use law_of_demeter_java_source::resolution::named_type;

impl MethodMapper<'_> {
    pub(crate) fn expression(&mut self, expression: &model::Expression) -> Expression {
        match expression {
            model::Expression::This | model::Expression::Super => Expression::This,
            model::Expression::Parameter(name) => {
                Expression::parameter(name, self.resolver.parameter_type(name))
            }
            model::Expression::Local(name) | model::Expression::LambdaParameter(name) => {
                Expression::local(name)
            }
            model::Expression::Field(name) => Expression::field(
                name,
                self.resolver.field_type(&self.resolver.class().name, name),
            ),
            model::Expression::OuterField { owner, name } => {
                Expression::field(name, self.resolver.field_type(owner, name))
            }
            model::Expression::Captured(name) => {
                Expression::field(name, self.resolver.captured_type(name))
            }
            model::Expression::Type(name) => Expression::static_type(named_type(name)),
            model::Expression::StaticImport { owner, name } => {
                Expression::field_of(Expression::static_type(named_type(owner)), name)
            }
            model::Expression::Unresolved(name) => Expression::unresolved(name),
            model::Expression::OnDemandStaticImport { name, candidates } => {
                Expression::unresolved_among(name, candidates.iter().map(named_type).collect())
            }
            model::Expression::FieldAccess { target, name } => {
                Expression::field_of(self.expression(target), name)
            }
            model::Expression::Call(call) => self.call(call, None),
            model::Expression::New(created) => self.creation(created, None),
            model::Expression::Assignment { target, value } => self.assignment(target, value),
            model::Expression::Operation(operands) => self.operation(operands),
            model::Expression::Cast { target, operand } => {
                let target = self.resolver.type_ref_or_object(target);
                let operand = self.expression_expecting(operand, Some(&target));
                Expression::cast(target, operand)
            }
            model::Expression::Lambda(lambda) => Expression::lambda(self.lambda(lambda, None)),
            model::Expression::MethodReference { target, name, line } => {
                let reference = MethodReference::new(self.expression(target), name, *line);
                Expression::method_reference(reference)
            }
            model::Expression::InstanceOf {
                operand, bindings, ..
            } => self.instance_of(operand, bindings),
            model::Expression::Switch(switch) => self.switch(switch),
            model::Expression::ClassLiteral(named) => Expression::cast(
                self.resolver.class_literal_type(named),
                Expression::literal(),
            ),
            model::Expression::Literal(_) => Expression::literal(),
        }
    }

    pub(crate) fn expression_expecting(
        &mut self,
        expression: &model::Expression,
        expected: Option<&TypeRef>,
    ) -> Expression {
        match expression {
            model::Expression::Call(call) => self.call(call, expected),
            model::Expression::Lambda(lambda) => Expression::lambda(self.lambda(lambda, expected)),
            model::Expression::MethodReference { target, name, line } => {
                Expression::method_reference(self.reference(target, (name, *line), expected))
            }
            model::Expression::New(created) => self.creation(created, expected),
            other => self.expression(other),
        }
    }

    fn call(&mut self, call: &model::Call, expected: Option<&TypeRef>) -> Expression {
        self.returning_call(call, expected, &[])
    }

    fn returning_call(
        &mut self,
        call: &model::Call,
        expected: Option<&TypeRef>,
        inherited: &[String],
    ) -> Expression {
        let mapped = self.mapped_call(call, expected, inherited);
        match self.resolver.open_returned_by(call, expected) {
            Some(returned) => Expression::return_of(mapped.returning(returned)),
            None => Expression::return_of(mapped),
        }
    }

    fn mapped_call(
        &mut self,
        call: &model::Call,
        expected: Option<&TypeRef>,
        inherited: &[String],
    ) -> Call {
        let receiver = match &call.receiver {
            Some(receiver) => self.expression(receiver),
            None => self
                .resolver
                .static_owner(call)
                .map_or(Expression::This, Expression::static_type),
        };
        let resolved = self.resolver.resolve(call, expected);
        let declared = resolved.as_ref().and_then(|resolved| {
            Declared::of_invocation(self.resolver.types(), &resolved.invocation)
        });
        let returns_receiver = self.record_call_identity(call, declared.as_ref());
        let targets = resolved
            .map(|resolved| resolved.targets)
            .unwrap_or_default();
        let position = self.steps.position();
        let arguments =
            self.mapped_arguments(&call.arguments, &targets, declared.as_ref(), inherited);
        let receiver = self.steps.capture_before(position, receiver);
        let mut mapped = Call::new(receiver, &call.name, call.line);
        if returns_receiver {
            mapped = mapped.returning_receiver();
        }
        for argument in arguments {
            mapped = mapped.with(argument);
        }
        let mapped = match self.own_helper(call) {
            Some(line) => mapped.running_helper_at(line),
            None => mapped,
        };
        match declared {
            Some(declared) => self.linked(mapped, call, &declared),
            None => mapped,
        }
    }

    fn mapped_arguments(
        &mut self,
        arguments: &[model::Expression],
        targets: &[Option<TypeRef>],
        declared: Option<&Declared>,
        inherited: &[String],
    ) -> Vec<Argument> {
        let mut mapped = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            let target = targets.get(index).and_then(Option::as_ref);
            let links = self.argument_links(declared, index, argument, inherited);
            let argument = self.argument(argument, target, &links);
            mapped.push((argument, self.steps.position()));
        }
        let after_arguments = self.steps.position();
        let mut captured: Vec<_> = mapped
            .into_iter()
            .rev()
            .map(|(argument, position)| {
                if position < after_arguments {
                    self.steps.capture_argument_before(position, argument)
                } else {
                    argument
                }
            })
            .collect();
        captured.reverse();
        captured
    }

    fn own_helper(&self, call: &model::Call) -> Option<usize> {
        if !matches!(
            call.receiver.as_deref(),
            None | Some(model::Expression::This)
        ) {
            return None;
        }
        let mut same = self.resolver.class().methods.iter().filter(|method| {
            method.name == call.name && method.parameters.len() == call.arguments.len()
        });
        match (same.next(), same.next()) {
            (Some(only), None) if only.is_private => Some(only.line),
            _ => None,
        }
    }

    fn produces_keys(&mut self, call: &model::Call) -> bool {
        let types = self.resolver.types();
        self.resolver
            .invocation_of(call)
            .and_then(|found| Declared::of_invocation(types, &found))
            .is_some_and(|declared| declared.produces_keys(types))
    }

    fn argument_links(
        &mut self,
        declared: Option<&Declared>,
        index: usize,
        argument: &model::Expression,
        inherited: &[String],
    ) -> ArgumentLinks {
        let Some(declared) = declared else {
            return ArgumentLinks::default();
        };
        match argument {
            model::Expression::Lambda(_) | model::Expression::MethodReference { .. } => {
                declared.links(self.resolver.types(), index, inherited)
            }
            model::Expression::Call(nested) => {
                let types = self.resolver.types();
                let nested = self
                    .resolver
                    .invocation_of(nested)
                    .and_then(|found| Declared::of_invocation(types, &found));
                ArgumentLinks {
                    inherited: nested.map_or_else(Vec::new, |nested| {
                        declared.inherited_by(index, &nested, inherited)
                    }),
                    ..ArgumentLinks::default()
                }
            }
            _ => ArgumentLinks::default(),
        }
    }

    fn linked(&mut self, mapped: Call, call: &model::Call, declared: &Declared) -> Call {
        let flows = self.flows_of(call, declared);
        let mapped = with_feeding(mapped, call, &flows);
        let mapped = match position_of(&flows, &[Flow::Keys, Flow::Whole]) {
            Some(index) => mapped.keyed_by(index),
            None => mapped,
        };
        let mapped = match position_of(&flows, &[Flow::Values, Flow::Whole]) {
            Some(index) => mapped.valued_by(index),
            None => mapped,
        };
        match declared.yields() {
            Yield::Keys => mapped.yielding_keys(),
            Yield::Values => mapped.yielding_values(),
            Yield::Entries => mapped.keeping_entries(),
            Yield::Nothing => mapped,
        }
    }

    fn flows_of(&mut self, call: &model::Call, declared: &Declared) -> Vec<Flow> {
        call.arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| match argument {
                model::Expression::Call(nested) if self.produces_keys(nested) => {
                    declared.value_flow(self.resolver.types(), index)
                }
                _ if is_functional(argument) => declared.result_flow(self.resolver.types(), index),
                _ => Flow::None,
            })
            .collect()
    }

    fn creation(&mut self, created: &model::New, expected: Option<&TypeRef>) -> Expression {
        let invocation = self
            .resolver
            .constructor_of(created)
            .map(|found| found.expecting(self.resolver.types(), expected));
        let declared = invocation
            .as_ref()
            .and_then(|found| Declared::of_invocation(self.resolver.types(), found));
        let mut creation = Creation::new(self.resolver.type_ref_or_object(&created.created));
        let targets: Vec<_> = (0..created.arguments.len())
            .map(|index| {
                invocation
                    .as_ref()
                    .and_then(|found| found.parameter(index))
                    .cloned()
            })
            .collect();
        for argument in self.mapped_arguments(&created.arguments, &targets, declared.as_ref(), &[])
        {
            creation = creation.with(argument);
        }
        Expression::created(creation)
    }

    fn argument(
        &mut self,
        argument: &model::Expression,
        target: Option<&TypeRef>,
        links: &ArgumentLinks,
    ) -> Argument {
        match argument {
            model::Expression::Lambda(lambda) => {
                let names: Vec<&str> = lambda
                    .parameters
                    .iter()
                    .map(|parameter| parameter.name.as_str())
                    .collect();
                let mapped = self.lambda(lambda, target);
                Argument::Lambda(links.on_lambda(mapped, &names))
            }
            model::Expression::MethodReference {
                target: referenced,
                name,
                line,
            } => {
                let reference = self.reference(referenced, (name, *line), target);
                Argument::MethodReference(links.on_reference(reference))
            }
            model::Expression::Call(call) if self.resolver.is_open(call) => {
                Argument::Value(self.returning_call(call, target, &links.inherited))
            }
            other => Argument::Value(self.expression(other)),
        }
    }

    fn reference(
        &mut self,
        referenced: &model::Expression,
        (name, line): (&str, usize),
        target: Option<&TypeRef>,
    ) -> MethodReference {
        let result = self.resolver.reference_result(referenced, name, target);
        let reference = MethodReference::new(self.expression(referenced), name, line);
        let reference = if self
            .resolver
            .reference_needs_instance_dispatch(referenced, name, target)
        {
            reference.calling_instance()
        } else {
            reference
        };
        let reference = if self.reference_returns_receiver(referenced, name, target) {
            reference.returning_receiver()
        } else {
            reference
        };
        let reference = match self.resolver.reference_arity(target) {
            Some(arity) => reference.taking(arity),
            None => reference,
        };
        let reference = match self.resolver.reference_input(referenced, name, target) {
            Some(input) => reference.resolving(input),
            None => reference,
        };
        match result {
            Some(returned) => reference.returning(returned),
            None => reference,
        }
    }

    fn assignment(&mut self, target: &model::Expression, value: &model::Expression) -> Expression {
        let model::Expression::Local(name) = target else {
            let expected = self.field_type_of(target);
            let target = self.expression(target);
            self.steps.evaluate(target);
            let value = self.expression_expecting(value, expected.as_ref());
            return match expected {
                Some(type_ref) => expecting(value, type_ref),
                None => value,
            };
        };
        let declared = self.resolver.local_type(name);
        let mapped = self.expression_expecting(value, declared.as_ref());
        self.record_local_identity(name, declared.as_ref(), value);
        self.steps.assign(name, declared, mapped);
        Expression::local(name)
    }

    fn operation(&mut self, operands: &[model::Expression]) -> Expression {
        let Some((first, rest)) = operands.split_first() else {
            return Expression::operation(Vec::new());
        };
        let mut mapped = vec![self.expression(first)];
        let baseline = self.exact_locals.clone();
        let mut guaranteed = baseline.clone();
        for operand in rest {
            self.exact_locals = baseline.clone();
            mapped.push(self.expression(operand));
            guaranteed.retain(|name| self.exact_locals.contains(name));
        }
        self.exact_locals = guaranteed;
        Expression::operation(mapped)
    }

    fn field_type_of(&self, target: &model::Expression) -> Option<TypeRef> {
        match target {
            model::Expression::Field(name) => {
                Some(self.resolver.field_type(&self.resolver.class().name, name))
            }
            model::Expression::OuterField { owner, name } => {
                Some(self.resolver.field_type(owner, name))
            }
            _ => None,
        }
    }
}

fn position_of(flows: &[Flow], accepted: &[Flow]) -> Option<usize> {
    flows.iter().position(|flow| accepted.contains(flow))
}

fn with_feeding(mapped: Call, call: &model::Call, flows: &[Flow]) -> Call {
    if !call.arguments.iter().any(is_functional) {
        return mapped;
    }
    let feeding: Vec<usize> = call
        .arguments
        .iter()
        .enumerate()
        .filter(|(index, argument)| {
            is_functional(argument) && matches!(flows[*index], Flow::Return | Flow::Values)
        })
        .map(|(index, _)| index)
        .collect();
    mapped.returning_from(&feeding)
}

fn is_functional(argument: &model::Expression) -> bool {
    matches!(
        argument,
        model::Expression::Lambda(_) | model::Expression::MethodReference { .. }
    )
}

pub(crate) fn expecting(value: Expression, type_ref: TypeRef) -> Expression {
    match value {
        Expression::Lambda(lambda) => Expression::lambda(lambda.expecting(type_ref)),
        Expression::MethodReference(reference) => {
            Expression::method_reference(reference.expecting(type_ref))
        }
        other => other,
    }
}
