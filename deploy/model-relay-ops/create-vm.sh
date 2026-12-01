#!/bin/bash
set -euo pipefail

# Run as jtanner, after explicit network selection. Never overwrite a VM/disk.
network_choice=${1:?Usage: create-vm.sh nat|br0-static}
case "$network_choice" in
    nat) network_arg=network=default,model=virtio ;;
    br0-static) network_arg=bridge=br0,model=virtio ;;
    *) exit 2 ;;
esac
repo=$(cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$repo"
state="$repo/.state/cc-127"
disk=/var/lib/libvirt/images/model-relay-ops.qcow2
seed=/var/lib/libvirt/images/model-relay-ops-seed.iso
sudo -n true
domains=$(sudo -n virsh -c qemu:///system list --all --name)
if printf '%s\n' "$domains" | rg -qx model-relay-ops; then
    echo 'model-relay-ops already exists; refusing to overwrite' >&2
    exit 1
fi
sudo -n test ! -e "$disk"
sudo -n test ! -e "$seed"
python3 - <<'PY'
import hashlib
from pathlib import Path
state = Path('.state/cc-127')
disk = state / 'debian-13-generic-amd64.qcow2'
expected = next(line.split()[0] for line in (state/'SHA512SUMS').read_text().splitlines() if line.split()[-1] == disk.name)
assert hashlib.file_digest(disk.open('rb'), 'sha512').hexdigest() == expected, 'Image checksum mismatch'
PY
python3 deploy/model-relay-ops/prepare-seed.py --network "$network_choice" --ssh-public-key /home/jtanner/.ssh/id_ed25519.pub
xorriso -as mkisofs -output "$state/model-relay-ops-seed.iso" -volid cidata -joliet -rock "$state/seed"
sudo -n qemu-img convert -f qcow2 -O qcow2 "$state/debian-13-generic-amd64.qcow2" "$disk"
sudo -n qemu-img resize "$disk" 40G
sudo -n install -m 0644 "$state/model-relay-ops-seed.iso" "$seed"
sudo -n restorecon "$disk" "$seed"
sudo -n virt-install --connect qemu:///system --name model-relay-ops \
    --memory 4096 --vcpus 2 --osinfo debian13 --import \
    --disk "path=$disk,format=qcow2,bus=virtio" \
    --disk "path=$seed,device=cdrom" \
    --network "$network_arg" --graphics none \
    --channel unix,target_type=virtio,name=org.qemu.guest_agent.0 \
    --autostart --noautoconsole
sudo -n virsh -c qemu:///system dominfo model-relay-ops
