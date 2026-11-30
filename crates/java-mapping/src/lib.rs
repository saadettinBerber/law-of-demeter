mod expressions;
mod lambdas;
mod links;
mod patterns;
mod receiver_identity;
mod statements;
mod steps;
mod writes;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use law_of_demeter_core::domain::classification::Types;
use law_of_demeter_core::domain::method::{Lambda, Method};
use law_of_demeter_core::domain::type_shape::TypeRef;
use law_of_demeter_java_source::resolution::Resolver;
use law_of_demeter_java_source::{
    CONSTRUCTOR_NAME, Class, Method as ParsedMethod, ParseError, SourceFile, parse_with,
};

use steps::Steps;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedFile {
    pub classes: Vec<String>,
    pub methods: Vec<Method>,
}

pub fn map_source(path: &Path, source: &str, types: &Types) -> Result<MappedFile, ParseError> {
    let file = parse_with(&path.to_string_lossy(), source, &|name| {
        types.shape(name).is_some()
    })?;
    Ok(map_file(&file, types))
}

fn map_file(file: &SourceFile, types: &Types) -> MappedFile {
    MappedFile {
        classes: file
            .classes
            .iter()
            .map(|class| class.name.clone())
            .collect(),
        methods: file
            .classes
            .iter()
            .flat_map(|class| {
                class.methods.iter().map(|method| {
                    class.declared_within.iter().fold(
                        MethodMapper::new(file, types, class, method).map(),
                        |mapped, (outer, enclosing)| mapped.declared_within(outer, enclosing),
                    )
                })
            })
            .collect(),
    }
}

struct MethodMapper<'a> {
    resolver: Resolver<'a>,
    method: &'a ParsedMethod,
    exact_locals: HashSet<String>,
    exact_calls: HashMap<usize, bool>,
    lambdas: HashMap<(usize, Option<TypeRef>), Lambda>,
    returns: Option<TypeRef>,
    steps: Steps,
}

impl<'a> MethodMapper<'a> {
    fn new(
        file: &'a SourceFile,
        types: &'a Types,
        class: &'a Class,
        method: &'a ParsedMethod,
    ) -> Self {
        let resolver = Resolver::new(file, types, class, method);
        let returns = method
            .returns
            .as_ref()
            .and_then(|returns| resolver.type_ref(returns));
        Self {
            resolver,
            method,
            exact_locals: HashSet::new(),
            exact_calls: HashMap::new(),
            lambdas: HashMap::new(),
            returns,
            steps: Steps::default(),
        }
    }

    fn map(mut self) -> Method {
        let name = if self.method.is_constructor() {
            CONSTRUCTOR_NAME
        } else {
            &self.method.name
        };
        let method = Method::new(&self.resolver.class().name, name, self.method.line);
        if let Some(body) = &self.method.body {
            self.statements(body);
        }
        self.steps.into_method(method)
    }
}
