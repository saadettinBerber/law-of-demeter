use law_of_demeter_core::domain::type_shape::TypeRef;

use law_of_demeter_java_source::{self as model};

use super::MethodMapper;
use super::links::Declared;
use law_of_demeter_java_source::resolution::Dispatch;
use law_of_demeter_java_source::resolution::address;
use law_of_demeter_java_source::resolution::class_name;
use law_of_demeter_java_source::resolution::functional_method;
use law_of_demeter_java_source::resolution::named_type;

impl MethodMapper<'_> {
    pub(crate) fn record_call_identity(
        &mut self,
        call: &model::Call,
        declared: Option<&Declared>,
    ) -> bool {
        let exact_receiver = self.exact_receiver(call);
        let fixed =
            declared.is_some_and(|declared| declared.has_fixed_dispatch() || exact_receiver);
        let returns_receiver = fixed && declared.is_some_and(Declared::returns_receiver);
        let same_return_type = self
            .resolver
            .receiver_type(call)
            .zip(self.resolver.returned_by(call, None))
            .is_some_and(|(receiver, returned)| {
                class_name(&receiver).is_some() && class_name(&receiver) == class_name(&returned)
            });
        let exact_result = fixed
            && (declared.is_some_and(Declared::returns_exact_type)
                || (returns_receiver && exact_receiver && same_return_type));
        self.exact_calls.insert(address(call), exact_result);
        returns_receiver
    }

    fn exact_receiver(&mut self, call: &model::Call) -> bool {
        if self
            .resolver
            .receiver_type(call)
            .as_ref()
            .is_some_and(|type_ref| self.final_type(type_ref))
        {
            return true;
        }
        call.receiver
            .as_deref()
            .is_some_and(|receiver| self.exact_value(receiver))
    }

    pub(crate) fn exact_value(&self, value: &model::Expression) -> bool {
        match value {
            model::Expression::New(created) => created.anonymous_class.is_none(),
            model::Expression::Call(call) => self
                .exact_calls
                .get(&address(call))
                .copied()
                .unwrap_or(false),
            model::Expression::Local(name) => self.exact_locals.contains(name),
            model::Expression::Assignment { value, .. } => self.exact_value(value),
            _ => false,
        }
    }

    pub(crate) fn record_local_identity(
        &mut self,
        name: &str,
        declared: Option<&TypeRef>,
        value: &model::Expression,
    ) {
        let actual = self.resolver.type_of(value);
        let matching = declared.or(actual.as_ref()).and_then(class_name)
            == actual.as_ref().and_then(class_name);
        if matching && actual.is_some() && self.exact_value(value) {
            self.exact_locals.insert(name.to_owned());
            if declared.is_none() {
                self.resolver.declare_local(name, actual);
            }
        } else {
            self.exact_locals.remove(name);
        }
    }

    pub(crate) fn final_type(&self, type_ref: &TypeRef) -> bool {
        class_name(type_ref)
            .and_then(|name| self.resolver.types().shape(name))
            .is_some_and(|shape| shape.is_final())
    }

    pub(crate) fn reference_returns_receiver(
        &mut self,
        target: &model::Expression,
        name: &str,
        functional: Option<&TypeRef>,
    ) -> bool {
        let Some(functional) =
            functional.and_then(|functional| functional_method(self.resolver.types(), functional))
        else {
            return false;
        };
        let (receiver, lookup, arguments) = match target {
            model::Expression::Type(owner) => {
                let owner = named_type(owner);
                if self
                    .resolver
                    .invoke(&owner, (name, Dispatch::Static), &functional.parameters)
                    .is_some()
                {
                    return false;
                }
                let Some((receiver, arguments)) = functional.parameters.split_first() else {
                    return false;
                };
                let Some(lookup) = self.resolver.supertype_named(receiver, &owner) else {
                    return false;
                };
                (receiver.clone(), lookup, arguments)
            }
            _ => {
                let Some(receiver) = self.resolver.type_of(target) else {
                    return false;
                };
                (receiver.clone(), receiver, functional.parameters.as_slice())
            }
        };
        let Some(invocation) = self
            .resolver
            .invoke(&lookup, (name, Dispatch::Instance), arguments)
        else {
            return false;
        };
        let Some(declared) = Declared::of_invocation(self.resolver.types(), &invocation) else {
            return false;
        };
        if declared.has_fixed_dispatch() {
            return declared.returns_receiver();
        }
        (self.final_type(&receiver) || self.exact_value(target))
            && self
                .resolver
                .dispatched_receiver_return(&invocation, &receiver)
    }
}
