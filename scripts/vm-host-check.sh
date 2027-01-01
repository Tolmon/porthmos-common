#!/bin/bash
# The vm-host blueprint against the machine itself, with ufw on: apply, boot a guest from the image on the
# default network, upgrade-like reinstall, revert. Installs and removes libvirt: for a throwaway machine only
# (see vm-host-vm.sh).
#   sudo ./vm-host-check.sh [vm-host.toml]
set -euo pipefail

toml=$(readlink -f "${1:-vm-host.toml}")
fail() { echo "FAILED: $*" >&2; exit 1; }
steps=$(python3 -c 'import sys, tomllib; print(len(tomllib.load(open(sys.argv[1], "rb"))["steps"]))' "$toml")
step() { python3 -c 'import sys, tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["steps"][int(sys.argv[2])][sys.argv[3]])' "$toml" "$1" "$2"; }
run() { sh -c "$(step "$1" "$2")"; }
changed=()
apply() {
    for ((i = 0; i < steps; i++)); do
        run "$i" check && continue
        echo "-- apply $(step "$i" id)"
        run "$i" action || fail "action of $(step "$i" id)"
        run "$i" verify || fail "verify of $(step "$i" id)"
        run "$i" check || fail "check after $(step "$i" id)"
        changed=("$i" "${changed[@]}")
    done
}
members() { getent group libvirt | cut -d: -f4; }

. /etc/os-release
export DEBIAN_FRONTEND=noninteractive
{ apt-get update -q && apt-get install -yq ufw genisoimage; } >/dev/null
ufw allow 22/tcp >/dev/null
ufw --force enable >/dev/null
id -nG check | grep -qw sudo || fail "the test user is not a sudo user"
before=$(dpkg-query -W -f='${db:Status-Status} ${Package}\n' | grep '^installed ' | sort)

echo "== $PRETTY_NAME: apply"
apply
[ -z "$(members)" ] || fail "libvirt group has members: $(members)"
[ -z "$(vgs --noheadings 2>/dev/null || true)" ] || fail "there is a volume group"

echo "== a second run changes nothing"
for ((i = 0; i < steps; i++)); do run "$i" check || fail "$(step "$i" id) is not satisfied"; done

echo "== the image is never replaced, and reverting keeps it for the disks made from it"
image=$(echo /var/lib/porthmos-images/debian-13*.raw)
qemu-img create -q -f qcow2 -b "$image" -F raw /var/lib/libvirt/images/overlay.qcow2
cp --sparse=always "$image" /var/lib/libvirt/images/pinned.raw
# As a machine booted straight from the file would.
printf 'written' | dd of="$image" conv=notrunc status=none
! run $((steps - 1)) action 2>/dev/null || fail "the image step replaced a changed image"
[ "$(head -c 7 "$image")" = written ] || fail "a changed image was overwritten"
cp --sparse=always /var/lib/libvirt/images/pinned.raw "$image"
rm /var/lib/libvirt/images/pinned.raw
run $((steps - 1)) reverse || fail "reverse of the image step"
[ -f "$image" ] || fail "reverting removed the image under a disk made from it"
qemu-img info --backing-chain /var/lib/libvirt/images/overlay.qcow2 >/dev/null || fail "the disk lost its image"
! run $((steps - 1)) check || fail "the image step is still satisfied after its reverse"
inode=$(stat -c %i "$image")
run $((steps - 1)) action && run $((steps - 1)) check || fail "the kept image is not taken again"
[ "$(stat -c %i "$image")" = "$inode" ] || fail "the kept image was replaced"
rm /var/lib/libvirt/images/overlay.qcow2

echo "== a guest boots from the image and gets an address on the default network"
cp --sparse=always "$image" /var/lib/libvirt/images/check.raw
# The image sets up its network only when cloud-init finds a seed: an ISO labelled cidata.
seed=$(mktemp -d)
printf '#cloud-config\n' >"$seed/user-data"
echo "instance-id: check" >"$seed/meta-data"
genisoimage -quiet -output /var/lib/libvirt/images/check.iso -volid cidata -joliet -rock "$seed/user-data" "$seed/meta-data"
rm -rf "$seed"
type=qemu cpu=
[ ! -e /dev/kvm ] || type=kvm cpu="<cpu mode='host-passthrough'/>"
machine=q35 firmware= acpi='<features><acpi/><apic/></features>'
[ "$(uname -m)" = x86_64 ] || machine=virt firmware=" firmware='efi'" acpi='<features><acpi/></features>'
virsh -q define /dev/stdin <<END
<domain type='$type'><name>check</name><memory unit='MiB'>768</memory><vcpu>1</vcpu>
<os$firmware><type machine='$machine'>hvm</type></os>$acpi$cpu
<devices>
<disk type='file' device='disk'><driver name='qemu' type='raw'/><source file='/var/lib/libvirt/images/check.raw'/><target dev='vda' bus='virtio'/></disk>
<disk type='file' device='disk'><driver name='qemu' type='raw'/><source file='/var/lib/libvirt/images/check.iso'/><target dev='vdb' bus='virtio'/><readonly/></disk>
<interface type='network'><source network='default'/><model type='virtio'/></interface>
<serial type='pty'><log file='/var/log/libvirt/qemu/check-serial.log'/></serial>
<!-- Debian's cloud image reboots in a loop without a video device. -->
<video><model type='virtio'/></video><rng model='virtio'><backend model='random'>/dev/urandom</backend></rng>
</devices></domain>
END
virsh -q start check
ip=
for _ in $(seq 180); do
    ip=$(virsh -q net-dhcp-leases default | awk '{print $5; exit}')
    [ -n "$ip" ] && break
    sleep 5
done
[ -n "$ip" ] || { ufw status verbose; nft list ruleset | head -80; tail -n 30 /var/log/libvirt/qemu/check-serial.log; fail "the guest got no address"; }
echo "guest address $ip ($type)"
for ((i = steps - 2; i >= 1; i--)); do
    ! run "$i" reverse 2>/dev/null || fail "$(step "$i" id) reverted under a running machine"
done
virsh -q destroy check
virsh -q undefine check --nvram 2>/dev/null || virsh -q undefine check
rm /var/lib/libvirt/images/check.raw /var/lib/libvirt/images/check.iso

echo "== installing the packages again, as an upgrade does, adds nobody"
apt-get install -y --reinstall libvirt-daemon-driver-qemu libvirt-daemon-system >/dev/null
[ -z "$(members)" ] || fail "libvirt group has members after a reinstall: $(members)"

echo "== revert"
# As the engine does: only what apply changed, last first. Ubuntu's package starts the network itself.
for i in "${changed[@]}"; do
    run "$i" reverse || fail "reverse of $(step "$i" id)"
    ! run "$i" check || fail "$(step "$i" id) is still satisfied after its reverse"
done
after=$(dpkg-query -W -f='${db:Status-Status} ${Package}\n' | grep '^installed ' | sort)
[ "$before" = "$after" ] || { diff <(echo "$before") <(echo "$after") || true; fail "the installed packages differ"; }
! ip link show virbr0 >/dev/null 2>&1 || fail "virbr0 is still there"
[ -f "$image" ] || fail "reverting removed the image"
echo "all vm-host checks passed"
