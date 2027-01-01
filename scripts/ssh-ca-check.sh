#!/bin/bash
# Revocation with the ssh-ca blueprint against the machine's own sshd. Changes sshd and root's authorized_keys:
# for a throwaway machine only (see ssh-ca-vm.sh).
#   sudo ./ssh-ca-check.sh [ssh-ca.toml]
set -euo pipefail

toml=$(readlink -f "${1:-ssh-ca.toml}")
i=/etc/porthmos/ssh-ca
krl=/etc/ssh/porthmos-revoked
conf=/etc/ssh/sshd_config.d/50-porthmos-ca.conf
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAILED: $*" >&2; journalctl -u ssh --no-pager | tail -n 20 >&2; exit 1; }
# Many refusals in a row from one address would otherwise be refused for that alone.
echo "PerSourcePenalties no" >/etc/ssh/sshd_config.d/00-check.conf
systemctl reload ssh 2>/dev/null || true
step() { python3 -c 'import sys, tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["steps"][0][sys.argv[2]])' "$toml" "$1"; }
check() { sh -c "$(step check)"; }
run() { sh -c "$(step action)" && sh -c "$(step verify)"; }

for key in ca ca2 recovery anna bob; do ssh-keygen -q -t ed25519 -N '' -f "$tmp/$key"; done
id anna >/dev/null 2>&1 || useradd -m -s /bin/sh anna
usermod -p '*' anna
# sign <ca> <user> <serial> <name>: a certificate for the user's key, as <name> and <name>-cert.pub.
sign() {
    cp "$tmp/$2" "$tmp/$4"
    cp "$tmp/$2.pub" "$tmp/$4.pub"
    ssh-keygen -q -s "$tmp/$1" -I "user:$2/pc" -n "porthmos-user:$2" -z "$3" -V +1h "$tmp/$4.pub"
}
# login <account> <key>
login() {
    ssh -F none -i "$tmp/$2" -o IdentitiesOnly=yes -o IdentityAgent=none -o BatchMode=yes -o ConnectTimeout=5 \
        -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "$1@127.0.0.1" true 2>/dev/null
}
sign ca anna 1 lost
sign ca anna 2 kept
sign ca2 anna 1 other-ca

install -d -m 700 /root/.ssh
cp "$tmp/recovery.pub" /root/.ssh/authorized_keys
chmod 600 /root/.ssh/authorized_keys
install -d -m 755 /etc/porthmos "$i" "$i/principals"
cat "$tmp/ca.pub" "$tmp/ca2.pub" >"$i/ca.pub"
cp "$tmp/recovery.pub" "$i/recovery.pub"
echo porthmos-user:anna >"$i/principals/anna"
chmod 644 "$i/ca.pub" "$i/recovery.pub" "$i/principals/anna"

echo "== first run: nothing revoked, certificates and the recovery key log in"
! check || fail "satisfied before it ran"
run || fail "the step"
check || fail "not satisfied after it ran"
[ -f "$krl" ] || fail "no revocation list"
login anna lost || fail "anna's first certificate"
login anna kept || fail "anna's second certificate"
login anna other-ca || fail "the second CA's certificate"
login root recovery || fail "the recovery key"

echo "== a revoked serial is refused at the next login, and nothing else is"
echo 1 >"$i/revoked"
chmod 644 "$i/revoked"
! check || fail "satisfied with a serial not yet revoked"
run || fail "the step"
check || fail "not satisfied after revoking"
! login anna lost || fail "the revoked certificate logged in"
! login anna other-ca || fail "serial 1 of the second CA logged in"
login anna kept || fail "a certificate not revoked was refused"
login root recovery || fail "the recovery key"

echo "== a list that lost its serials, restored from an older backup or made empty, gets them again"
ssh-keygen -kqf "$krl" /dev/null
! check || fail "satisfied with a list that revokes nothing"
run || fail "the step"
check || fail "not satisfied after rebuilding"
! login anna lost || fail "the revoked certificate logged in"
login anna kept || fail "a certificate not revoked was refused"

echo "== a serial stays revoked when the input loses it"
rm "$i/revoked"
! check || fail "satisfied without the input it was built from"
run || fail "the step"
check || fail "not satisfied"
! login anna lost || fail "revocation undone by removing the input"
login anna kept || fail "a certificate not revoked was refused"

echo "== a bad input changes nothing"
for bad in 0 x '1-5' 'serial: 2' ''; do
    echo "$bad" >"$i/revoked"
    ! run 2>"$tmp/said" || fail "accepted '$bad'"
    grep -q '^Refusing: .*revoked' "$tmp/said" || fail "another reason for '$bad': $(cat "$tmp/said")"
done
login anna kept || fail "a certificate not revoked was refused"
login root recovery || fail "the recovery key"
: >"$i/revoked"
run || fail "an empty file"

echo "== a damaged list is not replaced by one that revokes less"
cp "$krl" "$tmp/good"
echo damaged >"$krl"
! run 2>"$tmp/said" || fail "accepted a damaged list"
grep -q "$krl" "$tmp/said" || fail "another reason: $(cat "$tmp/said")"
rm "$krl"
! login root recovery || fail "a missing list no longer refuses every key: update the README"
cp "$tmp/good" "$krl"
login root recovery || fail "the recovery key"

echo "== an upgrade from version 2 that fails puts version 2 back and leaves key logins working"
d=/etc/ssh/porthmos
v2=$(grep -v '^RevokedKeys' "$conf")
printf '%s\n' "$v2" >"$conf"
rm -f "$krl"
systemctl reload ssh 2>/dev/null || true
echo 2 >"$i/revoked"
# sshd refuses to reload with this command once, after the new files are written.
mkdir "$tmp/bin"
printf '%s\n' '#!/bin/sh' \
    "if [ \"\$1\" = reload ] && [ ! -e $tmp/failed ]; then touch $tmp/failed; exit 1; fi" \
    'exec /usr/bin/systemctl "$@"' >"$tmp/bin/systemctl"
chmod 755 "$tmp/bin/systemctl"
systemctl start ssh
! PATH="$tmp/bin:$PATH" sh -c "$(step action)" 2>"$tmp/said" || fail "the reload did not fail"
grep -q 'rolled back' "$tmp/said" || fail "not rolled back: $(cat "$tmp/said")"
[ "$(cat "$conf")" = "$v2" ] || fail "the old configuration is not back"
login anna kept || fail "a certificate after the rollback"
login root recovery || fail "the recovery key after the rollback"
run || fail "the step"
! login anna kept || fail "the revoked certificate logged in"

echo "== deleting /etc/ssh/porthmos, as an older undo does, leaves the list and the recovery key"
rm -rf "$d"
systemctl reload ssh
login root recovery || fail "the recovery key is locked out"
run || fail "the step"

echo "== reverting removes the trust and keeps key logins; trusting again still refuses"
sh -c "$(step reverse)" || fail "reverse"
! login anna kept || fail "a certificate after reverting"
login root recovery || fail "the recovery key after reverting"
rm "$i/revoked"
run || fail "the step"
! login anna kept || fail "revocation lost by reverting"

echo "== a RevokedKeys of someone else's is refused"
sh -c "$(step reverse)"
echo "RevokedKeys /etc/ssh/elsewhere" >/etc/ssh/sshd_config.d/10-other.conf
touch /etc/ssh/elsewhere
! run 2>"$tmp/said" || fail "accepted"
grep -q '10-other.conf' "$tmp/said" || fail "another reason: $(cat "$tmp/said")"
rm /etc/ssh/sshd_config.d/10-other.conf
echo "all ssh-ca checks passed"
