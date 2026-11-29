# Codex `exec` label investigation

## Finding

Burnlog 0.1.4 labels Codex `exec` tool results as `tool execution`. This avoids exposing code, but does not distinguish the operations behind results in a report. The supplied screenshot shows this limitation; it does not establish the shape of the underlying session records.

Code Mode can run JavaScript that invokes nested tools. One `exec` call can refer to multiple tools, so its result cannot necessarily be attributed to one command. The [OpenAI programmatic tool calling guide](https://developers.openai.com/api/docs/guides/tools-programmatic-tool-calling) describes this model, and the [Codex Code Mode implementation](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/code_mode/mod.rs) handles nested function and freeform tool payloads.

## Original proposal

Investigate conservative classification of recognizable nested tool references into fixed labels such as `shell` or `patch`. Use `mixed` when multiple categories are recognized and retain `tool execution` when the input is ambiguous or unsupported. Test representative function and freeform call shapes using synthetic fixtures before changing the parser.

Only fixed, allowlisted labels may reach table or JSON output. Never emit JavaScript, command arguments, paths, prompts, or tool results. Do not execute the input being classified. Test strings, comments, malformed inputs, dynamic calls, multiple operations, and secret-bearing text so they cannot cause unsafe output or misleading claims.

## Original limits

Static inspection identifies references in code, not proof that an operation actually ran; conditionals, strings, comments, and dynamic code make naive substring matching unreliable. If a category cannot be determined reliably, retain the generic label. A multi-tool result also has a shared size, not a verified per-tool breakdown.

First verify the actual documented record shapes and assess whether reliable classification is feasible without a new dependency. Do not read real session logs. Keep existing JSON fields compatible and document any new label semantics. This was the status at the start of the investigation; see the implementation decision below for current behavior.

## Investigation result

The current upstream [Code Mode tool specification](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/code_mode/execute_spec.rs) defines `exec` as a freeform tool whose input is JavaScript source, optionally preceded by an `@exec` pragma. Its [handler](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/code_mode/execute_handler.rs) accepts a custom tool payload containing raw source. The [response-item model](https://github.com/openai/codex/blob/main/codex-rs/protocol/src/models.rs) distinguishes `custom_tool_call` from `function_call`. These sources establish the current protocol and handler, not the exact contents of every historical session file. The existing synthetic `function_call` example with JSON `arguments.code` is therefore not evidence of the current freeform shape.

Nested function tools receive object arguments; nested freeform tools receive strings, according to the [nested payload implementation](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/code_mode/mod.rs). This distinction concerns the calls made *inside* the JavaScript, not a guarantee that separate nested calls or their individual output sizes appear in the session record.

**Initial decision: retain `tool execution`.** A JavaScript reference can be inside a comment, string, unreachable branch, or uncalled function; aliases, computed properties, shadowing, and dynamic calls add ambiguity. A substring search cannot classify these reliably. Even a complete JavaScript parser identifies syntax, not which tools actually ran or which produced the shared output. A narrowly accepted syntax could label some references, but would need clearly different semantics and extensive validation; its coverage and value are not established. No dependency or parser change is justified by this evidence.

To revisit, first obtain a documented, privacy-safe source of actual nested execution metadata, or explicitly define labels as *static references*, not executed operations. Verify its record shapes with synthetic examples and establish how mixed and unknown operations are represented before proposing a change. No real session logs were inspected.

## Follow-up: actual nested execution metadata

The upstream [Rollout Trace documentation](https://github.com/openai/codex/blob/main/codex-rs/rollout-trace/README.md) describes an opt-in local diagnostic bundle, enabled by `CODEX_ROLLOUT_TRACE_ROOT`. Its `trace.jsonl` records runtime events, and `state.json` is a separately generated reduced view. The [runtime model](https://github.com/openai/codex/blob/main/codex-rs/rollout-trace/src/model/runtime.rs) links a nested tool requester to a code cell and includes categories such as `exec_command` and `apply_patch`. This is a potential source of actual dispatched calls rather than guesses from JavaScript.

It is not a drop-in source for existing session reports: tracing must have been enabled when the session ran, bundles are separate from ordinary session JSONL, and recording can be incomplete or stop at a storage limit. Bundles can contain sensitive prompts, paths, commands, and outputs. The runtime model also distinguishes tool results returned to JavaScript from what the model observed. Therefore, a nested result size cannot automatically be attributed to the model-visible `exec` output or treated as token usage.

**Trace decision:** do not enable tracing or read trace bundles. A future trace integration would need explicit scope, a verified session-to-trace correlation, incomplete-record handling, synthetic fixtures, and privacy-safe output. Use only fixed labels from known categories; never print raw summaries or payloads.

## Trace integration assessment

The upstream [trace contract](https://github.com/openai/codex/blob/main/codex-rs/rollout-trace/README.md) identifies `root_thread_id` for bundle discovery and `rollout_id` for the observed rollout/session. These are candidate correlation fields, but their relationship to every session and resumed or child thread needs a synthetic end-to-end verification before use. The reduced `state.json` is the documented consumer interface; its schema is versioned but breaking changes are allowed. Raw trace events and payload formats are temporary implementation details.

Reduction requires the exact recording Codex executable, and the documented command writes `state.json` by default. Burnlog's current read-only session workflow must not silently run that command or create files. Supporting already-reduced traces would still require explicit discovery and correlation rules, version checks, recording-completeness reporting, and careful separation of runtime results from model-visible output.

**Recommendation: defer trace support.** It only helps sessions recorded with an opt-in diagnostic feature, adds a separate evolving input format, and does not establish a per-tool share of the existing `exec` output. Revisit when users need reports from already-recorded traces and synthetic evidence establishes the join. Until then, do not infer actual executions from ordinary session records.

## Implementation decision

Following the investigation, static reference labels were explicitly requested. Burnlog recognizes one or more complete direct `await` calls with JSON arguments for `exec_command` or `apply_patch`, separated by semicolons. It labels these `shell reference`, `patch reference`, or `mixed reference` when both categories appear. All other syntax retains `tool execution`; these labels do not use diagnostic traces or claim that an operation executed.


## Completed: static reference labels

The CLI and parser now cover single and mixed references, generic fallback, privacy, and estimated whole-output size with synthetic records. Unquoted JavaScript object keys remain unsupported. See `docs/codex-format.md` for the accepted grammar. Keep the static-reference and trace limitations above in mind when changing this behavior.

## Work for the next session: Codex token completeness

Investigate whether reports can safely account for earlier usage when a session contains both cumulative `token_count` snapshots and per-response `token_usage_record` entries. Today burnlog prefers per-response records and warns that earlier usage may be missing. Do not assume the snapshot and response records are disjoint or that their fields have identical semantics: combining them blindly can double-count tokens. Coverage counts describe observed records, not proof that every response was recorded.

1. Inspect the current Codex parser, analysis, reporting, and synthetic tests. Verify the relevant upstream record semantics and ordering using documented sources or source code, without reading real session logs. Establish whether a reliable boundary exists between cumulative and per-response usage, including resumed sessions, duplicate response IDs, missing fields, counter resets, and out-of-order records.
2. If the evidence supports an exact, unambiguous reconciliation, define its invariants and add synthetic tests **before** implementation. Preserve streaming, distinguish cached input correctly, keep unavailable values unavailable, and avoid double counting. Verify table and JSON output and retain existing JSON fields.
3. If reconciliation cannot be proven safe, retain the current totals and improve the coverage warning only where it makes the uncertainty clearer. Add synthetic tests for the chosen behavior; do not present an estimate as measured usage.

## Token completeness investigation result

**Decision: keep response-record totals when formats are mixed.** Upstream describes per-response usage and rolling cumulative totals, but the available contract does not establish a safe boundary across resumed sessions, duplicate or missing response IDs, missing fields, counter resets, or out-of-order records. Adding snapshots could double-count; taking a difference could invent usage when records are incomplete.

The synthetic mixed-format test confirms that burnlog still deduplicates repeated response IDs and reports only observed response-record usage. Table output now says the snapshot may overlap response records and that earlier usage and full coverage are unknown. JSON field names and measured totals remain unchanged. No real logs were read.

Keep the CLI local and read-only; do not inspect real logs, enable tracing, add network behavior, or expose prompts, paths, commands, or results. Do not add a dependency without asking. Run targeted Codex tests, targeted Clippy, and format checks; run the full required checks before any commit. Document the evidence, supported cases, and unresolved limitations.

## Previous work request: static references (completed)

Implement the following in order. The existing labels describe **static references**, never verified execution. Inspect the current parser and tests first; preserve the existing streaming architecture and JSON fields. Write each feature test before its implementation. Do not add a dependency without asking.

### 1. Establish CLI coverage first

Add an end-to-end CLI test using an isolated temporary Codex session and synthetic records. Run both table and `--json` output. Verify the existing `shell reference` and `patch reference` labels, the generic fallback, and that synthetic secrets, paths, JavaScript, and tool results never appear. Confirm the result size remains an estimate for the whole output. This protects the current behavior before extending it.

### 2. Add mixed references

Add `mixed reference` when a complete, unambiguous supported input contains both a shell reference and a patch reference. Define a small accepted grammar before implementing it; reject the entire input when any part is unsupported, unknown, malformed, or ambiguous. Keep `tool execution` as the fallback. Cover multiple calls of the same category, mixed categories, comments, strings, conditionals, dynamic calls, malformed input, unknown tools, and secret-bearing arguments with synthetic tests. Verify both output formats through the CLI test.

### 3. Extend common JavaScript syntax carefully

Evaluate support for common forms such as unquoted object property names, using synthetic examples. Add only a narrowly defined grammar that can be recognized without executing input or mistaking comments, strings, nested expressions, or dynamic syntax for calls. Unsupported or uncertain syntax must remain `tool execution`; do not use substring matching. If safe support would require a JavaScript parser or a new crate, document the limitation and ask before adding the dependency instead of building an incomplete general parser.

### Completion checks

- Keep labels allowlisted and explicitly describe their static-reference meaning in `docs/codex-format.md`. Never output source, arguments, paths, prompts, or results.
- Do not read real session logs, enable tracing, or attribute shared output size to individual tools.
- Run targeted Codex tests, targeted Clippy, and format checks. Report supported forms and remaining fallback cases. If preparing a commit, also run the full checks required by `AGENTS.md`.
