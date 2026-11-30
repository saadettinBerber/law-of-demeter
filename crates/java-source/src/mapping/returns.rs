use law_of_demeter_core::domain::classification::Types;
use law_of_demeter_core::domain::type_shape::{MethodShape, TypeKind, TypeRef, TypeShape};

use crate::platform::CONSTRUCTOR_NAME;
use crate::{self as model, ImplicitTarget, TypeName};

use super::MethodMapper;
use super::inference::{Bindings, apply_bindings, bind_results, complete};
use super::lambdas::functional_method;
use super::lineage::{
    Ancestor, arguments_of, class_name, erased, has_variable, lineage, substitute,
};
use super::memo::address;
use super::overloads::{ArgumentType, Selection, Signature, select};
use super::types::named_type;

impl MethodMapper<'_> {
    fn call_type(&mut self, call: &model::Call) -> Option<TypeRef> {
        self.returned_by(call, None)
    }

    pub(super) fn returned_by(
        &mut self,
        call: &model::Call,
        expected: Option<&TypeRef>,
    ) -> Option<TypeRef> {
        self.open_returned_by(call, expected)
            .filter(|returned| !has_variable(returned))
    }

    pub(super) fn open_returned_by(
        &mut self,
        call: &model::Call,
        expected: Option<&TypeRef>,
    ) -> Option<TypeRef> {
        let key = (address(call), expected.cloned());
        if let Some(known) = self.resolver.memo.calls.get(&key) {
            return known.clone();
        }
        let types = self.resolver.types;
        let returned = self
            .resolve(call, expected)
            .and_then(|resolved| resolved.invocation.returned_open(types, expected));
        self.resolver.memo.calls.insert(key, returned.clone());
        returned
    }

    pub(super) fn invocation_of(&mut self, call: &model::Call) -> Option<Invocation> {
        let key = address(call);
        if let Some(known) = self.resolver.memo.invocations.get(&key) {
            return known.clone();
        }
        let found = self.find_invocation(call);
        self.resolver.memo.invocations.insert(key, found.clone());
        found
    }

    fn find_invocation(&mut self, call: &model::Call) -> Option<Invocation> {
        let receiver = self.receiver_type(call)?;
        let arguments = self.argument_types(&call.arguments);
        self.invoked(
            lineage(self.resolver.types, &receiver),
            (&call.name, Dispatch::Any),
            &arguments,
            false,
        )
    }

    pub(super) fn constructor_of(&mut self, created: &model::New) -> Option<Invocation> {
        let receiver = self.type_ref(&created.created)?;
        let arguments = self.argument_types(&created.arguments);
        let mut own = lineage(self.resolver.types, &receiver);
        own.truncate(1);
        let is_the_class = own
            .first()
            .is_some_and(|ancestor| Some(ancestor.shape.name()) == class_name(&receiver));
        if !is_the_class {
            return None;
        }
        let shape = own.first()?.shape;
        let invocation = self.invoked(
            own,
            (CONSTRUCTOR_NAME, Dispatch::Any),
            &arguments,
            created.anonymous_class.is_some(),
        )?;
        Some(if arguments_of(&receiver).is_empty() {
            invocation.creating(shape)
        } else {
            invocation
        })
    }

    fn argument_types(&mut self, arguments: &[model::Expression]) -> Vec<Option<ArgumentType>> {
        arguments
            .iter()
            .map(|argument| self.argument_type(argument))
            .collect()
    }

    fn argument_type(&mut self, argument: &model::Expression) -> Option<ArgumentType> {
        match argument {
            model::Expression::Literal(literal) => Some(ArgumentType::of_literal(*literal)),
            model::Expression::Lambda(lambda) => {
                Some(ArgumentType::Lambda(lambda.parameters.len()))
            }
            model::Expression::MethodReference { .. } => Some(ArgumentType::Reference),
            model::Expression::Call(call) => self.call_argument(call),
            other => self
                .type_of(other)
                .map(|type_ref| ArgumentType::of_type(self.resolver.types, type_ref)),
        }
    }

    fn call_argument(&mut self, call: &model::Call) -> Option<ArgumentType> {
        match self.call_type(call) {
            Some(known) => Some(ArgumentType::of_type(self.resolver.types, known)),
            None => self.open_return_of(call).map(ArgumentType::Open),
        }
    }

    pub(super) fn is_open(&mut self, call: &model::Call) -> bool {
        self.call_type(call).is_none() && self.open_return_of(call).is_some()
    }

    fn open_return_of(&mut self, call: &model::Call) -> Option<TypeRef> {
        self.invocation_of(call)?.open_return()
    }

    pub(super) fn receiver_type(&mut self, call: &model::Call) -> Option<TypeRef> {
        match (&call.receiver, &call.implicit_target) {
            (Some(receiver), _) => self.type_of(receiver),
            (None, Some(ImplicitTarget::OuterMethod { owner })) => Some(TypeRef::class(owner)),
            (None, Some(ImplicitTarget::OwnMethod) | None) => Some(self.own_type()),
            (None, Some(_)) => self.static_owner(call).or_else(|| Some(self.own_type())),
        }
    }

    pub(super) fn static_owner(&self, call: &model::Call) -> Option<TypeRef> {
        match &call.implicit_target {
            Some(ImplicitTarget::StaticImport { owner }) => Some(named_type(owner)),
            Some(ImplicitTarget::OnDemandStaticImport { candidates })
                if !self.declares(&self.own_type(), call, Dispatch::Any) =>
            {
                self.on_demand_owner(candidates, call)
            }
            _ => None,
        }
    }

    fn own_type(&self) -> TypeRef {
        TypeRef::class(&self.resolver.class.name)
    }

    fn on_demand_owner(&self, candidates: &[TypeName], call: &model::Call) -> Option<TypeRef> {
        let mut owners = candidates
            .iter()
            .map(named_type)
            .filter(|owner| self.declares(owner, call, Dispatch::Static));
        let owner = owners.next()?;
        owners.next().is_none().then_some(owner)
    }

    fn declares(&self, owner: &TypeRef, call: &model::Call, dispatch: Dispatch) -> bool {
        let ancestors = lineage(self.resolver.types, owner);
        let declared = self.candidates(
            &ancestors,
            (&call.name, dispatch),
            call.arguments.len(),
            false,
        );
        !declared.is_empty()
    }

    pub(super) fn type_of(&mut self, expression: &model::Expression) -> Option<TypeRef> {
        match expression {
            model::Expression::This => Some(TypeRef::class(&self.resolver.class.name)),
            model::Expression::Parameter(name) => Some(self.parameter_type(name)),
            model::Expression::LambdaParameter(name) => {
                self.resolver.lambda_parameters.get(name).cloned()
            }
            model::Expression::Local(name) => self.resolver.locals.get(name).cloned().flatten(),
            model::Expression::Field(name) => {
                Some(self.field_type(&self.resolver.class.name, name))
            }
            model::Expression::OuterField { owner, name } => Some(self.field_type(owner, name)),
            model::Expression::Captured(name) => Some(self.captured_type(name)),
            model::Expression::Type(name) => Some(named_type(name)),
            model::Expression::Call(call) => self.call_type(call),
            model::Expression::New(created) => self.type_ref(&created.created),
            model::Expression::Cast { target, .. } => self.type_ref(target),
            model::Expression::ClassLiteral(named) => Some(self.class_literal_type(named)),
            model::Expression::FieldAccess { target, name } => self.field_access_type(target, name),
            model::Expression::StaticImport { owner, name } => self.static_field_type(owner, name),
            model::Expression::OnDemandStaticImport { name, candidates } => {
                self.on_demand_field_type(candidates, name)
            }
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Invocation {
    parameters: Vec<TypeRef>,
    bindings: Bindings,
    returned: Option<TypeRef>,
    free: Vec<String>,
    bounds: Bindings,
    results: Vec<(TypeRef, TypeRef)>,
    selected: Option<Selected>,
    dispatch: Option<DispatchTarget>,
}

#[derive(Clone)]
pub(super) struct Selected {
    pub(super) owner: String,
    pub(super) method: MethodShape,
    pub(super) argument_count: usize,
}

#[derive(Clone)]
struct DispatchTarget {
    owner: String,
    name: String,
    parameters: Vec<TypeRef>,
}

impl Invocation {
    pub(super) fn selected(&self) -> Option<&Selected> {
        self.selected.as_ref()
    }

    pub(super) fn parameter(&self, index: usize) -> Option<&TypeRef> {
        self.parameters.get(index)
    }

    pub(super) fn expecting(self, types: &Types, expected: Option<&TypeRef>) -> Self {
        let completed = self
            .returned
            .as_ref()
            .zip(expected)
            .and_then(|(returned, expected)| {
                complete(types, &self.free, returned, &self.bindings, expected)
            });
        match completed {
            Some(completed) => Self {
                parameters: self
                    .parameters
                    .iter()
                    .map(|parameter| apply_bindings(parameter, &completed))
                    .collect(),
                ..self
            },
            None => self,
        }
    }

    fn creating(self, class: &TypeShape) -> Self {
        let variables: Vec<_> = class
            .type_parameters()
            .iter()
            .map(|name| TypeRef::variable(name))
            .collect();
        if variables.is_empty() {
            return self;
        }
        Self {
            free: [self.free, class.type_parameters().to_vec()].concat(),
            returned: Some(TypeRef::generic(class.name(), variables)),
            ..self
        }
    }

    pub(super) fn open_return(&self) -> Option<TypeRef> {
        let open = apply_bindings(self.returned.as_ref()?, &self.bindings);
        has_variable(&open).then_some(open)
    }

    pub(super) fn returns_to(&self, types: &Types) -> Option<TypeRef> {
        self.returned(types, None)
    }

    pub(super) fn awaits_result(&self, types: &Types, index: usize) -> bool {
        self.functional_returns(types, index)
            .is_some_and(|returned| has_variable(&returned))
    }

    pub(super) fn takes_known_inputs(&self, types: &Types, index: usize) -> bool {
        self.parameter(index)
            .and_then(|parameter| functional_method(types, parameter))
            .is_some_and(|functional| !functional.parameters.iter().any(has_variable))
    }

    pub(super) fn binding(mut self, types: &Types, pattern: TypeRef, result: TypeRef) -> Self {
        self.results.push((pattern, result));
        let bound = self.bound_by(types);
        self.parameters = self
            .parameters
            .iter()
            .map(|parameter| apply_bindings(parameter, &bound))
            .collect();
        self
    }

    pub(super) fn returned(&self, types: &Types, expected: Option<&TypeRef>) -> Option<TypeRef> {
        self.returned_open(types, expected)
            .filter(|returned| !has_variable(returned))
    }

    pub(super) fn returned_open(
        &self,
        types: &Types,
        expected: Option<&TypeRef>,
    ) -> Option<TypeRef> {
        let returned = self.returned.as_ref()?;
        let bound = self.bound_by(types);
        let completed = match expected {
            Some(expected) => complete(types, &self.free, returned, &bound, expected)?,
            None => bound,
        };
        Some(apply_bindings(
            returned,
            &self.with_declared_bounds(completed),
        ))
    }

    fn bound_by(&self, types: &Types) -> Bindings {
        bind_results(types, &self.free, &self.bindings, &self.results)
    }

    pub(super) fn functional_returns(&self, types: &Types, index: usize) -> Option<TypeRef> {
        functional_method(types, self.parameter(index)?)?.returns
    }

    fn with_declared_bounds(&self, mut bindings: Bindings) -> Bindings {
        for (name, bound) in &self.bounds {
            bindings
                .entry(name.clone())
                .or_insert_with(|| bound.clone());
        }
        bindings
    }
}

#[derive(Clone, Copy)]
pub(super) enum Dispatch {
    Any,
    Static,
    Instance,
}

impl Dispatch {
    fn admits(self, method: &MethodShape) -> bool {
        match self {
            Self::Any => true,
            Self::Static => method.is_static(),
            Self::Instance => !method.is_static(),
        }
    }
}

impl MethodMapper<'_> {
    pub(super) fn invoked(
        &self,
        ancestors: Vec<Ancestor>,
        (method, dispatch): (&str, Dispatch),
        arguments: &[Option<ArgumentType>],
        anonymous_creation: bool,
    ) -> Option<Invocation> {
        let types = self.resolver.types;
        let candidates = self.candidates(
            &ancestors,
            (method, dispatch),
            arguments.len(),
            anonymous_creation,
        );
        if candidates.is_empty() {
            return None;
        }
        let signatures: Vec<_> = candidates.iter().map(Candidate::signature).collect();
        match select(types, &signatures, arguments) {
            Selection::Chosen {
                index,
                bindings,
                parameters,
            } => Some(candidates[index].invocation((bindings, parameters), arguments.len())),
            Selection::Ambiguous(indices) => {
                let contenders: Vec<_> = indices.iter().map(|index| &candidates[*index]).collect();
                Some(Invocation {
                    parameters: Vec::new(),
                    bindings: Bindings::new(),
                    returned: agreed_return(&contenders),
                    free: Vec::new(),
                    bounds: Bindings::new(),
                    results: Vec::new(),
                    selected: None,
                    dispatch: None,
                })
            }
        }
    }
}

struct Candidate<'a> {
    method: &'a MethodShape,
    ancestor: &'a Ancestor<'a>,
}

impl Candidate<'_> {
    fn dispatch_parameters(&self) -> Vec<TypeRef> {
        self.parameters()
            .iter()
            .map(|parameter| erased(parameter, &|name| self.declared_bound(name)))
            .collect()
    }

    fn parameters(&self) -> Vec<TypeRef> {
        self.method
            .parameters()
            .iter()
            .map(|parameter| self.specialize(parameter))
            .collect()
    }

    fn signature(&self) -> Signature {
        Signature {
            parameters: self.parameters(),
            variable_arity: self.method.is_varargs(),
            free: self.method.type_parameters().to_vec(),
        }
    }

    fn invocation(
        &self,
        (bindings, parameters): (Bindings, Vec<TypeRef>),
        argument_count: usize,
    ) -> Invocation {
        Invocation {
            parameters,
            bindings,
            returned: self.returned(),
            free: self.method.type_parameters().to_vec(),
            bounds: self.declared_bounds(),
            results: Vec::new(),
            selected: Some(Selected {
                owner: self.ancestor.shape.name().to_owned(),
                method: self.method.clone(),
                argument_count,
            }),
            dispatch: Some(DispatchTarget {
                owner: self.ancestor.shape.name().to_owned(),
                name: self.method.name().to_owned(),
                parameters: self.dispatch_parameters(),
            }),
        }
    }

    fn declared_bounds(&self) -> Bindings {
        self.method
            .type_parameters()
            .iter()
            .filter_map(|name| {
                Some((
                    name.clone(),
                    self.method.type_parameter_bound(name)?.clone(),
                ))
            })
            .collect()
    }

    fn returned(&self) -> Option<TypeRef> {
        Some(self.specialize(self.method.returns()?))
    }

    fn specialize(&self, type_ref: &TypeRef) -> TypeRef {
        if self.is_raw_member() {
            return erased(type_ref, &|name| self.declared_bound(name));
        }
        let own = self.method.type_parameters();
        let shadowed = |name: &str| own.iter().any(|variable| variable == name);
        substitute(type_ref, &|name| {
            self.ancestor.bound(name).filter(|_| !shadowed(name))
        })
    }

    fn is_raw_member(&self) -> bool {
        self.ancestor.erased && !self.method.is_static() && self.method.name() != CONSTRUCTOR_NAME
    }

    fn declared_bound(&self, name: &str) -> Option<TypeRef> {
        let own = self
            .method
            .type_parameters()
            .iter()
            .any(|variable| variable == name);
        let bound = if own {
            self.method.type_parameter_bound(name)
        } else {
            self.ancestor.shape.type_parameter_bound(name)
        };
        bound.map(|bound| self.specialize(bound))
    }
}

impl MethodMapper<'_> {
    pub(super) fn dispatched_receiver_return(
        &self,
        invocation: &Invocation,
        receiver: &TypeRef,
    ) -> bool {
        let Some(target) = &invocation.dispatch else {
            return false;
        };
        let ancestors = lineage(self.resolver.types, receiver);
        let matching: Vec<_> = ancestors
            .iter()
            .flat_map(|ancestor| {
                named(ancestor.shape, &target.name)
                    .into_iter()
                    .map(|method| Candidate { method, ancestor })
            })
            .filter(|candidate| {
                !candidate.method.is_private()
                    && !candidate.method.is_static()
                    && candidate.dispatch_parameters() == target.parameters
            })
            .collect();
        let classes: Vec<_> = matching
            .iter()
            .filter(|candidate| candidate.ancestor.shape.kind() != TypeKind::Interface)
            .collect();
        if let Some(index) = classes
            .iter()
            .position(|candidate| candidate.ancestor.shape.name() == target.owner)
        {
            let mut selected = classes[index];
            for candidate in classes[..index].iter().rev() {
                if !selected.method.is_public()
                    && !selected.method.is_protected()
                    && package_of(selected.ancestor.shape.name())
                        != package_of(candidate.ancestor.shape.name())
                {
                    continue;
                }
                selected = candidate;
            }
            return selected.method.returns_receiver();
        }
        if let Some(implementation) = classes
            .iter()
            .find(|candidate| candidate.method.is_public())
        {
            return !implementation.method.is_abstract()
                && implementation.method.returns_receiver();
        }
        let mut defaults = matching
            .iter()
            .filter(|candidate| {
                candidate.ancestor.shape.kind() == TypeKind::Interface
                    && !candidate.method.is_abstract()
            })
            .filter(|candidate| {
                !matching.iter().any(|other| {
                    other.ancestor.shape.kind() == TypeKind::Interface
                        && other.ancestor.shape.name() != candidate.ancestor.shape.name()
                        && super::lineage::closure(
                            self.resolver.types,
                            &TypeRef::class(other.ancestor.shape.name()),
                        )
                        .iter()
                        .any(|ancestor| {
                            class_name(ancestor) == Some(candidate.ancestor.shape.name())
                        })
                })
            });
        matches!((defaults.next(), defaults.next()), (Some(selected), None) if selected.method.returns_receiver())
    }

    fn candidates<'a>(
        &self,
        ancestors: &'a [Ancestor<'a>],
        (method, dispatch): (&str, Dispatch),
        argument_count: usize,
        anonymous_creation: bool,
    ) -> Vec<Candidate<'a>> {
        let mut candidates: Vec<Candidate> = Vec::new();
        for ancestor in ancestors {
            for declared in named(ancestor.shape, method)
                .into_iter()
                .filter(|declared| dispatch.admits(declared))
                .filter(|declared| {
                    self.access_allows(
                        declared,
                        ancestor.shape.name(),
                        ancestors,
                        anonymous_creation,
                    )
                })
            {
                let candidate = Candidate {
                    method: declared,
                    ancestor,
                };
                let overridden = candidates
                    .iter()
                    .any(|known| known.parameters() == candidate.parameters());
                if candidate.signature().takes(argument_count) && !overridden {
                    candidates.push(candidate);
                }
            }
        }
        candidates
    }

    fn access_allows(
        &self,
        method: &MethodShape,
        owner: &str,
        ancestors: &[Ancestor],
        anonymous_creation: bool,
    ) -> bool {
        let receiver = ancestors.first().map(|ancestor| ancestor.shape.name());
        if method.is_private() {
            return receiver == Some(owner)
                && self.nest_host(owner) == self.nest_host(&self.resolver.class.name);
        }
        if method.is_public() {
            return true;
        }
        let same_package = package_of(owner) == package_of(&self.resolver.class.name);
        if !method.is_protected() {
            return same_package
                && ancestors
                    .iter()
                    .take_while(|ancestor| ancestor.shape.name() != owner)
                    .filter(|ancestor| ancestor.shape.kind() != TypeKind::Interface)
                    .all(|ancestor| package_of(ancestor.shape.name()) == package_of(owner));
        }
        if same_package {
            return true;
        }
        if method.name() == CONSTRUCTOR_NAME {
            return anonymous_creation;
        }
        self.enclosing_classes().any(|scope| {
            self.is_subtype(scope, owner)
                && (method.is_static()
                    || receiver.is_some_and(|receiver| self.is_subtype(receiver, scope)))
        })
    }

    fn is_subtype(&self, subtype: &str, supertype: &str) -> bool {
        super::lineage::closure(self.resolver.types, &TypeRef::class(subtype))
            .iter()
            .any(|ancestor| class_name(ancestor) == Some(supertype))
    }

    fn enclosing_classes(&self) -> impl Iterator<Item = &str> {
        std::iter::successors(Some(self.resolver.class.name.as_str()), |name| {
            self.resolver
                .file
                .classes
                .iter()
                .find(|class| class.name == *name)
                .and_then(|class| class.outer.as_deref())
        })
    }

    fn nest_host<'a>(&'a self, mut name: &'a str) -> &'a str {
        while let Some(outer) = self
            .resolver
            .file
            .classes
            .iter()
            .find(|class| class.name == name)
            .and_then(|class| class.outer.as_deref())
        {
            name = outer;
        }
        name
    }
}

fn named<'t>(shape: &'t TypeShape, method: &str) -> Vec<&'t MethodShape> {
    shape
        .methods()
        .iter()
        .filter(|candidate| candidate.name() == method)
        .collect()
}

fn package_of(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(package, _)| package)
}

fn agreed_return(candidates: &[&Candidate]) -> Option<TypeRef> {
    let (first, rest) = candidates.split_first()?;
    let returned = first.returned()?;
    let agreed = rest
        .iter()
        .all(|candidate| candidate.returned().as_ref() == Some(&returned));
    agreed.then_some(returned)
}
