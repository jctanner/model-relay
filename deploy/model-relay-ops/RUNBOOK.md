# model-relay-ops on m720q

## Inventory

- System libvirt domain: `model-relay-ops`, autostart enabled, Cockpit-visible.
- UUID: `be6f7646-7e72-4017-80cf-ec0c1b3c8fc6`.
- MAC: `52:54:00:85:07:1d`; bridge `br0`; LAN `192.168.1.21/24`.
- Gateway/DNS: `192.168.1.1`; human confirmed address outside DHCP.
- Debian 13; 2 vCPU, 4 GiB RAM, 40 GiB disk.
- NVMe image: `/var/lib/libvirt/images/model-relay-ops.qcow2`.
- NoCloud seed: `/var/lib/libvirt/images/model-relay-ops-seed.iso`.
- Tailscale: `model-relay-ops.tailcb82af.ts.net`, `100.106.108.111`; human login completed.
- Current release (CC-123 coordinator report, 2026-12-01): `2026.12.01`,
  source `76036f455c1010451c82a3e48ae3458cf465d4c9`.
- Published image: `ghcr.io/jctanner/model-relay@sha256:c463e35f65b017fd5bd751a633b5b3b3405050053fa0a359ad377d94b7966bf0`.
  Full digest confirmed from the GitHub release record; no VM inspection during handoff.
- Deployment ownership: CC-123 on p15 is the sole owner going forward.

## State and services

Single rootless Podman replica under the `model-relay` user (UID 1001), with
container UID 1000 mapped to that user. User lingering enables startup at boot.
Quadlet source links to `/opt/model-relay/current/model-relay.container`.
`current` now links to `/opt/model-relay/releases/2026.12.01`, per CC-123.
The active unit includes `SHIM_UPSTREAM_TIMEOUT_SECONDS=600`.
The scripts and Quadlet committed alongside this runbook preserve the original
`2026.11.15` provisioning recipe, not the current release configuration. Do not
apply that historical unit over the live deployment. The original image was
`ghcr.io/jctanner/model-relay@sha256:d20ab116f1e8065f7b170ffb40002a4c7deb1b47dc5fa91fb6b539186374249d`.
The container root filesystem is read-only and `/tmp` is ephemeral.

All relay database and managed OAuth state persists in
`/var/lib/model-relay/data`, mounted at `/data`. The admin credential is outside
the release in `/var/lib/model-relay/secrets/admin-api-key`. Never inspect,
print, copy into chat, or commit credentials or live data.

Guest service commands:

```sh
sudo -iu model-relay env XDG_RUNTIME_DIR=/run/user/1001 systemctl --user status model-relay
sudo -iu model-relay env XDG_RUNTIME_DIR=/run/user/1001 systemctl --user restart model-relay
```

No backups, backup timer, NFS export, or restore drill: explicitly excluded by
the human on 2026-11-29. Preserve `/data` during maintenance.

## Human setup

Initial Tailscale/admin setup is already complete; the following commands are
for initial provisioning only. The VM also trusts the p15 SSH key identified
as `jtanner@p15-20261117`, installed with jtanner's authorization. CC-123 verified
the VM host key against m720q's trusted key and confirmed passwordless sudo.
No private SSH key material is stored in this repository.

Run in your own terminal, not an agent transcript:

```sh
ssh -t jtanner@192.168.1.21
sudo tailscale up --hostname=model-relay-ops
sudo /usr/local/sbin/model-relay-set-admin-key
```

Complete the browser Tailscale login yourself. The helper generates a random admin key without printing it, saves a root-only
master at `/root/model-relay-admin-api-key` (root:root, 0400), and a runtime
copy at `/var/lib/model-relay/secrets/admin-api-key` (model-relay, 0400).
It refuses to overwrite existing keys and starts the relay. Generation was
authorized by the human; the agent does not read the generated value.

The human connects upstream accounts and creates project/client credentials
in the admin UI. Fresh deployments use mock until an upstream is explicitly
assigned. CC-123 subsequently implemented and live-tested ChatGPT/Codex
sign-in and a real Codex turn; see its task for the paste-back sign-in flow.
Anthropic configuration and the Haiku test remain open for CC-123.

## HTTPS and isolation

Applied tailnet-only Serve configuration:

```sh
sudo tailscale serve --bg --yes --https=443 http://127.0.0.1:8080
sudo tailscale serve --bg --yes --https=8443 http://127.0.0.1:8081
sudo tailscale serve status
```

Inference: `https://model-relay-ops.tailcb82af.ts.net`.
Admin: `https://model-relay-ops.tailcb82af.ts.net:8443/admin/`.
The private API requires the separate admin bearer key; the UI shell itself
does not. Restrict tailnet policy for port 8443 to the administrator identities;
client access to 443 should be limited to the intended clients. Tailnet policy
has not yet been verified. No Funnel or router forwarding is configured.

Guest nftables table `inet model_relay_private` is installed by
`model-relay-private.service`, loading `/etc/model-relay/private.nft` at boot.
It refuses non-loopback 8080–8082 and non-Tailscale 443/8443 for IPv4/IPv6.
SSH is permitted from the IPv4 LAN and Tailscale, not the guest's public IPv6.
Never flush nftables or iptables. The stock nftables service is disabled;
the dedicated unit preserves other tables. Port 8082 is unexposed: optional
Vertex token exchange requires a separately designed restricted HTTPS route.

## Upgrades

Select a published digest and verify it before making a new release directory.
Pull as the service user. Stop the single replica, switch `current`, reload
the user manager, and start. Check health, authentication, model discovery and
one cheap inference before declaring success. Never run simultaneous replicas
against the same SQLite state, delete state, or automatically prune images.
Retain the preceding release. An image rollback is safe only if the older
binary is compatible with the current database schema; there is no backup
available for a destructive schema rollback under this deployment's scope.

## CC-123 deployment transition and rollback

With jtanner's approval, CC-123 built an unpublished Codex test image on p15,
streamed it into the VM's Podman storage, installed a release directory, and
switched `current`, restarting only the relay. This was a deliberate temporary
exception to digest-pinned published releases. `/data` was preserved, and the
unit gained `SHIM_UPSTREAM_TIMEOUT_SECONDS=600`.

The exception ended with published release `2026.12.01` and the digest above.
Six `2026.11.30-cc123-*` release directories remain on the VM, per the
coordinator. They have not been pruned; removal requires human approval.

Before rolling back to `2026.11.15`, revoke OpenAI-type client tokens and remove
Codex accounts through the supported administration flow. The older version
does not understand the new restrictions; an image switch alone is insufficient.
Coordinate these account changes with jtanner and CC-123. Then stop the relay,
point `current` back to `/opt/model-relay/releases/2026.11.15`, reload the user
manager, and start. Preserve `/data` and check schema compatibility first.
No rollback or VM mutation was performed for this handoff.

## Verification status

- Debian image matched the official HTTPS SHA512SUMS.
- Cloud-init completed without errors; guest has about 36 GiB free.
- Published relay digest pulled and verified locally in Podman.
- Quadlet generated and included in the lingering user's default target.
- Firewall syntax check passed; 443, 8443, 8080, 8081, 8082 refused from m720q
  over LAN before and after the original release and Serve started.
- Human Tailscale login completed; admin key generated locally with explicit
  user authorization and never displayed. Relay active; health HTTP 200,
  unauthenticated private admin API HTTP 401. Serve configured on 443/8443.
- Pending for CC-123: Anthropic upstream setup, authenticated `/v1/models` and
  Haiku test, tailnet admin-policy check, external no-public-ingress test, and
  reboot verification of `2026.12.01`.
- Original `2026.11.15` guest reboot passed: relay, Tailscale Serve, and firewall recovered. Verified
  HTTPS health from m720q over Tailscale (200) with certificate verification.
  Tailnet admin UI returned 200; LAN ports remained refused. Use curl
  `--noproxy "*"` when the client environment has an HTTP proxy configured.
- Host reboot is not part of verification; it would disrupt existing guests.
- No source code changed. Deployment shell/Python syntax and whitespace
  checks passed. Rust fmt/tests/Clippy were not run: the host has no Rust
  toolchain and no existing `localhost/vertex-shim-dev:1.90` test image.
  This handoff changes only deployment files and documentation.

Remote test must include authenticated `/v1/models` and a small
`claude-haiku-5-5` request. For non-Claude-Code clients the first system block
must be exactly `You are Claude Code, Anthropic's official CLI for Claude.`
The human supplies client credentials locally; do not print them. Existing
breadboard/w530 clients remain unchanged until separately approved.
