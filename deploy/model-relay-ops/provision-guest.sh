#!/bin/bash
set -euo pipefail

# Runs only inside the new Debian guest through cloud-init.
test "$(hostname -s)" = model-relay-ops
install -d -m 0755 /usr/share/keyrings
curl -fsSL https://pkgs.tailscale.com/stable/debian/trixie.noarmor.gpg -o /usr/share/keyrings/tailscale-archive-keyring.gpg
curl -fsSL https://pkgs.tailscale.com/stable/debian/trixie.tailscale-keyring.list -o /etc/apt/sources.list.d/tailscale.list
apt-get update
DEBIAN_FRONTEND=noninteractive apt-get install -y tailscale
systemctl enable --now qemu-guest-agent tailscaled

id model-relay >/dev/null 2>&1 || useradd --create-home --home-dir /var/lib/model-relay --shell /bin/bash model-relay
chmod 0700 /var/lib/model-relay
install -d -o model-relay -g model-relay -m 0700 /var/lib/model-relay/data /var/lib/model-relay/secrets
install -d -o model-relay -g model-relay -m 0755 /var/lib/model-relay/.config /var/lib/model-relay/.config/containers /var/lib/model-relay/.config/containers/systemd
ln -s /opt/model-relay/releases/2026.11.15 /opt/model-relay/current
ln -s /opt/model-relay/current/model-relay.container /var/lib/model-relay/.config/containers/systemd/model-relay.container
systemctl daemon-reload
systemctl enable --now model-relay-private.service
loginctl enable-linger model-relay
relay_uid=$(id -u model-relay)
systemctl start "user@${relay_uid}.service"
runuser -u model-relay -- env XDG_RUNTIME_DIR="/run/user/${relay_uid}" systemctl --user daemon-reload
runuser -u model-relay -- env XDG_RUNTIME_DIR="/run/user/${relay_uid}" podman pull ghcr.io/jctanner/model-relay@sha256:d20ab116f1e8065f7b170ffb40002a4c7deb1b47dc5fa91fb6b539186374249d
# No credentials, Tailscale auth, Serve configuration, or automatic relay start.
touch /var/lib/model-relay/provisioned
