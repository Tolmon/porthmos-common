#!/bin/bash
# Runs in the VM of node-update-vm.sh, as root, next to node.deb and node.toml.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
here=$PWD
db=/var/lib/porthmos-node/node.db

openssl genpkey -algorithm ed25519 -out key
public=$(openssl pkey -in key -pubout | sed -n 2p)
# The step's commands, reading the releases from here and trusting the key made here.
for part in check action verify; do
    python3 -c 'import sys, tomllib; print(tomllib.load(open("node.toml", "rb"))["steps"][1][sys.argv[1]])' "$part" |
        sed -e "s|https://github.com/Tolmon/porthmos-node/releases|file://$here/releases|" -e "s|=https|=file|" \
            -e "s|MCowBQYDK2VwAyEA[A-Za-z0-9+/=]*|$public|" >"$part.sh"
done

# publish DIRECTORY VERSION DEB
publish() {
    mkdir -p "releases/$1"
    cp "$3" "releases/$1/porthmos-node_amd64.deb"
    printf '{\n  "version": "%s",\n  "product": "node",\n  "expires": "2999-01-01T00:00:00Z"\n}\n' "$2" >"releases/$1/latest.json"
    (cd "releases/$1" && sha256sum porthmos-node_amd64.deb >SHA256SUMS)
    for f in latest.json SHA256SUMS; do
        openssl pkeyutl -sign -inkey key -rawin -in "releases/$1/$f" | base64 -w0 >"releases/$1/$f.sig"
    done
}

# package VERSION broken|good
package() {
    rm -rf pkg
    dpkg-deb -R node.deb pkg
    sed -i "s/^Version: .*/Version: $1-1/" pkg/DEBIAN/control
    if [ "$2" = broken ]; then
        printf '#!/bin/sh\nexit 1\n' >pkg/usr/bin/porthmos-module-logs
        # What a migration would do: the version before must not be left with it.
        sed -i "1a python3 -c 'import sqlite3; d = sqlite3.connect(\"$db\"); d.execute(\"CREATE TABLE added_by_update (x)\"); d.commit()'" \
            pkg/DEBIAN/postinst
    fi
    dpkg-deb --root-owner-group -b pkg "$1-$2.deb" >/dev/null
}

sql() { python3 -c 'import sqlite3, sys; d = sqlite3.connect(sys.argv[1]); print(d.execute(sys.argv[2]).fetchall()); d.commit()' "$db" "$1"; }
installed() { dpkg-query -W -f='${Version}' porthmos-node; }
step() { sh -c "$(cat "$1.sh")"; }
fail() {
    echo "FAILED: $*" >&2
    journalctl -u porthmos-node -u porthmos-module-logs --no-pager | tail -n 30 >&2
    exit 1
}

rm -rf pkg
dpkg-deb -R node.deb pkg
sed -i 's/^Version: .*/Version: 0.1.0-1/' pkg/DEBIAN/control
dpkg-deb --root-owner-group -b pkg 0.1.0.deb >/dev/null
package 0.2.0 broken
package 0.2.0 good

echo "== first install"
publish latest/download 0.1.0 0.1.0.deb
step action
step verify
sql 'CREATE TABLE kept (x)'
sql "INSERT INTO kept VALUES ('before the update')"
before=$(stat -c '%a %U %G' "$db")

echo "== no update without the running version's package"
publish latest/download 0.2.0 0.2.0-broken.deb
! step action || fail "updated with nothing to go back to"
[ "$(installed)" = 0.1.0-1 ] && systemctl is-active -q porthmos-node || fail "the old version was touched"

echo "== a package with a broken module is rolled back"
publish download/v0.1.0 0.1.0 0.1.0.deb
if step action 2>said; then fail "the step passed"; fi
cat said >&2
grep -q "0.1.0-1 and its database are back" said || fail "not said"
[ "$(installed)" = 0.1.0-1 ] || fail "version $(installed)"
step verify || fail "the old version is not healthy"
[ "$(sql 'SELECT x FROM kept')" = "[('before the update',)]" ] || fail "data lost"
[ "$(sql "SELECT name FROM sqlite_master WHERE name = 'added_by_update'")" = "[]" ] || fail "the newer database stayed"
[ "$(stat -c '%a %U %G' "$db")" = "$before" ] || fail "database now $(stat -c '%a %U %G' "$db")"
[ ! -e /var/lib/porthmos-node.rollback ] || fail "a copy was left"
[ "$(systemctl is-enabled porthmos-node)" = enabled ] || fail "the Node is $(systemctl is-enabled porthmos-node)"

echo "== a good update keeps the data"
publish latest/download 0.2.0 0.2.0-good.deb
step action
step verify
step check || fail "the check still fails"
[ "$(installed)" = 0.2.0-1 ] || fail "version $(installed)"
[ "$(sql 'SELECT x FROM kept')" = "[('before the update',)]" ] || fail "data lost"
[ ! -e /var/lib/porthmos-node.rollback ] || fail "a copy was left"
echo "All passed."
