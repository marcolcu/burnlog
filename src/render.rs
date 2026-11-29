//! Report output formatting.

use serde_json::{Value, json};

use crate::analyze::{SessionReport, TOP_TOOL_RESULT_LIMIT};
use crate::source::claude_code::ParseStats;

/// Aggregated session totals for a calendar period.
pub struct SummaryRow {
    pub period: String,
    pub source: &'static str,
    pub sessions: usize,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    pub incomplete: bool,
}

pub fn summary_json(rows: &[SummaryRow]) -> Value {
    Value::Array(
        rows.iter()
            .map(|row| {
                json!({
                    "period": row.period,
                    "source": row.source,
                    "sessions": row.sessions,
                    "token_totals": {
                        "input": row.input,
                        "output": row.output,
                        "cache_read": row.cache_read,
                        "cache_write": row.cache_write,
                    },
                    "incomplete": row.incomplete,
                })
            })
            .collect(),
    )
}

pub fn summary_table(rows: &[SummaryRow]) -> String {
    let mut lines = vec![
        "SUMMARY (whole-session totals grouped by earliest observed timestamp, UTC; weeks start Monday)".to_owned(),
        "Period | Source | Sessions | Input | Output | Cache read | Cache write".to_owned(),
    ];
    for row in rows {
        lines.push(format!(
            "{} | {} | {} | {} | {} | {} | {}{}",
            row.period,
            row.source,
            format_number(row.sessions as u64),
            display_option(row.input),
            display_option(row.output),
            display_option(row.cache_read),
            display_option(row.cache_write),
            if row.incomplete {
                " (usage incomplete)"
            } else {
                ""
            },
        ));
    }
    if rows.iter().any(|row| row.period == "unknown") {
        lines.push("unknown: sessions with no valid timestamp".to_owned());
    }
    if rows.iter().any(|row| row.incomplete) {
        lines.push(
            "Usage totals include only observed values; coverage may be incomplete".to_owned(),
        );
    }
    lines.join("\n")
}

pub fn json_value(session_id: &str, report: &SessionReport, stats: ParseStats) -> Value {
    json!({
        "session_id": session_id,
        "user_prompts": report.user_prompts,
        "prompt_count_uncertain": stats.prompt_count_uncertain,
        "assistant_messages": report.assistant_messages,
        "tool_calls": report.tool_calls,
        "span_seconds": report.span_seconds,
        "active_seconds": report.active_seconds,
        "active_seconds_estimated": true,
        "resumed_session": match report.resumed_session { crate::analyze::ResumeStatus::Yes => "yes", crate::analyze::ResumeStatus::No => "no", crate::analyze::ResumeStatus::Unknown => "unknown" },
        "cache_read_share_percent": cache_read_share(report, &stats),
        "token_totals": {
            "input": available_total(report.token_totals.input, stats.usage_input, &stats),
            "output": available_total(report.token_totals.output, stats.usage_output, &stats),
            "cache_read": available_total(report.token_totals.cache_read, stats.usage_cache_read, &stats),
            "cache_write": (!stats.cache_write_unavailable).then_some(report.token_totals.cache_write),
        },
        "context_growth": report.context_growth,
        "initial_context_size": report.initial_context_size,
        "context_fact": report.context_fact.as_ref().map(|fact| json!({
            "calls": fact.calls,
            "assistant_calls": fact.assistant_calls,
            "cache_read_percent": fact.cache_read_percent,
            "first_turn": fact.first_turn,
        })),
        "boundary_count": report.boundary_count,
        "top_tool_results": report.top_tool_results.iter().take(TOP_TOOL_RESULT_LIMIT).map(|item| json!({
            "tool_name": item.tool_name,
            "label": item.label,
            "turn": item.turn,
            "size": item.size,
            "estimated": item.estimated,
        })).collect::<Vec<_>>(),
        "unavailable_tool_result_sizes": report.unavailable_tool_result_sizes,
        "repeated_reads": repeated_json(&report.repeated_reads),
        "repeated_edits": repeated_json(&report.repeated_edits),
        "unparsed": stats.unparsed,
        "unparsed_percent": unparsed_percent(&stats),
        "usage_mixed_sources": stats.usage_mixed_sources,
        "usage_coverage_basis": stats.usage_coverage_basis,
        "usage_coverage": {
            "messages": stats.usage_messages,
            "input": stats.usage_input,
            "output": stats.usage_output,
            "cache_read": stats.usage_cache_read,
            "cache_write": stats.usage_cache_write,
        },
        "unparsed_breakdown": {
            "invalid_json": stats.invalid_json,
            "unknown_type": stats.unknown_type,
            "deserialize_failed": stats.deserialize_failed,
            "other": stats.other,
            "types": stats.unknown_types,
        },
        "ignored": stats.ignored,
        "ignored_types": stats.ignored_types,
    })
}

fn repeated_json(values: &[crate::analyze::RepeatedRead]) -> Vec<Value> {
    values
        .iter()
        .map(|item| {
            json!({
                "path": item.path,
                "count": item.count,
            })
        })
        .collect()
}

pub fn table(session_id: &str, report: &SessionReport, stats: ParseStats, compact: bool) -> String {
    let mut lines = vec![format!("SESSION {session_id}")];
    lines.push(format!(
        "User prompts: {} | Assistant messages: {} | Tool calls: {} | Span: {} | Active (est.): {} | Cache-read share: {}",
        format_number(report.user_prompts as u64),
        format_number(report.assistant_messages as u64),
        format_number(report.tool_calls as u64),
        duration(report.span_seconds),
        duration(report.active_seconds),
        cache_read_share(report, &stats).map_or_else(|| "n/a".to_owned(), |value| format!("{value:.1}%"))
    ));
    lines.push(format!(
        "Resumed session: {}",
        match report.resumed_session {
            crate::analyze::ResumeStatus::Yes => "yes",
            crate::analyze::ResumeStatus::No => "no",
            crate::analyze::ResumeStatus::Unknown => "unknown",
        }
    ));
    if stats.prompt_count_uncertain {
        lines.push("Prompt count may be incomplete or include duplicates".to_owned());
    }
    section(&mut lines, "TOKENS", compact);
    lines.push(format!(
        "  input: {}",
        display_option(available_total(
            report.token_totals.input,
            stats.usage_input,
            &stats
        ))
    ));
    lines.push(format!(
        "  output: {}",
        display_option(available_total(
            report.token_totals.output,
            stats.usage_output,
            &stats
        ))
    ));
    lines.push(format!(
        "  cache read: {}",
        display_option(available_total(
            report.token_totals.cache_read,
            stats.usage_cache_read,
            &stats
        ))
    ));
    lines.push(format!(
        "  cache write: {}",
        if stats.cache_write_unavailable {
            "n/a".to_owned()
        } else {
            format_number(report.token_totals.cache_write)
        }
    ));
    if stats.usage_mixed_sources {
        lines.push(
            "  Mixed usage formats: totals use response records only; snapshot may overlap response records; earlier usage and full coverage are unknown"
                .to_owned(),
        );
    }
    match stats.usage_coverage_basis {
        Some("response_records") => lines.push(
            "  Usage basis: response records; coverage of all responses is unknown".to_owned(),
        ),
        Some("cumulative_snapshot") => lines.push(
            "  Usage basis: cumulative snapshot; per-response coverage is unknown".to_owned(),
        ),
        _ => {}
    }
    lines.push(format!(
        "  Usage coverage (observations): input {}/{}, output {}/{}, cache read {}/{}, cache write {}/{}; incomplete totals include only observed values",
        stats.usage_input, stats.usage_messages, stats.usage_output, stats.usage_messages,
        stats.usage_cache_read, stats.usage_messages, stats.usage_cache_write, stats.usage_messages
    ));

    section(&mut lines, "CONTEXT GROWTH", compact);
    for (label, value) in [
        ("first observed turn", report.context_growth[0]),
        ("middle", report.context_growth[1]),
        ("end", report.context_growth[2]),
    ] {
        lines.push(format!("  {label}: {}", display_option(value)));
    }
    if let Some(fact) = &report.context_fact {
        lines.push(format!("  {} of {} assistant calls had context >= 150,000 tokens ({:.1}% of cache-read tokens); first crossed at turn {}", fact.calls, fact.assistant_calls, fact.cache_read_percent, format_number(fact.first_turn as u64)));
    }
    lines.push(format!("  boundaries detected: {}", report.boundary_count));

    section(&mut lines, "TOP TOOL RESULTS", compact);
    if report.top_tool_results.is_empty() {
        lines.push(format!(
            "  size unavailable for {} blocks",
            report.unavailable_tool_result_sizes
        ));
    } else {
        for item in report.top_tool_results.iter().take(TOP_TOOL_RESULT_LIMIT) {
            lines.push(format!(
                "  {} | {} | turn {} | {} tokens (est.)",
                item.tool_name.as_deref().unwrap_or("unknown tool"),
                item.label.as_deref().unwrap_or("unknown target"),
                format_number(item.turn as u64),
                format_number(item.size)
            ));
        }
        if report.unavailable_tool_result_sizes > 0 {
            lines.push(format!(
                "  size unavailable for {} blocks",
                report.unavailable_tool_result_sizes
            ));
        }
    }
    section(&mut lines, "REPEATED READS", compact);
    if report.read_calls == 0 {
        lines.push(
            "  no Read tool calls in this session (file access via Bash is not tracked)".to_owned(),
        );
    } else if report.repeated_reads.is_empty() {
        lines.push(format!(
            "  none ({} Read calls, 0 repeated)",
            report.read_calls
        ));
    } else {
        repeated_lines(&mut lines, &report.repeated_reads, "reads");
    }
    section(&mut lines, "REPEATED EDITS", compact);
    if report.repeated_edits.is_empty() {
        lines.push(format!(
            "  none ({} Edit/Write calls, 0 repeated)",
            report.edit_write_calls
        ));
    } else {
        repeated_lines(&mut lines, &report.repeated_edits, "edits");
    }

    lines.push(format!(
        "unknown type: {} ({})",
        stats.unknown_type,
        type_breakdown(&stats.unknown_types)
    ));
    lines.push(format!(
        "Unparsed lines: {} (invalid JSON: {}, deserialize failed: {}, other: {})",
        format_number(stats.unparsed as u64),
        format_number(stats.invalid_json as u64),
        format_number(stats.deserialize_failed as u64),
        format_number(stats.other as u64)
    ));
    lines.push(format!(
        "Unparsed share: {}",
        unparsed_percent(&stats).map_or_else(|| "n/a".to_owned(), |value| format!("{value:.1}%"))
    ));
    lines.push(format!(
        "Ignored lines: {} ({})",
        format_number(stats.ignored as u64),
        type_breakdown(&stats.ignored_types)
    ));
    lines.join("\n")
}

fn unparsed_percent(stats: &ParseStats) -> Option<f64> {
    let total = stats.parsed + stats.unparsed + stats.ignored;
    (total > 0).then(|| stats.unparsed as f64 * 100.0 / total as f64)
}

fn available_total(total: u64, observations: usize, stats: &ParseStats) -> Option<u64> {
    (!stats.cache_write_unavailable || observations > 0).then_some(total)
}

fn repeated_lines(lines: &mut Vec<String>, values: &[crate::analyze::RepeatedRead], noun: &str) {
    for item in values {
        lines.push(format!("  {} | {} {}", item.path, item.count, noun));
    }
}

fn type_breakdown(values: &std::collections::BTreeMap<String, usize>) -> String {
    let mut values: Vec<_> = values.iter().collect();
    values.sort_by(|(left_name, left_count), (right_name, right_count)| {
        right_count
            .cmp(left_count)
            .then_with(|| left_name.cmp(right_name))
    });
    let shown = values
        .iter()
        .take(8)
        .map(|(name, count)| format!("{name}: {count}"))
        .collect::<Vec<_>>();
    let mut result = shown.join(", ");
    if values.len() > 8 {
        result.push_str(&format!(", +{} more", values.len() - 8));
    }
    result
}

fn section(lines: &mut Vec<String>, title: &str, compact: bool) {
    if !compact {
        lines.push(String::new());
    }
    lines.push(title.to_owned());
}

fn display_option(value: Option<u64>) -> String {
    value.map_or_else(|| "n/a".to_owned(), format_number)
}
fn duration(seconds: Option<u64>) -> String {
    seconds.map_or_else(
        || "n/a".to_owned(),
        |seconds| format!("{}h {}m", seconds / 3600, (seconds % 3600) / 60),
    )
}
fn cache_read_share(report: &SessionReport, stats: &ParseStats) -> Option<f64> {
    if stats.usage_messages == 0
        || stats.usage_input != stats.usage_messages
        || stats.usage_cache_read != stats.usage_messages
        || (!stats.cache_write_unavailable && stats.usage_cache_write != stats.usage_messages)
    {
        return None;
    }
    let input_side = report.token_totals.input
        + report.token_totals.cache_read
        + report.token_totals.cache_write;
    (input_side > 0).then(|| report.token_totals.cache_read as f64 * 100.0 / input_side as f64)
}
fn format_number(value: u64) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}
