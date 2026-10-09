---
name: codex-pace
description: Check current Codex quota pace and explain whether usage is ahead or behind the even-use schedule.
---

Use the `get_codex_pace` MCP tool for current quota windows and computed pace metrics. Use `get_codex_windows` when raw window durations, reset timestamps, or all dynamically discovered buckets are needed. Use `get_codex_pace_history` only when the user asks about local history; it is populated by the Codex Pace desktop app.

Explain each window using the returned classification, quality, usage, elapsed percentage, pace delta, and reset estimate. Preserve unavailable values and quality warnings. Never infer a fixed duration from `primary` or `secondary`, infer account-wide blocking from a model-specific bucket, or treat missing fields as zero. The tools are read-only and cannot submit Codex work or change account settings.
