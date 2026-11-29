//! Library entry point for the burnlog CLI.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};

pub mod analyze;
pub mod model;
pub mod render;
pub mod source;

#[derive(Parser)]
#[command(name = "burnlog", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Analyze session logs and report token usage.
    Report {
        /// Log source to analyze.
        #[arg(long, value_enum, default_value_t = LogSource::Claude)]
        source: LogSource,
        /// Report all sessions, sorted by total tokens descending.
        #[arg(long, conflicts_with = "session_id")]
        all: bool,
        /// Select a session by its session ID.
        session_id: Option<String>,
        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Remove extra whitespace from the output.
        #[arg(long)]
        compact: bool,
        /// Group whole sessions by their earliest observed date in UTC.
        #[arg(long, value_enum, conflicts_with_all = ["all", "session_id"])]
        summary: Option<SummaryPeriod>,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum LogSource {
    Claude,
    Codex,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum SummaryPeriod {
    Daily,
    Weekly,
}

struct SessionSummary {
    session_id: String,
    report: analyze::SessionReport,
    parse_stats: source::claude_code::ParseStats,
    daily: Option<String>,
    weekly: Option<String>,
}

pub fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Report {
            source,
            all,
            session_id,
            json,
            compact,
            summary,
        } => run_report(source, all, session_id.as_deref(), json, compact, summary),
    }
}

fn run_report(
    source: LogSource,
    all: bool,
    selected_id: Option<&str>,
    json: bool,
    compact: bool,
    summary: Option<SummaryPeriod>,
) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let paths = match source {
        LogSource::Claude => source::claude_code::discover_sessions(&cwd)?,
        LogSource::Codex => source::codex::discover_sessions(&cwd)?,
    };
    if paths.is_empty() {
        bail!(
            "No {} session logs found for the current directory.",
            match source {
                LogSource::Claude => "Claude Code",
                LogSource::Codex => "Codex",
            }
        );
    }

    let mut sessions = paths
        .iter()
        .map(|path| parse_session(path, source))
        .collect::<Result<Vec<_>>>()?;
    if let Some(period) = summary {
        let mut groups = BTreeMap::<String, render::SummaryRow>::new();
        let source_name = match source {
            LogSource::Claude => "claude",
            LogSource::Codex => "codex",
        };
        for session in &sessions {
            let key = match period {
                SummaryPeriod::Daily => &session.daily,
                SummaryPeriod::Weekly => &session.weekly,
            }
            .as_deref()
            .unwrap_or("unknown")
            .to_owned();
            let row = groups
                .entry(key.clone())
                .or_insert_with(|| render::SummaryRow {
                    period: key,
                    source: source_name,
                    sessions: 0,
                    input: None,
                    output: None,
                    cache_read: None,
                    cache_write: None,
                    incomplete: false,
                });
            row.sessions += 1;
            let stats = &session.parse_stats;
            let totals = &session.report.token_totals;
            for (sum, value, count) in [
                (&mut row.input, totals.input, stats.usage_input),
                (&mut row.output, totals.output, stats.usage_output),
                (
                    &mut row.cache_read,
                    totals.cache_read,
                    stats.usage_cache_read,
                ),
                (
                    &mut row.cache_write,
                    totals.cache_write,
                    stats.usage_cache_write,
                ),
            ] {
                if count > 0 {
                    *sum = Some(sum.unwrap_or(0) + value);
                }
                if count < stats.usage_messages || stats.usage_messages == 0 {
                    row.incomplete = true;
                }
            }
            row.incomplete |= stats.cache_write_unavailable
                || stats.usage_mixed_sources
                || stats.unparsed > 0
                || stats.usage_coverage_basis == Some("response_records");
        }
        let rows: Vec<_> = groups.into_values().collect();
        if json {
            let value = render::summary_json(&rows);
            println!(
                "{}",
                if compact {
                    serde_json::to_string(&value)?
                } else {
                    serde_json::to_string_pretty(&value)?
                }
            );
        } else {
            println!("{}", render::summary_table(&rows));
        }
        return Ok(());
    }
    if all {
        sessions.sort_by_key(|session| std::cmp::Reverse(total_tokens(&session.report)));
    } else if let Some(session_id) = selected_id {
        sessions.retain(|session| session.session_id == session_id);
        if sessions.is_empty() {
            bail!("No Claude Code session found with ID '{session_id}'.");
        }
    } else {
        sessions.truncate(1);
    }

    if json {
        let values: Vec<_> = sessions
            .iter()
            .map(|session| {
                render::json_value(
                    &session.session_id,
                    &session.report,
                    session.parse_stats.clone(),
                )
            })
            .collect();
        let value = if all {
            serde_json::Value::Array(values)
        } else {
            values
                .into_iter()
                .next()
                .context("no session selected for JSON output")?
        };
        let output = if compact {
            serde_json::to_string(&value)?
        } else {
            serde_json::to_string_pretty(&value)?
        };
        println!("{output}");
    } else {
        let reports: Vec<_> = sessions
            .iter()
            .map(|session| {
                render::table(
                    &session.session_id,
                    &session.report,
                    session.parse_stats.clone(),
                    compact,
                )
            })
            .collect();
        println!("{}", reports.join(if compact { "\n" } else { "\n\n" }));
    }
    Ok(())
}

fn parse_session(path: &PathBuf, source: LogSource) -> Result<SessionSummary> {
    let file = File::open(path)
        .with_context(|| format!("failed to open session log {}", path.display()))?;
    let (events, stats) = match source {
        LogSource::Claude => {
            source::claude_code::parse(BufReader::new(file)).map_err(anyhow::Error::from)
        }
        LogSource::Codex => source::codex::parse(BufReader::new(file)).map_err(anyhow::Error::from),
    }
    .with_context(|| format!("failed to parse session log {}", path.display()))?;
    let session_id = events
        .iter()
        .find_map(|event| event.session_id.clone())
        .or_else(|| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "unknown".to_owned());
    let mut report = analyze::analyze(&events);
    let daily = analyze::session_period(&events, false);
    let weekly = analyze::session_period(&events, true);
    if stats.session_id_count > 1 {
        report.resumed_session = analyze::ResumeStatus::Yes;
    }
    Ok(SessionSummary {
        session_id,
        report,
        parse_stats: stats,
        daily,
        weekly,
    })
}

fn total_tokens(report: &analyze::SessionReport) -> u64 {
    let totals = &report.token_totals;
    totals.input + totals.output + totals.cache_read + totals.cache_write
}
