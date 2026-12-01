# Model Relay session log

## 2026-10-11 — Recorded EnMaaS and upstream model-management plan

User requested the plan under this component checkout. Created
`plans/enmaas-upstream-and-model-management.md` and linked it from the ledger
index. Captured managed personal-token accounts, exact GLM model ID,
medium effort, per-upstream model inventory/API/frontend, model-grant
intersection, existing client interfaces, identified compatibility gaps,
migration behavior and validation criteria. Implementation remains proposed;
no code, provider credentials, deployment or benchmark configuration changed.

## 2026-10-11 — Added granular project/token model policy

Extended the plan following user discussion: upstream enablement sets the
outer bound, projects set a shared allow/block ceiling and token grants/blocks
narrow client access. Blocks win; exact IDs first; explicit inheritance differs
from an empty deny-all allowlist. Added API/editor scope, effective-access
explanations, consistent discovery/inference checks and migration/test criteria.
No implementation or deployment change.

## 2026-10-11: EnMaaS implementation and deployment

Completed managed API-token accounts, per-upstream model inventory, granular
project/token policy and console controls. Live provider and native Claude
Messages/Vertex checks passed; discovered upstream catalog omission of GLM
and Bearer authentication rejection. GLM is registered manually with unknown
limits and forced medium effort. All 32 Rust tests, fmt/clippy, browser fixture
checks and final deployed persistence/policy checks passed. Deployed only
through Breadboard host-rebuild-relay; retained existing OAuth/timeout changes.
See plan/task for build identity, evidence and client fallback metadata caveats.

## 2026-10-11 — Project model routing

Implemented default accounts, exact canonical overrides and explicit-only mode.
Model-aware selection is shared by Messages/Vertex generation, counting and
streaming; catalogs merge routed metadata with existing policy restrictions.
Routing updates retain credential epochs; model-less Vertex exchange follows the
project, while account deletion checks all effective references transactionally.
Admin Projects now show Routing with default/account rows and access previews;
token forms inherit all effective routes.

33 tests, fmt, clippy, JS syntax, production image checks and browser checks passed.
Deployed using Breadboard `make host-rebuild-relay`. Configured `vertex-shim-local`
with GLM → `enmaas-personal`, everything else → `tanner-jc-personal`. Live counts
passed for GLM/Claude across both APIs with a pre-change Vertex bearer; native
Claude GLM succeeded with the existing cluster workload key. No keys rotated;
temporary validation key revoked. Build ID
`55574d2306bb00d6711eace1a71f4257665b3cd675e15fe2ee89ba5aa57dd3c4`.

Evidence: Breadboard `var/run-data/model-relay/project-routing-20261011/`.
See [task](../tasks/done/project-model-routing.md) and
[decision](../decisions/ADR-0002-project-model-routing.md).

## 2026-10-11 — Publish EnMaaS and routing changes

User authorized committing and pushing all component changes to origin/main.
The earlier managed-account timeout commit is also ahead of the remote and belongs
in the push. Runtime credentials, databases, logs, client work and environment
files remain ignored; the private EnMaaS key source stays outside this repository.
An in-memory scan of all tracked/untracked candidate files passed against the
actual private key and common encodings, plus provider credential/private-key
patterns. No secret values were printed. Recheck the exact staged tree and all
outgoing commit objects before pushing. Formatting, JS syntax and diff checks
passed; the existing 33-test and production validation evidence remains applicable
because source files match the verified deployment fingerprint.

## 2026-10-12: Project editor layout

Widened project dialog from 560px to 960px with viewport cap; removed routing label
bottom margins and aligned Remove height/padding with inputs. 33 tests, formatting,
clippy and whitespace pass. Deployed via Breadboard make host-rebuild-relay;
served CSS matches source, desktop/mobile browser checks pass and development
project configuration is unchanged. No project save or paid inference.

## 2026-10-12: Provider model editor layout

Corrected checkbox sizing inherited from generic inputs and widened the model
dialog to 1200px. Four columns group model identity, display name, token limits
and access controls. Explicit field selectors preserve draft values after the
layout change. Desktop/mobile and 30-model browser checks passed, including
draft edits, manual registration and empty overrides. JavaScript syntax, Rust
formatting, all 33 tests, clippy and whitespace checks passed. Deployed through
Breadboard make host-rebuild-relay; all three served assets match source and
both provider inventories are unchanged. No policy save or paid inference.
See [task](../tasks/done/provider-model-editor-layout.md).

## 2026-10-13: Model Relay full-filter telemetry

Implemented and deployed via make host-rebuild-relay. Overview totals are
independent of table pagination; raw snapshots and reporting rollups update
atomically. Fixed measured summary timeouts and increased the bounded event
buffer to preserve synchronized stream bursts. Final stress cases reached actual
32/128/256 streams on one CPU with 100,000 history rows; minute-crossing checks
also passed. 39,680 requests, 2,473 reporting reads, zero dropped requests/events
or storage errors. All 4,859 deployed requests, control state and credential files
were preserved. No paid calls. Evidence: notes/telemetry-aggregates-stress-results.md.

## 2026-11-25: CC-123 OpenAI Codex upstream

jtanner approved paste-back (ADR-0003). Implemented relay-native PKCE Codex
accounts on ChatGPT-plan billing, a `/codex` Responses passthrough and
telemetry. 47 tests and host fmt/clippy pass. A local binary smoke ran a real
Codex CLI 0.167 turn against synthetic OpenAI fixtures. Not deployed; no real
sign-in, tokens or paid calls. See [task](../tasks/current/cc-123-openai-codex-upstream.md).
