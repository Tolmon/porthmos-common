#!/bin/bash
# The vm-host blueprint on a throwaway VM booted from the distribution's cloud image:
#   scripts/vm-host-vm.sh [debian-13|ubuntu-26.04]
# Needs qemu, genisoimage and curl. Without KVM, or without nested KVM, it uses software emulation, slowly.
set -euo pipefail

distro=${1:-debian-13}
case $distro in
    debian-13)
        base=https://cloud.debian.org/images/cloud/trixie/latest
        image=debian-13-genericcloud-amd64.qcow2 sums=SHA512SUMS ;;
    ubuntu-26.04)
        base=https://cloud-images.ubuntu.com/releases/26.04/release
        image=ubuntu-26.04-server-cloudimg-amd64.img sums=SHA256SUMS ;;
    *) echo "unknown distribution: $distro" >&2; exit 2 ;;
esac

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

curl -fsSL --retry 3 -o "$tmp/$image" "$base/$image"
curl -fsSL --retry 3 -o "$tmp/$sums" "$base/$sums"
sum=${sums%SUMS}sum
(cd "$tmp" && "${sum,,}" --check --ignore-missing "$sums")
qemu-img resize -q "$tmp/$image" 16G

ssh-keygen -q -t ed25519 -N '' -f "$tmp/key"
cat >"$tmp/user-data" <<END
#cloud-config
users:
  - name: check
    shell: /bin/bash
    groups: [sudo]
    sudo: ALL=(ALL) NOPASSWD:ALL
    ssh_authorized_keys: ['$(cat "$tmp/key.pub")']
END
echo "instance-id: vm-host" >"$tmp/meta-data"
genisoimage -quiet -output "$tmp/seed.iso" -volid cidata -joliet -rock "$tmp/user-data" "$tmp/meta-data"

port=${VM_SSH_PORT:-2203}
qemu-system-x86_64 -accel kvm -accel tcg -cpu max -smp 2 -m 4096 -display none -serial "file:$tmp/console.log" \
    -drive "file=$tmp/$image,if=virtio" -drive "file=$tmp/seed.iso,if=virtio,format=raw,readonly=on" \
    -nic "user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:$port-:22" &
qemu_pid=$!

options=(-F none -i "$tmp/key" -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes -o ConnectTimeout=5
    -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR)
guest() { ssh "${options[@]}" -p "$port" check@127.0.0.1 "$@"; }
for _ in $(seq 180); do
    guest true 2>/dev/null && break
    kill -0 "$qemu_pid"
    sleep 5
done
# 2 is "finished, with warnings"
guest 'cloud-init status --wait' || [ $? = 2 ]

scp "${options[@]}" -P "$port" "$here/../porthmos-blueprint/blueprints/vm-host.toml" "$here/vm-host-check.sh" \
    check@127.0.0.1:
guest 'sudo ./vm-host-check.sh'
