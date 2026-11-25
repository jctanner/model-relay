# CC-123: OpenAI/Codex upstream

## Status

Phase 1 complete 2026-11-25: source review and unauthenticated redirect_uri
probes. Plan and ADR-0003 draft reported to jtanner; no implementation yet.
See [plan](../../plans/cc-123-openai-codex-upstream.md).

## Phase 1 evidence

- Reviewed openai/codex `06f334aa` (`codex-rs/login`, `model-provider*`,
  `codex-api`), sparse clone at `~/workspace/github/openai/codex`.
- Probed `auth.openai.com/oauth/authorize` 13 times without signing in, using a
  public client ID and PKCE verifiers that were discarded. Results are in the plan.
- No credentials were read, created or logged. `~/.codex` was not accessed.

## Pending

- jtanner: approve or adjust the design. Optional: one real sign-in using a
  `127.0.0.1:<non-1455>` URL, only if an auto-capture listener is wanted.
- Phase 2 per the plan after approval.
