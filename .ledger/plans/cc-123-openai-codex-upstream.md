# CC-123: OpenAI/Codex (ChatGPT plan) upstream

## Status

Phase 1 (investigation) complete 2026-11-25. jtanner approved the paste-back
design the same day ([ADR-0003](../decisions/ADR-0003-codex-chatgpt-upstream.md)
accepted). Phase 2 is implemented and validated against synthetic fixtures. The
Breadboard deployment and a live sign-in/Codex turn await jtanner. Task: [cc-123](../tasks/current/cc-123-openai-codex-upstream.md).

## Source findings (openai/codex `06f334aa`, 2026-11-25, `codex-rs/`)

Browser login, `login/src/server.rs` and `login/src/oauth/authorization.rs`:

- Issuer `https://auth.openai.com`; authorize `{issuer}/oauth/authorize`; token
  `{issuer}/oauth/token`. Public client `app_EMoamEEZ73f0CkXaXp7hrann`
  (`auth/manager.rs`, override env `CODEX_APP_SERVER_LOGIN_CLIENT_ID`).
- Authorize query: `response_type=code`, `client_id`, `redirect_uri`,
  `code_challenge` (S256), `state` (32 random bytes, base64url), `scope=openid
  profile email offline_access api.connectors.read api.connectors.invoke`,
  `id_token_add_organizations=true`, `codex_cli_simplified_flow=true`,
  `originator=<codex originator>`, optional `allowed_workspace_id=<ids,>`.
- `redirect_uri = http://127.0.0.1:{port}/auth/callback`; default port 1455,
  fallback 1457 ("keep in sync with the Codex CLI Hydra redirect URI allow-list").
- Callback state may carry a `LIFE_SCIENCES_OAUTH_STATE_SUFFIX`; Codex strips it.
- Code exchange: form-encoded `authorization_code` grant with `code_verifier`
  and the same `redirect_uri`. Response: `id_token`, `access_token`, `refresh_token`.
  Never retried after a possible send (the code may already be consumed).
- `ensure_workspace_allowed`: compares the id_token's
  `https://api.openai.com/auth.chatgpt_account_id` to the forced workspace list.
- **`obtain_api_key`**: an RFC 8693 token exchange of the id_token for
  `requested_token=openai-api-key`, stored as `openai_api_key`. Only the browser
  flow does this. The relay must never request it.
- Refresh (`auth/manager.rs`): **JSON** body `{grant_type: refresh_token,
  client_id, refresh_token}` to `{issuer}/oauth/token`, 45s timeout. Response can
  rotate `id_token`, `access_token` and `refresh_token`. Permanent failures:
  401, `invalid_grant`, `refresh_token_expired|reused|invalidated`. Refresh tokens
  rotate with reuse detection, so one owner per account is mandatory. The CLI
  refreshes proactively every 8 days and on 401.
- id_token claims: `email` (or `https://api.openai.com/profile.email`);
  `https://api.openai.com/auth` contains `chatgpt_plan_type`, `chatgpt_user_id`,
  `chatgpt_account_id` and `chatgpt_account_is_fedramp`.

Device code, `login/src/device_code_auth.rs`: `POST
{issuer}/api/accounts/deviceauth/usercode`, the user enters the code at
`{issuer}/codex/device`, the CLI polls `/deviceauth/token` for a code plus a
server-issued PKCE pair, then exchanges with
`redirect_uri={issuer}/deviceauth/callback`. **It persists `api_key: None`**
with `auth_mode: Chatgpt`: it mints *no* API key. Both flows yield the same
ChatGPT tokens. Billing follows the credential used, not the login flow. Device
code stays the last-resort fallback as requested, but it is not an API-billing path.

Model calls with ChatGPT auth (`model-provider-info`, `model-provider/src/auth.rs`,
`codex-api`):

- Base URL `https://chatgpt.com/backend-api/codex` (vs `https://api.openai.com/v1`
  for API-key mode). Inference: `POST {base}/responses` (Responses API, SSE).
  Catalog: `GET {base}/models?client_version=<ver>` (Codex catalog format, not
  public `/v1/models`).
- Headers: `Authorization: Bearer <access_token>`, `chatgpt-account-id:
  <account_id>`, `X-OpenAI-Fedramp: true` for FedRAMP accounts, `originator`,
  `User-Agent`, `session-id`/`thread-id`, `x-client-request-id`, optional
  `x-openai-subagent`.
- Plan usage is reported in `x-codex-primary-*`/`x-codex-secondary-*` and
  `x-codex-credits-*` response headers. Token usage is in `response.completed.usage`.
- A custom Codex provider (`model_providers.<id>`: `base_url`, `env_key`,
  `wire_api = "responses"`) sends `{base_url}/responses` and `{base_url}/models`
  with `Authorization: Bearer $env_key`. That is the client-facing hook.

## Empirical redirect_uri results (2026-11-25)

Unauthenticated `GET /oauth/authorize` probes, with throwaway PKCE (verifier
discarded) and without following redirects. No sign-in was attempted.
Accepted requests return `302 → /log-in`. Rejected requests return `400
invalid_authorize_request` before any login page.

| redirect_uri | Result |
| --- | --- |
| `http://127.0.0.1:1455/auth/callback` | accepted |
| `http://127.0.0.1:1457/auth/callback` | accepted |
| `http://127.0.0.1:1456/auth/callback`, `:8081`, `:65000` | accepted |
| `http://localhost:1455/auth/callback` | accepted |
| `http://localhost:8081/auth/callback` | **rejected** |
| `http://127.0.0.1:1455/relay/callback` (other path) | **rejected** |
| `http://127.0.0.1/auth/callback`, `http://localhost/auth/callback` (no port) | **rejected** |
| `http://[::1]:1455/auth/callback` | **rejected** |
| `https://relay.local/auth/callback` (non-loopback) | **rejected** |
| bogus `client_id` with valid redirect | **rejected** (control) |

Interpretation: `127.0.0.1` + `/auth/callback` gets RFC 8252 loopback port
variation. `localhost` matches only the exact registered `:1455` URI. Path, host
and scheme are fixed. A non-loopback (relay-hosted) callback is impossible with
this client ID, so the browser must always land on a loopback URL.

Open question, needed only for an auto-capture listener on a non-1455 port:
whether the post-login redirect honours an arbitrary 127.0.0.1 port. That needs
one real sign-in by jtanner. The recommended paste-back design does not depend on it.

## Recommended design: relay-native PKCE with paste-back

1. The console's **Connect** button calls `POST /upstream-accounts/{id}/login`.
   For `provider: openai-codex`, the relay generates the PKCE verifier and state
   itself and returns the authorize URL with
   `redirect_uri=http://127.0.0.1:1455/auth/callback`. No subprocess is launched.
2. jtanner opens it, signs in, and lands on the unreachable
   `127.0.0.1:1455/auth/callback?code=…&state=…` page. They copy the full URL
   from the address bar.
3. The console's existing secret code field accepts the full URL, a bare query
   string or `code#state`, then `POST …/login/{flow}/code`. The relay parses it,
   strips the known state suffix, compares state in constant time, refuses
   `error=` callbacks with a safe code, and exchanges the code exactly once.
4. The relay decodes the id_token's claims (identity only, no signature trust
   needed for routing). It enforces an optional per-account
   `allowed_workspace_ids` check, as Codex's `ensure_workspace_allowed` does, and
   stores `{id_token, access_token, refresh_token, account_id, last_refresh}`
   atomically at 0600. **The API-key token exchange is never called.**
5. The account record shows email, plan type, `chatgpt_account_id`, workspace,
   FedRAMP flag, expiry and **billing: ChatGPT plan (Codex usage limits)**. The
   billing mode is a fixed field on the account record, and there is no field that
   can hold an API key.

Why not alternatives:

- *Run `codex login` as a subprocess* (mirroring the Claude helper) and replay
  the pasted URL into its listener: it would mint and write `openai_api_key` to
  disk, needs ports 1455/1457 inside the relay (two concurrent flows at most),
  and adds a pinned binary. Native PKCE is about 150 lines and avoids all three.
- *Relay listener on host 127.0.0.1:1455/1457*: works only when browser and relay
  share a network namespace and the port is free. Codex CLI on the same host
  competes for 1455. It could be a later optional convenience (`SHIM_CODEX_CALLBACK_LISTEN`).
- *Bookmarklet/extension/local forwarder*: these move a secret through extra
  software for a copy-paste saving. Not worth it now.
- *Device code*: documented fallback (`POST …/login?method=device`) only if
  paste-back is blocked, for example by future redirect_uri tightening.

## Upstream forwarding and client interface

- New `Backend::OpenAiCodex` with a relay-owned token cache and the same
  single-flight refresh, one-owner file lock, backoff and `needs_login` states
  as Anthropic accounts. Refresh uses the JSON grant, saves rotated refresh tokens
  before use, and never retries a refresh request whose outcome is unknown.
- **Client surface: passthrough, Codex clients only.** Mount `/codex/responses`
  and `/codex/models` on the client listener. Codex config:
  `model_providers.relay = { base_url = "http://relay.local:8080/codex", env_key =
  "MODEL_RELAY_TOKEN", wire_api = "responses" }`. The relay authenticates the
  relay token and project, applies ADR-0002 routing and grants on the request's
  `model`, strips client auth and identity headers, sets upstream
  `Authorization`/`chatgpt-account-id` (and the FedRAMP header when the claim
  says so), passes through `session-id`, `thread-id`, `x-client-request-id`,
  `originator` and `User-Agent`, and streams SSE unchanged.
- Out of scope initially: Anthropic Messages → Responses translation (clients
  other than Codex would move this from personal Codex use toward a general
  gateway), the Realtime and WebSocket transports, files and connectors endpoints.
- Models: policy inventory is fetched from `/codex/models` (Codex catalog) with
  manual entries as a fallback. ADR-0002 overrides route `gpt-*` models to the
  Codex account. `/codex/models` returns the policy-filtered catalog.
- Implementation note: the Codex surface lives on the client listener as
  `/codex/responses` and `/codex/models`, so it does not collide with the
  Anthropic-format `/v1/models`. Codex only fetches a custom provider's catalog
  over HTTPS or with `model_catalog_url`; otherwise it uses its bundled metadata.
- Telemetry: parse `response.completed.usage` (`input_tokens`,
  `input_tokens_details.cached_tokens`, `output_tokens`,
  `output_tokens_details.reasoning_tokens`) into existing columns, and record the
  `x-codex-*` rate-limit headers on the account status, shown in the console.

## Terms-of-service flags

- The Codex client ID belongs to OpenAI's first-party CLI, and
  `chatgpt.com/backend-api/codex` is not a public API contract. Like the existing
  Claude subscription integration, this is experimental and can break or be
  disallowed without notice.
- **Credential sharing risk:** ChatGPT plans are per-user. Routing several people's
  relay tokens to one ChatGPT account would look like account sharing. Scope:
  jtanner's own clients only. The console shows a warning when an OpenAI account
  is routed from more than one project.
- Passthrough keeps requests shaped as Codex makes them. Translation for
  arbitrary clients is the riskier step and is deferred.

## Phase 2 tests

Synthetic fixture: a local issuer (authorize/token/refresh with rotation and
reuse errors) plus a `backend-api/codex` stub (SSE responses with usage, models,
rate-limit headers). Cases: state mismatch, provider error callback, replay,
workspace restriction, no API-key exchange ever requested, concurrent refresh
single-flight, header isolation, routing denial and telemetry. Then a live
Codex CLI turn through `relay.local` with jtanner's account, deployed via Breadboard.
