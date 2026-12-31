#!/bin/bash
# The node blueprint's update and rollback on a throwaway Debian 13 VM, with the latest released package:
#   scripts/node-update-vm.sh
# That package is published as 0.1.0 of a local release tree signed by a key made here, and two 0.2.0 are made
# from it: one with a module that does not start, whose install also writes to the database, and a good one.
# Needs KVM, qemu, genisoimage, curl and openssl.
set -euo pipefail

here=$(dirname "$(readlink -f "$0")")
tmp=$(mktemp -d)
qemu_pid=

cleanup() {
    status=$?
    [ "$status" = 0 ] || tail -n 30 "$tmp/console.log" >&2 || true
    [ -z "$qemu_pid" ] || kill "$qemu_pid" 2>/dev/null || true
    rm -rf "$tmp"
}
trap cleanup EXIT

base=https://cloud.debian.org/images/cloud/trixie/latest
image=debian-13-genericcloud-amd64.qcow2
curl -fsSL --retry 3 -o "$tmp/$image" "$base/$image"
curl -fsSL --retry 3 -o "$tmp/SHA512SUMS" "$base/SHA512SUMS"
(cd "$tmp" && sha512sum --check --ignore-missing SHA512SUMS)
qemu-img resize -q "$tmp/$image" 8G
curl -fsSL --retry 3 -o "$tmp/node.deb" https://github.com/Tolmon/porthmos-node/releases/latest/download/porthmos-node_amd64.deb

ssh-keygen -q -t ed25519 -N '' -f "$tmp/key"
cat >"$tmp/user-data" <<END
#cloud-config
users:
  - name: check
    shell: /bin/bash
    sudo: ALL=(ALL) NOPASSWD:ALL
    ssh_authorized_keys: ['$(cat "$tmp/key.pub")']
END
echo "instance-id: node-update" >"$tmp/meta-data"
genisoimage -quiet -output "$tmp/seed.iso" -volid cidata -joliet -rock "$tmp/user-data" "$tmp/meta-data"

port=${VM_SSH_PORT:-2201}
qemu-system-x86_64 -enable-kvm -cpu host -smp 2 -m 2048 -display none -serial "file:$tmp/console.log" \
    -drive "file=$tmp/$image,if=virtio" -drive "file=$tmp/seed.iso,if=virtio,format=raw,readonly=on" \
    -nic "user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:$port-:22" &
qemu_pid=$!

options=(-F none -i "$tmp/key" -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes -o ConnectTimeout=5
    -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR)
guest() { ssh "${options[@]}" -p "$port" check@127.0.0.1 "$@"; }
for _ in $(seq 60); do
    guest true 2>/dev/null && break
    kill -0 "$qemu_pid"
    sleep 5
done
# 2 is "finished, with warnings"
guest 'cloud-init status --wait' || [ $? = 2 ]

scp "${options[@]}" -P "$port" "$tmp/node.deb" "$here/../porthmos-blueprint/blueprints/node.toml" \
    "$here/node-update-check.sh" check@127.0.0.1:
guest 'sudo ./node-update-check.sh'
