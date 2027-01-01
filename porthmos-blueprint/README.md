# porthmos-blueprint

A blueprint is a TOML file of steps that bring a Debian or Ubuntu server to a known state. Running it again
changes nothing.

```toml
format = 1
name = "sample"
version = 1              # the blueprint's own version; a manifest pins it

[[steps]]
id = "curl"              # a-z, 0-9 and -, unique
title = "Install curl"
root = true              # default false
check = "dpkg -s curl >/dev/null 2>&1"     # exit 0: nothing to do
action = "apt-get install -y curl"
verify = "curl --version >/dev/null"       # exit 0: it works
reverse = "apt-get remove -y curl"         # or false: cannot be undone
```

Every key shown is required except `root`; unknown keys are errors. Commands are lines for `sh`, without
variables filled in by the engine. Commands are printable ASCII, tabs and line feeds, so that what is shown is
what runs. A title may be in any language, without control, bidirectional or other invisible characters. At most
200 steps, 200 characters a title, 8 KiB a command, 256 KiB a file.

**A blueprint is code.** Read one before running it. Do not put secrets in it: text that looks like a credential
is refused, by the same pattern matching as in a manifest repository, which cannot catch everything.

## Built-in blueprints

The files below are in the crate as `DOCKER_HOST`, `CADDY`, `K3S_SERVER`, `K3S_AGENT`, `ARGOCD`, `VM_HOST`,
`SSH_CA`, `NODE` and `NODE_REMOVE`; `BUILT_IN` lists all of them.

## Docker host

[`blueprints/docker-host.toml`](blueprints/docker-host.toml) gives a fresh Debian 13 or Ubuntu 26.04 server a
firewall (ufw), Docker with Compose from the distribution's packages, automatic security updates, an
optional reboot time and key-only SSH. It connects as root or as
a user with passwordless sudo.

- Incoming connections are denied except the SSH port of the open connection and sshd's configured ports.
- Published container ports listen on 127.0.0.1. A port published on a public address (`-p 0.0.0.0:80:80`) is
  reachable from outside: Docker's rules are ahead of ufw's.
- unattended-upgrades installs updates from the security origins only and itself never reboots. The settings are in `/etc/apt/apt.conf.d/52porthmos-security-updates`. The step refuses if the
  packaged settings were changed, other files have their own, or the apt timers are off. Reverting removes that
  file and keeps the package, so the distribution's own defaults apply again.
- The server reboots on its own only if you create `/etc/porthmos/reboot-window` with one local start time,
  and run the blueprint again (also after changing or removing the file):

  ```sh
  sudo install -d -m 755 /etc/porthmos && echo 03:30 | sudo tee /etc/porthmos/reboot-window
  ```

  The file and its directory must belong to root and be writable by nobody else. At that time
  `porthmos-reboot.timer` reboots if `/run/reboot-required` exists, no user is logged in and no package is being
  installed; otherwise it tries again the next day. A time missed while the server was off is not made up.
  Without the file there is no automatic reboot.
- SSH password login is turned off for every account, and root can log in only with a key. The step refuses
  unless this connection itself logged in with a key.

Test it with `porthmos-harness --vm` in porthmos-access; a container has no systemd.

## KVM host

[`blueprints/vm-host.toml`](blueprints/vm-host.toml) makes a Debian 13 or Ubuntu 26.04 server, x86_64 or arm64,
able to run virtual machines. It installs libvirt and QEMU from the distribution's packages (without their
recommended extras), starts libvirt's default NAT network (192.168.122.0/24) and keeps one cloud image, Debian 13
of 2026-12-31, as `/var/lib/porthmos-images/debian-13-20261231-2709.raw`. It creates no virtual machine, volume group or
filesystem. Without `/dev/kvm` (many rented servers) it still installs, and machines run by slow emulation.

- **libvirt is root.** Whoever can talk to `qemu:///system` can give a machine any disk of the server, and that
  includes every member of the `libvirt` group. libvirt's packages add all sudo users to that group, on Ubuntu
  26.04 at install and on every upgrade. The first step removes them again after every `apt` run, through
  `/etc/apt/apt.conf.d/90porthmos-libvirt-group`. Members from before the first run stay; they are listed in
  `/etc/porthmos/vm-host/libvirt-group`. To add one later, add the name to that file too, or it is removed at
  the next `apt` run. Use `sudo virsh` otherwise. A `dpkg -i` by hand does not run the hook.
- Machines on the NAT network reach each other, the server's listening services and whatever the server reaches,
  a cloud provider's metadata address included. It is not for machines you do not trust.
- The image is downloaded from cloud.debian.org, compared with a pinned SHA-256, converted to raw and compared
  again. The raw file's checksum is the one of Debian's own `.raw` image. Debian removes old dated builds, so a
  pin can stop downloading until a newer version of the blueprint.
- Disks can be made from the image (`qemu-img create -b`), so it is never written over: a file of that name with
  other content makes the step refuse, and a newer pin has a name of its own. Do not boot a machine straight from it.
- Reverting undoes the network settings it changed and removes the packages it added (not their configuration or
  `/var/lib/libvirt`), and refuses those while machines are defined or running. **It keeps the image**; delete it
  yourself once no disk reads from it. `curl` and `ca-certificates`, if the image step had to install them, stay.

Test it with `scripts/vm-host-vm.sh debian-13` or `ubuntu-26.04`.

## Caddy

[`blueprints/caddy.toml`](blueprints/caddy.toml) installs Caddy from the distribution's packages on a Debian 13 or
Ubuntu 26.04 server, with a base configuration that answers 404 on port 80. It works alone or after the Docker host.

- Add a site as `/etc/caddy/sites/<name>.caddy`, then `systemctl reload caddy`. A published container port listens
  on 127.0.0.1 there, so `reverse_proxy 127.0.0.1:8080` reaches it.
- Where ufw is installed, 80/tcp and 443/tcp are allowed. Without ufw nothing is done about a firewall; after adding
  one, run the blueprint again. HTTP/3 is off, so 443/udp stays closed.
- The steps refuse if something else listens on port 80 or 443 before the install, if the Caddyfile is not the
  packaged one, or if ufw denies one of the ports.
- Caddy's admin API, which can rewrite the whole configuration, is on the Unix socket
  `/run/porthmos-caddy/admin.sock`, not localhost:2019: only Caddy, root and members of the `porthmos-caddy` group
  can open it. The [Node](https://github.com/Tolmon/porthmos-node)'s proxy module is such a member, and writes its
  routes to `/var/lib/porthmos-caddy/routes.caddy`, which the Caddyfile imports. A drop-in gives `caddy.service`
  `UMask=0007`.
- A server set up with version 1 of the blueprint is moved over by running it again. Caddy restarts.
- Reverting restores the packaged Caddyfile, removes the package and the firewall rules it added, and keeps the site
  files and certificates. The Node's routes are removed; the `porthmos-caddy` group stays.

## k3s

[`blueprints/k3s-server.toml`](blueprints/k3s-server.toml) makes a Debian 13 or Ubuntu 26.04 machine a k3s
server; [`blueprints/k3s-agent.toml`](blueprints/k3s-agent.toml) makes one an agent node of an existing cluster.
Both download the k3s v1.37.4+k3s1 binary from its GitHub release, compare it with a pinned SHA-256 and write
their own systemd unit; the install script is not used. A different binary already at `/usr/local/bin/k3s` is
never replaced, so they do not upgrade.

Settings are read from `/etc/rancher/k3s/config.yaml` on the machine. The server needs none. The agent needs this
before it runs, mode 600, because a blueprint holds no secrets:

```yaml
server: https://SERVER_ADDRESS:6443
token: the content of /var/lib/rancher/k3s/server/node-token on the server
```

- Each node needs its own hostname, or its own `node-name` in that file.
- Traefik and ServiceLB are turned off, so nothing takes ports 80 and 443.
- The images of the cluster's own pods are pulled by k3s at run time; the pinned checksum covers the binary only.
- The server's API listens on all addresses (port 6443). Where ufw is active (after the Docker host blueprint),
  list the nodes of the cluster in `/etc/porthmos/k3s-nodes` on every node, before running the blueprint:

  ```sh
  sudo install -d -m 755 /etc/porthmos && printf '%s\n' 10.0.0.11 10.0.0.12 | sudo tee /etc/porthmos/k3s-nodes
  ```

  One IPv4 address per line, nothing else: the address each node sends from, the same file everywhere (a node may
  list itself). The file and its directory must belong to root and be writable by nobody else, or the step
  refuses. From those addresses only, ufw then allows 8472/udp and 10250/tcp on every node, 6443/tcp on servers,
  and 2379-2380/tcp on a server whose `config.yaml` has a `cluster-init` or `server` line. Traffic from pods
  (10.42.0.0/16) is allowed on the `cni0` and `flannel.1` interfaces, never on a network card. **Without the file
  no rule is added, and pods and nodes are blocked by ufw;** for a single server, create it empty. After changing
  or removing the file, run the blueprint again: rules it added (comment `porthmos-k3s`) follow the file, others
  are left alone. For a new node, update the file on the other nodes and run them before it joins.
- ufw is never installed or turned on; after turning it on, run the blueprint again. The rules assume k3s's
  default flannel VXLAN and pod range; with other `flannel-backend` or `cluster-cidr` settings, write your own.
  NodePort services stay closed.
- Reverting stops and removes the service and the binary. Containers that are running keep running until a
  reboot. `/var/lib/rancher/k3s` (the cluster's data on a server) and `/etc/rancher` stay.

## Argo CD

[`blueprints/argocd.toml`](blueprints/argocd.toml) installs [Argo CD](https://argo-cd.readthedocs.io/) v3.6.7 in the
cluster of a k3s server; run it on that server after `k3s-server`. It is the
[core installation](https://argo-cd.readthedocs.io/en/stable/operator-manual/core/): the controllers that sync from
git, with no API server, web UI or password. Sync state, health and history are on the `Application` objects.

- The manifest is downloaded from the release tag and compared with a pinned SHA-256, then applied with
  server-side apply. Its two images (Argo CD and Redis) are pulled by tag, which the checksum does not cover.
- **Argo CD can change everything in the cluster**, so anyone who can write an `Application`, or push to a
  repository one syncs from, can too.
- The blueprint creates no repository credentials and no `Application`. It makes the usual `default` project, which
  allows every repository, namespace and kind, if there is none; one you have narrowed is left alone.
- It refuses a cluster that already has Argo CD, or an `argocd` namespace it did not make. It does not upgrade.
  Running it again restores fields of the manifest that were changed by hand.
- Reverting removes the controllers, their services and permissions. **It keeps** the `Application`,
  `ApplicationSet` and `AppProject` types and objects, the settings, the Secrets (repository credentials), the
  `argocd` namespace and everything that was deployed, which keeps running. Running the blueprint again picks them
  up. To remove them too, first delete the applications, deciding for each whether its resources go with it, then
  the namespace and the three `*.argoproj.io` definitions.

## SSH certificate authority

[`blueprints/ssh-ca.toml`](blueprints/ssh-ca.toml) makes sshd on a Debian 13 or Ubuntu 26.04 server accept user
certificates from your own CA (`porthmos-ca` signs them). Ordinary keys keep working. Put these on the server
first, all owned by root and writable by nobody else; they are public keys and user names, not secrets:

| Path | Content |
|---|---|
| `/etc/porthmos/ssh-ca/ca.pub` | the CA's public key, one a line if there are several |
| `/etc/porthmos/ssh-ca/recovery.pub` | the public half of your recovery key |
| `/etc/porthmos/ssh-ca/principals/<account>` | the users who may log in to that account, `porthmos-user:NAME` a line |
| `/etc/porthmos/ssh-ca/revoked` | optional: serial numbers of certificates to refuse, one a line |

**The recovery key** is an ordinary key pair whose private half you keep offline. Add the public half to
`/root/.ssh/authorized_keys` yourself, without options, and test that it logs in: the step only checks that the
line is there.

- A certificate logs in to an account only if its user is listed for that account. An account without a file
  accepts no certificate. Give each person their own account: the logs name the account, and only sshd's own log
  (key id and serial) says which of the users of a shared account such as `deploy` logged in.
- **Revoking a certificate**: add its serial (the CA's owner logs each one) to `revoked` and run the step again.
  sshd refuses it from the next login; a server not yet told refuses it when it expires, at most 24 hours later.
  The step builds `/etc/ssh/porthmos-revoked` with the server's `ssh-keygen`. That list only grows: removing a
  serial from the input, or reverting, does not bring a certificate back. If the file is replaced, by an older backup
  say, running the step again adds the serials in `revoked` to it. Open sessions stay open, and keys in
  `authorized_keys` are not affected.
- **Keep `/etc/ssh/porthmos-revoked`**: while sshd's settings name it and it is missing or damaged, sshd refuses
  every key login, the recovery key too.
- Version 2 of this blueprint, which an older app may still run, turns the list off again.
- **From version 1 of this blueprint** the files listed roles, so anyone with a role could log in to any account
  listing it. Version 2 refuses those files and changes nothing: put `porthmos-user:NAME` lines in every one,
  then run it again. Certificates need the `porthmos-user:NAME` principal, so issue new ones first; they still
  work on servers that have not been changed.
- The step refuses if `TrustedUserCAKeys`, `AuthorizedPrincipalsFile`, `AuthorizedPrincipalsCommand` or
  `RevokedKeys` is set already, if sshd includes files from outside `sshd_config.d`, if AllowUsers, DenyUsers, a group rule or
  AuthenticationMethods is set, or if root cannot log in with a key.
- It writes `/etc/ssh/porthmos`, `/etc/ssh/porthmos-revoked` and `sshd_config.d/50-porthmos-ca.conf`, runs `sshd -t` and `sshd -T`, reloads and
  asks sshd for its host key. If any of these fails, the previous files are restored.
- **It cannot log in with a certificate**, because the CA's private key is not on the server. Do that yourself
  right after, and revert if it fails.
- After changing a file under `/etc/porthmos/ssh-ca` (a new CA key, other users), run it again.
- Reverting removes the trust, including after later runs. It keeps `/etc/porthmos/ssh-ca`. Sessions already open
  stay open.

## Porthmos Node

[`blueprints/node.toml`](blueprints/node.toml) installs the [Node](https://github.com/Tolmon/porthmos-node) on a
Debian 13 or Ubuntu 26.04 server, x86_64 or arm64, from the package of its latest release. Running it again
updates it.

- The server itself verifies the release, so the commands that do it are in the plan: the Ed25519 signatures of
  `latest.json` and `SHA256SUMS` against the key in the blueprint (the one Porthmos trusts for its own updates),
  the manifest's expiry, the package's checksum, and that its name and version are those of the manifest. If any
  of these fails, nothing of the Node is installed.
- The step succeeds only if the Node and every enabled module are running and none restarts while watched for 15
  seconds. It reports the failure and rolls nothing back.
- It never downgrades: a release older than the installed version is refused. To go back, install the older
  package by hand, after checking what that release says about the Node's data.
- The checks download the manifest and its signature, so they need HTTPS to github.com.
- To connect to the Node, your account must be in the `porthmos` group; see the Node's README.
- Caddy is not needed to install the Node. To publish routes, run the Caddy blueprint.

[`blueprints/node-remove.toml`](blueprints/node-remove.toml) removes the package. It does not purge: the Node's
database, keys and secrets (`/var/lib/porthmos-node`, `/var/lib/porthmos-node-key`) and module data
(`/var/lib/porthmos-modules`) stay, and installing again picks them up. Delete them yourself if you want them gone.
Caddy keeps serving the routes the Node published: they are in `/var/lib/porthmos-caddy/routes.caddy`, which the
Caddyfile imports, and after the removal you edit them there (then `systemctl reload caddy`). Containers keep
running; checks and notifications stop. Reverting the Caddy blueprint still removes that file.

## Running

- `plan` refuses other systems, then runs every check. Checks come from the file and run before there is a plan
  to approve: with `Checks::ReadOnly` nothing from the file runs unless every check is known to only report and
  needs no root. Pass `Checks::Approved` only after the person has seen the checks.
- `apply` runs the steps the plan marked as needed: check again, action, verify, check. It stops at the first
  failure. A step whose check still fails after its action is a failure.
- `revert` runs `reverse`, last step first, for the steps that `apply` changed.

A failed step carries the end of what its command wrote to stderr (`ErrorOutput`): at most 2 KiB, control
characters removed, secrets redacted. Redaction can miss a secret, so show it to the person who ran the
blueprint and do not store or log it; `Debug` does not print it. No other command output is kept.

```rust,no_run
use porthmos_blueprint::{Blueprint, Checks, apply, plan};

# async fn run(exec: &dyn porthmos_exec::Exec, text: &str) -> Result<(), porthmos_error::Error> {
let blueprint = Blueprint::parse(text)?;
let planned = plan(exec, &blueprint, Checks::Approved).await?; // after showing blueprint.steps()
let report = apply(exec, &planned).await; // after showing planned.steps()
assert!(report.failure().is_none());
# Ok(())
# }
```

## License

MIT OR Apache-2.0.
