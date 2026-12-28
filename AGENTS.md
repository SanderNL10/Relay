# AGENTS.md

Shared instructions for coding agents (Freebuff, OpenCode, Antigravity) in this repository.

## Graphify (0-token local code graph)
- Always use Graphify on code projects. If `graphify-out/graph.json` already exists, keep it fresh (`graphify update .`, 0 LLM tokens) and query it first. If it is NOT set up yet, ask the user first before initializing it (`graphify extract . --code-only`).
- Check `graphify-out/GRAPH_REPORT.md` or run:
  `graphify def NAME`, `graphify callers NAME`, `graphify callees NAME`, `graphify affected NAME`, or `graphify query "<question>"`.
- Never commit `graphify-out/` (gitignored).

## Build & Test Rules (Relay v3.0.0)
- Release builds only: `cargo test --profile release-fast` (in `app/`). Build x64 and ARM64 separately (e.g. `Build.bat x64` and `Build.bat arm64` in parallel with separate target dirs) to speed up builds.
- Keep 0 compiler/Slint warnings and 0 loose DLLs.
- Never push, tag, or publish without explicit user approval.
- Never read or print `secrets.dpapi`.
