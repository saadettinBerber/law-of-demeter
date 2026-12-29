use law_of_demeter_core::application::{AnalysisIssue, Finding, HybridFinding, ReadError, Report};
use serde_json::{Value, json};

use crate::reason_text::{category, describe};
use crate::report_text::{
    finding_owner, hybrid_class_name, is_allowed, is_real_violation, issue_owner,
};

pub fn render(report: &Report, show_allowed: bool, exit_code: u8) -> Result<String, String> {
    render_named(report, show_allowed, "java", exit_code, None, None)
}

pub(crate) fn render_rust(
    report: &Report,
    show_allowed: bool,
    exit_code: u8,
    display: &dyn Fn(&str) -> String,
    uncertainty: Option<&Report>,
) -> Result<String, String> {
    render_named(
        report,
        show_allowed,
        "rust",
        exit_code,
        Some(display),
        uncertainty,
    )
}

fn render_named(
    report: &Report,
    show_allowed: bool,
    language: &str,
    exit_code: u8,
    display: Option<&dyn Fn(&str) -> String>,
    uncertainty: Option<&Report>,
) -> Result<String, String> {
    let counts = report.counts();
    let findings = report.findings();
    let issues = uncertainty.unwrap_or(report).issues();
    let allowed = if show_allowed {
        finding_values(findings, is_allowed, display)
    } else {
        Vec::new()
    };
    let value = json!({
        "schema_version": 1,
        "language": language,
        "exit_code": exit_code,
        "counts": {
            "files": counts.files,
            "methods": counts.methods,
            "calls": counts.calls,
            "allowed": counts.allowed,
            "violations": counts.violations,
            "unresolved": counts.unresolved,
            "hybrid_classes": counts.hybrid_classes,
            "source_errors": counts.source_errors,
            "type_errors": counts.type_errors,
            "analysis_issues": issues.len()
        },
        "violations": finding_values(findings, is_real_violation, display),
        "unresolved": finding_values(findings, Finding::is_unresolved, display),
        "allowed": allowed,
        "hybrid_classes": report
            .hybrid_classes()
            .iter()
            .map(|finding| hybrid_value(finding, display))
            .collect::<Vec<_>>(),
        "source_errors": report
            .source_errors()
            .iter()
            .map(error_value)
            .collect::<Vec<_>>(),
        "type_errors": report
            .type_errors()
            .iter()
            .map(error_value)
            .collect::<Vec<_>>(),
        "analysis_issues": issues
            .iter()
            .map(|issue| issue_value(issue, display))
            .collect::<Vec<_>>()
    });
    serde_json::to_string_pretty(&value)
        .map(|mut text| {
            text.push('\n');
            text
        })
        .map_err(|error| format!("serializing JSON report: {error}"))
}

fn finding_values(
    findings: &[Finding],
    keep: fn(&Finding) -> bool,
    display: Option<&dyn Fn(&str) -> String>,
) -> Vec<Value> {
    findings
        .iter()
        .filter(|finding| keep(finding))
        .map(|finding| finding_value(finding, display))
        .collect()
}

fn finding_value(finding: &Finding, display: Option<&dyn Fn(&str) -> String>) -> Value {
    json!({
        "file": finding.path().display().to_string(),
        "line": finding.line(),
        "owner": finding_owner(finding, display),
        "call": finding.call(),
        "reason": category(finding.reason()),
        "message": describe(finding.reason())
    })
}

fn hybrid_value(finding: &HybridFinding, display: Option<&dyn Fn(&str) -> String>) -> Value {
    let hybrid = finding.hybrid();
    json!({
        "file": finding.path().display().to_string(),
        "class": hybrid_class_name(finding, display),
        "behavior_methods": hybrid.behavior_methods(),
        "setters": hybrid.setters()
    })
}

fn error_value(error: &ReadError) -> Value {
    json!({
        "file": error.path().display().to_string(),
        "line": error.line(),
        "message": error.message()
    })
}

fn issue_value(issue: &AnalysisIssue, display: Option<&dyn Fn(&str) -> String>) -> Value {
    json!({
        "file": issue.path().display().to_string(),
        "line": issue.line(),
        "owner": issue_owner(issue, display),
        "kind": format!("{:?}", issue.kind()),
        "message": issue.message()
    })
}

#[cfg(test)]
mod tests;
