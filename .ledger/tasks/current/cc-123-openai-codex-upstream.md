# CC-123: OpenAI/Codex upstream

## Status

**Live-proven 2026-12-01.** A real ChatGPT sign-in (paste-back) and a real Codex
CLI turn through model-relay-ops both succeeded. Still pending jtanner: push/PRs
(merging with CC-127's deploy files) and replacing the VM's local test image with
a published release.

- [x] Synthetic provider tests, then a live Codex CLI turn through the relay.
- [x] PR #2 merged to `main` (`76036f4`), https://github.com/jctanner/model-relay/pull/2.
- [x] Release `2026.12.01` published and running on model-relay-ops; local-image exception ended.
- [x] Pasted relay token: jtanner confirmed it is a relay-only test token; no rotation needed.

See [plan](../../plans/cc-123-openai-codex-upstream.md) and
[ADR-0003](../../decisions/ADR-0003-codex-chatgpt-upstream.md) (accepted).

## Phase 1 evidence

- Reviewed openai/codex `06f334aa` (`codex-rs/login`, `model-provider*`,
  `codex-api`), sparse clone at `~/workspace/github/openai/codex`.
- Probed `auth.openai.com/oauth/authorize` 13 times without signing in, using a
  public client ID and PKCE verifiers that were discarded. Results are in the plan.
- No credentials were read, created or logged. `~/.codex` was not accessed.

## Phase 2 implementation

- `src/codex.rs`: relay-native PKCE + state authorize URL (Codex CLI parameters);
  pasted-callback parser (full URL, query or `code=…&state=…`; strips the
  life-sciences state suffix; `error=` ends the login); one-time form code
  exchange; id_token identity, workspace allow-list and FedRAMP refusal;
  `billing_mode: chatgpt_plan` 0600 store with no API-key field; loads reject any
  `openai_api_key`. Single-flight JSON refresh with rotation, permanent vs
  transient classification and 60s backoff. The refresh must keep the same account.
  Responses passthrough with a header allow-list, a 401 renew-and-resend, SSE
  usage observation, `x-codex-*` plan-usage capture and the Codex catalog proxy.
- `Backend::Codex` (`openai` backend grant). Anthropic/Vertex `execute` refuses
  Codex-routed models; Anthropic catalogs exclude them.
- Accounts: `openai-codex` provider, `allowed_workspace_ids`, login, cancel,
  disconnect and delete serialized with the Codex credential gate. Background
  renewal and refresh endpoint. Inventory seeded empty and configured;
  discovered models start disabled.
- Console: provider option with billing/sharing note, Codex connect copy
  (paste callback URL), identity/plan/usage on the account row, and a
  "Shared by N projects" warning.
- Docs: `docs/upstream-accounts.md` (OpenAI Codex section) and README.

## Validation (2026-11-25)

- Host toolchain (cargo 1.99; the pinned 1.90 dev image is absent locally): 47 tests
  pass, including the new end-to-end synthetic test. That test covers paste-back
  with PKCE verification, wrong-state and bare-code rejection without consuming
  the code, replay conflict, identity/billing status, 0600 store without an API key,
  refresh rotation, disabled-by-default discovery, routing/grants, `/codex/models`
  filtering, Anthropic surface refusal, compressed-body refusal, 401 renew and
  resend, header isolation (client auth/cookie/unknown headers dropped,
  upstream `set-cookie` dropped), telemetry split, no token or prompt material in
  admin responses, zero API-key exchange requests, reused refresh → `needs_login`,
  and disconnect. `cargo fmt --check`, `cargo clippy --all-targets -D warnings`,
  `node --check` and `git diff --check` pass.
- Local binary smoke (`target/codex-smoke`, synthetic issuer/backend): console
  API login via callback paste, model discovery/enable, project and token issue,
  and a **real Codex CLI 0.167.0 `codex exec` turn** with an isolated `CODEX_HOME`
  custom provider → relay `/codex` → synthetic backend. Upstream saw the relay
  bearer and `chatgpt-account-id`, no client key; the log contained no token
  material; the store was 0600 in a 0700 directory.
- Headless Chromium console check (1400px and 390px): account row identity/plan
  usage, Codex connect dialog copy and add-account billing note; no JS errors.
- The pinned 1.90 fmt/test/clippy gate runs in the Breadboard image build.

## Resume 2026-11-30

- Pinned toolchain gate in `rust:1.90.0` (caches under `~/.cache/model-relay-rust190`):
  `cargo fmt --check`, 47/47 tests and `clippy --all-targets -D warnings` pass.
- m720q checkout (`~/workspace/jctanner.personal/model-relay`) has no commits past
  `a2834fa`. CC-127's work is uncommitted: `deploy/model-relay-ops/*`, the
  `cc-127` task file and a `PLAN.md` entry. It was read only, not modified.
- The VM runs `ghcr.io/jctanner/model-relay@sha256:d20ab116…` (release 2026.11.15),
  with no `SHIM_UPSTREAM_TIMEOUT_SECONDS`, so the Codex stream idle timeout is 120s.
- `05f2062`: AGENTS.md Breadboard path corrected.

## VM test deploy 2026-12-01 (jtanner approved "proposal #2" to validate before pushing)

- p15 key authorized on model-relay-ops by jtanner; host keys verified against m720q.
- Built `localhost/model-relay:cc123-5ba5c90` on p15 from `5ba5c90` (production
  Dockerfile; in-image fmt/test/clippy gate passed; image ID `7e21e8fe1cb0…`).
  The mock-backend smoke test passed. Streamed with `podman save | ssh … podman load`
  into the `model-relay` user's storage. This is not a GHCR digest, a deliberate
  exception to the runbook for pre-push validation. Replace it with the published
  release after the PR merges.
- New release `/opt/model-relay/releases/2026.11.30-cc123-5ba5c90`: a copy of
  `2026.11.15` with `Image=` changed and `SHIM_UPSTREAM_TIMEOUT_SECONDS=600` added.
  Stopped, switched `current` atomically, daemon-reload, started. `/data` untouched.
- Checks: health ready, NRestarts=0, admin API unauthenticated 401, `/codex/models`
  unauthenticated 401 locally and over tailnet HTTPS, admin UI 200, no token
  patterns in logs.
- Rollback: delete any Codex account in the console, `ln -sfn
  /opt/model-relay/releases/2026.11.15 current` (atomic `mv -T`), daemon-reload,
  restart. The old GHCR image is still in the service user's storage.
- Coordination (2026-12-01): CC-123 takes over model-relay deploy work on
  model-relay-ops. CC-127 still owns the m720q checkout and the runbook, and is
  holding relay, unit and release changes until the Codex live test finishes.
  Its Anthropic upstream and Haiku test follow on the same relay. The final report
  must state the VM's release and whether the unpublished-image exception remains.
- 2026-12-01 live findings and fixes. jtanner's Codex sign-in succeeded
  (`personal-openai`; `chatgpt_plan`, no API-key field, 0600). The console briefly
  showed a JSON parse error because the code POST returns an empty 202 (an existing
  bug, fixed in `3353c12`). jtanner asked for an OpenAI token type: added in
  `f151c46` (a label with the same authentication as the Anthropic key; never
  token-exchange; kept across grant edits; revoke such keys before rolling back to
  a pre-`f151c46` binary). Redeployed as release
  `2026.11.30-cc123-f151c46` (`localhost/model-relay:cc123-f151c46`, image ID
  `fef8aca69cd0…`). The earlier `2026.11.30-cc123-5ba5c90` and `2026.11.15` are kept.
- 2026-12-01: jtanner's first live turn got 403 "Model access denied". The cause
  was the Codex opt-in inventory (configured, discoveries disabled), not the
  project. jtanner asked for bulk selection: `84750e9` adds Enable all, Disable
  all, a tri-state Access header checkbox, Shift-click ranges and an enabled count.
  This was checked in headless Chrome against a synthetic Codex account at 1400px
  and 390px with no JS errors. Redeployed as release `2026.11.30-cc123-84750e9`
  (local image, exception still in place). The inherit-vs-opt-in default for
  Codex accounts is still an open question for jtanner.

## Live test evidence (2026-12-01, model-relay-ops)

- Client: Codex CLI 0.170.0 on nzxt with an isolated `CODEX_HOME`, custom provider
  `https://model-relay-ops.tailcb82af.ts.net/codex`, an OpenAI-type relay key and
  `-m gpt-6-luna`. Output: `pong`, Codex-reported tokens 9,974.
- Relay record `dbca3257-…`: `backend openai`, `client_api codex-responses`,
  `upstream_auth chatgpt-oauth`, 200, `completion complete`,
  `stop_reason completed`, usage input 9,969 / output 5 / cache read 0
  (= 9,974, matching Codex), first event 638 ms, `synthetic false`.
- Billing: the credential record is `billing_mode: chatgpt_plan` with no
  `openai_api_key` field. The logs show no token-exchange or API-key request.
  The upstream is `chatgpt.com/backend-api/codex`, not `api.openai.com`.
- No token-like strings (`eyJ…`, relay `shim_…`, `sk-…`) anywhere in the container
  logs. The credential file is 0600 in 0700 directories.
- Live bugs found and fixed:
  - ChatGPT's Codex backend streams with **no Content-Type**: `4969651` treats
    untyped streaming replies as SSE. The fixture now omits the header.
  - The test config's `gpt-5.5` is not in the plan's catalog.
  - `41eda9d`/`3c01542` add a rejection reason and an upstream media-type log.
- Plan cost: about 8 discarded 200 replies before the fix (probable small plan
  usage), plus the successful turn. No API billing.
- VM: release `2026.11.30-cc123-4969651`, local image
  `localhost/model-relay:cc123-4969651` (**unpublished-image exception still in
  place**). Earlier local releases and `2026.11.15` (GHCR digest) are kept.

## Release 2026.12.01 (2026-12-01)

- Tag `2026.12.01` on `76036f4`; https://github.com/jctanner/model-relay/releases/tag/2026.12.01.
  Image `ghcr.io/jctanner/model-relay@sha256:c463e35f65b017fd5bd751a633b5b3b3405050053fa0a359ad377d94b7966bf0`;
  the pulled image's revision label is `76036f45…`, version `2026.12.01`.
- VM release dir `/opt/model-relay/releases/2026.12.01`: the 2026.11.15 unit with
  the new digest plus `SHIM_UPSTREAM_TIMEOUT_SECONDS=600`. `current` was switched
  atomically. Health ready, NRestarts=0, admin and `/codex/models` unauthenticated
  401, tailnet HTTPS health and admin UI 200, no token-like log strings. The
  `personal-openai` credential was kept. `build_id` `d55b2818…` matches the
  live-tested local `4969651` build.
- The unpublished-image exception has ended. Rollback: switch `current` to
  `2026.11.15` (revoke OpenAI-type tokens first) or to a `2026.11.30-cc123-*`
  local release. Pruning those local images and directories is left to the
  owner; nothing was pruned automatically.
- Open: CC-127 deploy files (runbook update for the p15 key, the 600s timeout and
  this release) need a PR; the Codex model default (opt-in vs inherit) is jtanner's call.

## Ownership (2026-12-01)

CC-127 is consolidated into this agent, which is now the single owner of
model-relay and the model-relay-ops VM. Inherited open items:
- [ ] Review CC-127's `cc-127-model-relay-ops` branch (m720q, off `main`; fetched
  read-only) and open a second PR after jtanner approves.
- [ ] Anthropic upstream account (jtanner enters credentials) and an authenticated
  `/v1/models` plus small Haiku test. CC-133's planned `dojo-ops` depends on it.
- [ ] Reboot test of release `2026.12.01` on the VM.
- [ ] Tailnet admin-policy check (8443 limited to admins) and an external check that
  there is no public ingress.
- [ ] Codex model default (opt-in with Enable all vs inherit): jtanner's call.
VM conventions: rootless `model-relay` (UID 1001, lingering); preserve
`/var/lib/model-relay/data`; loopback-only ports with tailnet-only Serve; never
flush `inet model_relay_private`; backups out of scope.
