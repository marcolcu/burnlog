# Changelog

## [0.1.6] - 2026-11-29

- Group session token totals by day or week using the earliest observed UTC timestamp.
- Keep unavailable usage and incomplete coverage visible in summaries.

## [0.1.5] - 2026-11-29

- Label supported Codex exec tool references without exposing their contents.
- Clarify token coverage when Codex usage formats overlap.

## [0.1.1] - 2026-11-27

- Count tool calls per block while deduplicating usage by assistant `message.id`; estimate linked result sizes from text length.
- Report user prompts, assistant messages, tool calls, session span, estimated active time, and measured context threshold facts.
- Use privacy-safe tool labels, repeated Read/Edit targets, boundary counts, and typed ignored/unparsed breakdowns.

## [0.1.0] - 2026-11-26

Initial release.

- Analyze Claude Code session logs for token totals, context growth, tool results, repeated reads, and findings.
- Support table and JSON reports, with selection of one session or all sessions.
- Read logs locally without modifying them or making network calls.
