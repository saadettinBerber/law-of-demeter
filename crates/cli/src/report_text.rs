use law_of_demeter_core::application::{AnalysisIssue, Finding, HybridFinding, ReadError, Report};

use std::collections::BTreeMap;

use crate::reason_text::{category, describe};

pub fn render(report: &Report, show_allowed: bool) -> String {
    render_named(report, show_allowed, None, None)
}

pub(crate) fn render_rust(
    report: &Report,
    show_allowed: bool,
    display: &dyn Fn(&str) -> String,
    uncertainty: Option<&Report>,
) -> String {
    render_named(report, show_allowed, Some(display), uncertainty)
}

pub(crate) fn incomplete(report: &Report) -> bool {
    !report.issues().is_empty()
        || !report.source_errors().is_empty()
        || !report.type_errors().is_empty()
        || report.findings().iter().any(Finding::is_unresolved)
}

fn render_named(
    report: &Report,
    show_allowed: bool,
    display: Option<&dyn Fn(&str) -> String>,
    uncertainty: Option<&Report>,
) -> String {
    let findings = report.findings();
    let finding_lines = |keep: fn(&Finding) -> bool, verdict: &str| -> Vec<String> {
        findings
            .iter()
            .filter(|finding| keep(finding))
            .map(|finding| finding_line(finding, verdict, display))
            .collect()
    };
    let mut text = String::new();
    let has_violation = findings.iter().any(is_real_violation);
    if !has_violation
        && report.hybrid_classes().is_empty()
        && (display.is_none() || !incomplete(report))
        && uncertainty.is_none()
    {
        text.push_str("No violations found.\n\n");
    }
    section(
        &mut text,
        "Violations",
        finding_lines(is_real_violation, "Violation"),
    );
    section(
        &mut text,
        "Unresolved types",
        finding_lines(Finding::is_unresolved, "Unresolved"),
    );
    if show_allowed {
        section(
            &mut text,
            "Allowed calls",
            finding_lines(is_allowed, "Allowed"),
        );
    }
    section(
        &mut text,
        "Hybrid classes",
        report
            .hybrid_classes()
            .iter()
            .map(|finding| hybrid_line(finding, display))
            .collect(),
    );
    section(
        &mut text,
        "Source errors",
        report.source_errors().iter().map(error_line).collect(),
    );
    section(
        &mut text,
        "Type reading errors",
        report.type_errors().iter().map(error_line).collect(),
    );
    if let Some(display) = display {
        section(
            &mut text,
            if uncertainty.is_some() {
                "Unverified selection issues"
            } else {
                "Analysis issues"
            },
            uncertainty
                .unwrap_or(report)
                .issues()
                .iter()
                .map(|issue| {
                    let location = match issue.line() {
                        Some(line) => format!("{}:{line}", issue.path().display()),
                        None => issue.path().display().to_string(),
                    };
                    let owner = issue_owner(issue, Some(display));
                    format!(
                        "{location}  {owner}  {:?}: {}",
                        issue.kind(),
                        issue.message()
                    )
                })
                .collect(),
        );
    }
    text.push_str(&summary(report, show_allowed));
    if display.is_some() {
        text.push_str(&format!(
            "\nAnalysis issues: {}\n",
            uncertainty.unwrap_or(report).issues().len()
        ));
    }
    text
}

fn summary(report: &Report, show_allowed: bool) -> String {
    let counts = report.counts();
    let mut text = String::from("Summary:\n");
    for line in [
        format!("Files: {}", counts.files),
        format!("Methods: {}", counts.methods),
        format!(
            "Calls: {} (allowed {}, violations {}, unresolved {})",
            counts.calls, counts.allowed, counts.violations, counts.unresolved
        ),
        format!("Hybrid classes: {}", counts.hybrid_classes),
        format!("Source errors: {}", counts.source_errors),
        format!("Type reading errors: {}", counts.type_errors),
    ] {
        text.push_str(&format!("  {line}\n"));
    }
    let reasons = reason_counts(report.findings(), is_real_violation);
    if !reasons.is_empty() {
        text.push_str("\nReasons for violations:\n");
        for (reason, count) in reasons {
            text.push_str(&format!("  {count}  {reason}\n"));
        }
    }
    let allowed = reason_counts(report.findings(), is_allowed);
    if show_allowed && !allowed.is_empty() {
        text.push_str("\nReasons for allowed calls:\n");
        for (reason, count) in allowed {
            text.push_str(&format!("  {count}  {reason}\n"));
        }
    }
    text
}

fn reason_counts(
    findings: &[Finding],
    keep: impl Fn(&Finding) -> bool,
) -> Vec<(&'static str, usize)> {
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for finding in findings.iter().filter(|finding| keep(finding)) {
        *counts.entry(category(finding.reason())).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts
}

fn section(text: &mut String, title: &str, lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }
    text.push_str(&format!("{title} ({}):\n", lines.len()));
    for line in lines {
        text.push_str(&line);
        text.push('\n');
    }
    text.push('\n');
}

pub(crate) fn is_real_violation(finding: &Finding) -> bool {
    finding.is_violation() && !finding.is_unresolved()
}

pub(crate) fn is_allowed(finding: &Finding) -> bool {
    !finding.is_violation()
}

pub(crate) fn finding_owner(finding: &Finding, display: Option<&dyn Fn(&str) -> String>) -> String {
    match display {
        Some(display) => format!(
            "{}#{}",
            display(finding.class_name()),
            finding.method_name()
        ),
        None => format!("{}.{}", finding.class_name(), finding.method_name()),
    }
}

pub(crate) fn hybrid_class_name(
    finding: &HybridFinding,
    display: Option<&dyn Fn(&str) -> String>,
) -> String {
    display.map_or_else(
        || finding.hybrid().class().to_owned(),
        |display| display(finding.hybrid().class()),
    )
}

pub(crate) fn issue_owner(
    issue: &AnalysisIssue,
    display: Option<&dyn Fn(&str) -> String>,
) -> String {
    issue
        .owner()
        .map(|target| {
            let class = display.map_or_else(
                || target.class_name().to_owned(),
                |display| display(target.class_name()),
            );
            match target.method_name() {
                Some(method) => format!("{class}#{method}"),
                None => class,
            }
        })
        .unwrap_or_else(|| "project".into())
}

fn finding_line(
    finding: &Finding,
    verdict: &str,
    display: Option<&dyn Fn(&str) -> String>,
) -> String {
    format!(
        "{}:{}  {}  {}()  {}: {}",
        finding.path().display(),
        finding.line(),
        finding_owner(finding, display),
        finding.call(),
        verdict,
        describe(finding.reason())
    )
}

fn hybrid_line(finding: &HybridFinding, display: Option<&dyn Fn(&str) -> String>) -> String {
    let hybrid = finding.hybrid();
    format!(
        "{}  {}  Hybrid class: behavior: {}; setters: {}",
        finding.path().display(),
        hybrid_class_name(finding, display),
        hybrid.behavior_methods().join(", "),
        hybrid.setters().join(", ")
    )
}

pub(crate) fn error_line(error: &ReadError) -> String {
    let location = match error.line() {
        Some(line) => format!("{}:{line}", error.path().display()),
        None => error.path().display().to_string(),
    };
    format!("{location}  Error: {}", error.message())
}

#[cfg(test)]
mod tests;
