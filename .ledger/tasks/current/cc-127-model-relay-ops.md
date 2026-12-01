# CC-127: standalone model-relay on m720q

User approved creation on 2026-11-29 and explicitly removed backups from scope.
No NFS changes, backup timer, restore drill, pushes, or client migration.

Workspace: `/home/jtanner/workspace/jctanner.personal/model-relay`.
Origin uses SSH; fetch failed public-key authentication. Work locally.

Approved sizing: Debian 13, 2 vCPU, 4 GiB, 40 GiB NVMe qcow2,
system libvirt, domain `model-relay-ops`, autostart, rootless Podman.
Tailnet-only HTTPS inference 443 and admin 8443; no Funnel.
Human confirmed .21 outside DHCP; created on br0 with static .21.
Human owns Tailscale login, admin key, upstream accounts, and client credentials.

Inventory: 6 host CPUs, 27–28 GiB available RAM, 859 GiB free NVMe;
markovd-ops and hooksink-ops running. Piratebox subsequently observed running
under its new name; do not modify any existing guests.
VM tools were already installed. Sudo authorization was valid during provisioning.
No historical m720q VM build note in local markovd ledger.

Release candidate: 2026.11.15, source a2834fa2b1118d28728384cfdf9d069f57906bdf,
image sha256:d20ab116f1e8065f7b170ffb40002a4c7deb1b47dc5fa91fb6b539186374249d.
Published digest pulled and confirmed in the guest's rootless Podman storage.

Created: UUID be6f7646-7e72-4017-80cf-ec0c1b3c8fc6,
MAC 52:54:00:85:07:1d, disk /var/lib/libvirt/images/model-relay-ops.qcow2.
System libvirt domain running and autostart enabled. Cloud-init completed
without errors; SSH jtanner works. Dedicated nftables table active, including
IPv6 restrictions; stock nftables service disabled. No ruleset flushed.
Rootless Quadlet loaded and included in lingering user's default target.
At initial provisioning, service was gated on an admin key and Tailscale was
logged out. Subsequent setup is recorded below; secret values were never read.

Deployment shell/Python syntax and whitespace checks passed. Debian image
SHA512 matched official HTTPS checksum. LAN connection attempts to
443/8443/8080/8081/8082 refused before application startup; repeat afterward.
Rust toolchain absent; Rust source tests not run for deployment-only changes.
Runbook: deploy/model-relay-ops/RUNBOOK.md.

Initial setup milestones were subsequently completed below.

## Admin setup update

Human explicitly authorized generated admin key instead of manual entry.
Generated privately on guest, master /root/model-relay-admin-api-key root:root
0400, runtime copy model-relay:model-relay 0400. No secret values printed/read.
Human completed Tailscale login: 100.106.108.111. Relay active and healthy
(200); unauthenticated private admin rejected (401). Tailnet-only Serve
configured on 443 and 8443. Guest reboot verification underway.

Guest reboot passed: relay active, Serve routes retained, dedicated firewall
active. HTTPS health via tailnet from m720q returned 200 with --noproxy.
Tailnet admin UI 200; LAN 443/8443/8080/8081/8082 refused.
Remaining: human upstream/client configuration, authenticated model/Haiku test,
tailnet admin policy verification, external public ingress verification.

## Final handoff to CC-123 (2026-12-01)

CC-123 on p15 is now the sole owner of model-relay and model-relay-ops.
No VM access or changes performed during this handoff. No push.
SSH fetch still failed; public HTTPS fetch obtained main at
76036f455c1010451c82a3e48ae3458cf465d4c9. Local branch:
`cc-127-model-relay-ops`. Both CC-127 and CC-123 PLAN entries retained.

Coordinator reports release 2026.12.01 deployed with timeout 600 seconds;
published full digest confirmed from the release record:
sha256:c463e35f65b017fd5bd751a633b5b3b3405050053fa0a359ad377d94b7966bf0.
Runbook records p15 SSH authorization, the ended unpublished-image exception,
retained test-release directories, and rollback requirements. Historical
provisioning files intentionally remain pinned to 2026.11.15.

Open items inherited by CC-123:
- Anthropic upstream setup and authenticated remote /v1/models + claude-haiku-5-5.
- Tailnet administrator policy review for port 8443 and intended client access.
- External no-public-ingress test, including guest public IPv6.
- Reboot verification of the newly published release; previous reboot covered 2026.11.15.
- Confirm intended clients and any Vertex exchange exposure; client migration
  requires separate approval. Port 8082 remains unexposed in the original setup.
- Six retained test-release directories: no pruning without approval.
- Integrate/publish this local handoff commit from p15 when authorized;
  m720q SSH authentication to GitHub remains unavailable.

Local checks: shell syntax, Python AST (including embedded Python), seed renderer
using a synthetic public-key placeholder in a temporary directory, tracked
payload review, and staged whitespace check. No source code changed. Rust
fmt/tests/Clippy unavailable: no host toolchain or preexisting development image.
Backups, NFS, restore drill, and host reboot remain outside scope.
