#!/usr/bin/env python3
"""Prepare nonsecret cloud-init inputs; never create or start a VM."""
import argparse
import json
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--network", choices=("nat", "br0-static"), required=True)
parser.add_argument("--ssh-public-key", type=Path, required=True)
args = parser.parse_args()
source = Path(__file__).resolve().parent
out = source.parents[1] / ".state" / "cc-127" / "seed"
out.mkdir(parents=True, exist_ok=True)
public_key = args.ssh_public_key.read_text().strip()
if not public_key.startswith(("ssh-ed25519 ", "ssh-rsa ", "ecdsa-sha2-")):
    raise SystemExit("Expected an SSH public key")

files = []
for local, remote, mode in (
    ("model-relay.container", "/opt/model-relay/releases/2026.11.15/model-relay.container", "0644"),
    ("private.nft", "/etc/model-relay/private.nft", "0644"),
    ("model-relay-private.service", "/etc/systemd/system/model-relay-private.service", "0644"),
    ("provision-guest.sh", "/usr/local/sbin/provision-model-relay", "0755"),
    ("set-admin-key.sh", "/usr/local/sbin/model-relay-set-admin-key", "0755"),
):
    files.append({"path": remote, "permissions": mode, "content": (source / local).read_text()})
for name, content in (("keys.json", '{"keys": []}\n'), ("models.json", '{}\n')):
    files.append({"path": f"/opt/model-relay/releases/2026.11.15/config/{name}", "permissions": "0644", "content": content})

config = {
    "hostname": "model-relay-ops",
    "manage_etc_hosts": True,
    "ssh_pwauth": False,
    "disable_root": True,
    "users": [{"name": "jtanner", "groups": ["sudo"], "shell": "/bin/bash", "lock_passwd": True,
               "sudo": ["ALL=(ALL) NOPASSWD:ALL"], "ssh_authorized_keys": [public_key]}],
    "package_update": True,
    "packages": ["qemu-guest-agent", "podman", "uidmap", "slirp4netns", "fuse-overlayfs", "dbus-user-session", "nftables", "curl", "ca-certificates"],
    "write_files": files,
    "runcmd": [["/usr/local/sbin/provision-model-relay"]],
}
(out / "user-data").write_text("#cloud-config\n" + json.dumps(config, indent=2) + "\n")
(out / "meta-data").write_text(json.dumps({"instance-id": "model-relay-ops-20261129", "local-hostname": "model-relay-ops"}) + "\n")
nic = {"match": {"name": "en*"}, "dhcp4": True, "dhcp6": False}
if args.network == "br0-static":
    nic = {"match": {"name": "en*"}, "dhcp4": False, "dhcp6": False,
           "addresses": ["192.168.1.21/24"], "routes": [{"to": "0.0.0.0/0", "via": "192.168.1.1"}],
           "nameservers": {"addresses": ["192.168.1.1"]}}
(out / "network-config").write_text(json.dumps({"version": 2, "ethernets": {"primary": nic}}, indent=2) + "\n")
print(out)
