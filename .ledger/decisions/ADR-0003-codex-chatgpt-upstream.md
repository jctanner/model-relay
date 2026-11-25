# ADR-0003: Codex ChatGPT-plan upstream via relay-native PKCE paste-back

## Status

Accepted by jtanner, 2026-11-25 (paste-back method).

## Context

auth.openai.com only accepts loopback `http://127.0.0.1:{any port}/auth/callback`
(and the exact `http://localhost:1455/auth/callback`) for the Codex client, so the
relay cannot host its own callback. The Codex browser flow also mints an
API-billed `openai_api_key` by token exchange. The existing Anthropic accounts
delegate login to a pinned native CLI subprocess.

## Decision

OpenAI/Codex accounts use a relay-implemented authorization-code + PKCE flow with
`redirect_uri=http://127.0.0.1:1455/auth/callback`. The user pastes the resulting
callback URL into the console. The relay validates state and exchanges the code
once. It never performs the API-key token exchange and has no storage for an API
key. Accounts are fixed to billing mode `chatgpt_plan`, forward only to
`https://chatgpt.com/backend-api/codex`, and the relay alone owns refresh.
Device-code login is a documented fallback only.

Codex clients reach the account through a passthrough `/codex/responses` and
`/codex/models` surface with ADR-0002 routing and grants. There is no translation
from other client protocols.

## Consequences

No helper binary, no API-key credential, and unlimited concurrent flows. The relay
now depends on Codex's undocumented OAuth parameters and backend, so it tracks the
upstream source on breakage. Intended for the account owner's own clients only:
cross-user routing would be ChatGPT credential sharing.
