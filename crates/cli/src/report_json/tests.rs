use std::path::Path;

use law_of_demeter_core::application::{
    AnalysisIssue, AnalysisIssueKind, CheckProject, Finding, HybridFinding, ReadError, Report,
    SourceFile, SourceReader, Target, TypeReading, TypeSource,
};
use law_of_demeter_core::domain::classification::{Classification, Types};
use law_of_demeter_core::domain::method::{Call, Expression, Method, Reason, Verdict};
use law_of_demeter_core::domain::type_shape::{MethodShape, TypeKind, TypeRef, TypeShape};
use serde_json::{Value, json};

use super::{render, render_rust};

fn finding(verdict: Verdict) -> Finding {
    Finding::new(
        Path::new("src/OrderService.java"),
        "shop.OrderService",
        "pay",
        verdict,
    )
}

fn account_shape(class_name: &str) -> TypeShape {
    TypeShape::new(class_name, TypeKind::Class)
        .with_method(
            MethodShape::new("getBalance")
                .reading("balance")
                .returning(TypeRef::primitive("int")),
        )
        .with_method(
            MethodShape::new("setBalance")
                .writing("balance")
                .with_parameters(vec![TypeRef::primitive("int")]),
        )
        .with_method(MethodShape::new("withdraw"))
        .with_method(MethodShape::new("deposit"))
}

fn account_hybrid(class_name: &str, path: &str) -> HybridFinding {
    let hybrid = Types::new()
        .with_shape(account_shape(class_name))
        .hybrid_class(class_name)
        .expect("Account is a hybrid");
    HybridFinding::new(Path::new(path), hybrid)
}

fn mixed_report() -> Report {
    Report::new(
        2,
        3,
        vec![
            finding(Verdict::allowed("total", 1, Reason::parameter("order"))),
            finding(Verdict::violation(
                "debit",
                4,
                Reason::return_of("getWallet"),
            )),
            finding(Verdict::violation(
                "city",
                5,
                Reason::unresolved_type(
                    Some(TypeRef::class("shop.Address")),
                    Reason::return_of("getAddress"),
                ),
            )),
        ],
        vec![account_hybrid("shop.Account", "src/Account.java")],
        vec![ReadError::at_line(
            Path::new("src/Broken.java"),
            3,
            "unexpected token",
        )],
        vec![ReadError::new(
            Path::new("lib/broken.jar"),
            "broken archive",
        )],
    )
}

struct StubProject {
    files: Vec<SourceFile>,
    issues: Vec<AnalysisIssue>,
    shapes: Vec<TypeShape>,
}

impl SourceReader for StubProject {
    fn read(&self, _types: &Types) -> Vec<Result<SourceFile, ReadError>> {
        self.files.iter().cloned().map(Ok).collect()
    }

    fn issues(&self) -> Vec<AnalysisIssue> {
        self.issues.clone()
    }
}

impl TypeSource for StubProject {
    fn read(&self) -> TypeReading {
        TypeReading {
            shapes: self.shapes.clone(),
            ..TypeReading::default()
        }
    }

    fn project_types(&self) -> Vec<String> {
        self.shapes
            .iter()
            .map(|shape| shape.name().to_owned())
            .collect()
    }
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON")
}

#[test]
fn a_clean_java_report_serializes_with_schema_counts_and_empty_lists() {
    let report = Report::new(
        1,
        1,
        vec![finding(Verdict::allowed(
            "total",
            2,
            Reason::parameter("order"),
        ))],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );

    let json = parse(&render(&report, false, 0).expect("json renders"));

    assert_eq!(
        json,
        json!({
            "schema_version": 1,
            "language": "java",
            "exit_code": 0,
            "counts": {
                "files": 1,
                "methods": 1,
                "calls": 1,
                "allowed": 1,
                "violations": 0,
                "unresolved": 0,
                "hybrid_classes": 0,
                "source_errors": 0,
                "type_errors": 0,
                "analysis_issues": 0
            },
            "violations": [],
            "unresolved": [],
            "allowed": [],
            "hybrid_classes": [],
            "source_errors": [],
            "type_errors": [],
            "analysis_issues": []
        })
    );
}

#[test]
fn a_mixed_java_report_includes_violations_unresolved_hybrids_and_errors() {
    let json = parse(&render(&mixed_report(), false, 1).expect("json renders"));

    assert_eq!(
        json,
        json!({
            "schema_version": 1,
            "language": "java",
            "exit_code": 1,
            "counts": {
                "files": 2,
                "methods": 3,
                "calls": 3,
                "allowed": 1,
                "violations": 1,
                "unresolved": 1,
                "hybrid_classes": 1,
                "source_errors": 1,
                "type_errors": 1,
                "analysis_issues": 0
            },
            "violations": [
                {
                    "file": "src/OrderService.java",
                    "line": 4,
                    "owner": "shop.OrderService.pay",
                    "call": "debit",
                    "reason": "Returned object is not a friend of f",
                    "message": "the object returned by getWallet() is not a friend of f"
                }
            ],
            "unresolved": [
                {
                    "file": "src/OrderService.java",
                    "line": 5,
                    "owner": "shop.OrderService.pay",
                    "call": "city",
                    "reason": "Type not resolved",
                    "message": "type not resolved (shop.Address): the object returned by getAddress() is not a friend of f"
                }
            ],
            "allowed": [],
            "hybrid_classes": [
                {
                    "file": "src/Account.java",
                    "class": "shop.Account",
                    "behavior_methods": ["withdraw", "deposit"],
                    "setters": ["setBalance"]
                }
            ],
            "source_errors": [
                {
                    "file": "src/Broken.java",
                    "line": 3,
                    "message": "unexpected token"
                }
            ],
            "type_errors": [
                {
                    "file": "lib/broken.jar",
                    "line": null,
                    "message": "broken archive"
                }
            ],
            "analysis_issues": []
        })
    );
}

#[test]
fn allowed_calls_are_populated_only_when_requested() {
    let report = Report::new(
        1,
        1,
        vec![finding(Verdict::allowed(
            "name",
            7,
            Reason::classified(
                Classification::DataStructure,
                TypeRef::class("shop.Customer"),
            ),
        ))],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );

    let hidden = parse(&render(&report, false, 0).expect("json renders"));
    let shown = parse(&render(&report, true, 0).expect("json renders"));

    assert_eq!(hidden["allowed"], json!([]));
    assert_eq!(
        shown["allowed"],
        json!([
            {
                "file": "src/OrderService.java",
                "line": 7,
                "owner": "shop.OrderService.pay",
                "call": "name",
                "reason": "Data structure",
                "message": "shop.Customer is a data structure"
            }
        ])
    );
}

#[test]
fn a_rust_report_formats_owners_hybrids_and_analysis_issues() {
    let raw_service = "pkg-id::shop::OrderService";
    let raw_account = "pkg-id::shop::Account";
    let raw_order = "pkg-id::shop::Order";
    let raw_wallet = "pkg-id::shop::Wallet";
    let display = |name: &str| name.replace("pkg-id::", "shop/");
    let project = StubProject {
        files: vec![SourceFile::new(
            Path::new("src/lib.rs"),
            vec![raw_service.to_owned(), raw_account.to_owned()],
            vec![
                Method::new(raw_service, "pay", 10).call(
                    Call::new(
                        Expression::parameter("order", TypeRef::class(raw_order)),
                        "wallet",
                        12,
                    )
                    .returning(TypeRef::class(raw_wallet))
                    .then("debit", 12),
                ),
                Method::new(raw_service, "total", 14).call(Call::new(
                    Expression::parameter("order", TypeRef::class(raw_order)),
                    "amount",
                    15,
                )),
            ],
        )],
        issues: vec![
            AnalysisIssue::new(
                AnalysisIssueKind::Unsupported,
                ReadError::at_line(Path::new("src/lib.rs"), 20, "trait dispatch unsupported"),
            )
            .in_body(Target::method(raw_service, "dispatch")),
            AnalysisIssue::new(
                AnalysisIssueKind::Build,
                ReadError::new(Path::new("Cargo.toml"), "build warning"),
            ),
        ],
        shapes: vec![
            account_shape(raw_account),
            TypeShape::new(raw_order, TypeKind::Class)
                .with_method(MethodShape::new("wallet").returning(TypeRef::class(raw_wallet)))
                .with_method(MethodShape::new("amount")),
            TypeShape::new(raw_wallet, TypeKind::Class).with_method(MethodShape::new("debit")),
        ],
    };
    let report = CheckProject::new(&project, &project).execute();

    let json = parse(&render_rust(&report, true, 3, &display, None).expect("json renders"));

    assert_eq!(
        json,
        json!({
            "schema_version": 1,
            "language": "rust",
            "exit_code": 3,
            "counts": {
                "files": 1,
                "methods": 2,
                "calls": 3,
                "allowed": 2,
                "violations": 1,
                "unresolved": 0,
                "hybrid_classes": 1,
                "source_errors": 0,
                "type_errors": 0,
                "analysis_issues": 2
            },
            "violations": [
                {
                    "file": "src/lib.rs",
                    "line": 12,
                    "owner": "shop/shop::OrderService#pay",
                    "call": "debit",
                    "reason": "Returned object is not a friend of f",
                    "message": "the object returned by wallet() is not a friend of f"
                }
            ],
            "unresolved": [],
            "allowed": [
                {
                    "file": "src/lib.rs",
                    "line": 12,
                    "owner": "shop/shop::OrderService#pay",
                    "call": "wallet",
                    "reason": "Argument",
                    "message": "order is an argument of f"
                },
                {
                    "file": "src/lib.rs",
                    "line": 15,
                    "owner": "shop/shop::OrderService#total",
                    "call": "amount",
                    "reason": "Argument",
                    "message": "order is an argument of f"
                }
            ],
            "hybrid_classes": [
                {
                    "file": "src/lib.rs",
                    "class": "shop/shop::Account",
                    "behavior_methods": ["withdraw", "deposit"],
                    "setters": ["setBalance"]
                }
            ],
            "source_errors": [],
            "type_errors": [],
            "analysis_issues": [
                {
                    "file": "src/lib.rs",
                    "line": 20,
                    "owner": "shop/shop::OrderService#dispatch",
                    "kind": "Unsupported",
                    "message": "trait dispatch unsupported"
                },
                {
                    "file": "Cargo.toml",
                    "line": null,
                    "owner": "project",
                    "kind": "Build",
                    "message": "build warning"
                }
            ]
        })
    );
}

#[test]
fn a_rust_report_uses_uncertainty_issues_when_present() {
    let raw_service = "pkg-id::shop::OrderService";
    let display = |name: &str| name.replace("pkg-id::", "shop/");
    let selected = Report::new(1, 0, Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let project = StubProject {
        files: Vec::new(),
        issues: vec![
            AnalysisIssue::new(
                AnalysisIssueKind::Unsupported,
                ReadError::at_line(Path::new("src/lib.rs"), 9, "macro call unsupported"),
            )
            .in_body(Target::method(raw_service, "run")),
        ],
        shapes: Vec::new(),
    };
    let uncertainty = CheckProject::new(&project, &project).execute();

    let json = parse(
        &render_rust(&selected, false, 3, &display, Some(&uncertainty)).expect("json renders"),
    );

    assert_eq!(json["counts"]["analysis_issues"], 1);
    assert_eq!(
        json["analysis_issues"],
        json!([
            {
                "file": "src/lib.rs",
                "line": 9,
                "owner": "shop/shop::OrderService#run",
                "kind": "Unsupported",
                "message": "macro call unsupported"
            }
        ])
    );
}
