# porthmos-manifest

Reads, validates and edits a manifest repository: the files in git that say what should exist for one project.
Secrets are never stored in it, only references to them. The crate works on a checked-out directory; it does no
git, network or secret lookup.

## Layout

```text
project.toml            format, project name, hosts, environments and their policies
env/<name>.toml         what one declared environment holds (optional while it is empty)
blueprints/<name>.toml  own blueprints (format: ../porthmos-blueprint)
```

One repository holds one project. Other files are ignored, and not scanned for secrets. Each environment is written out in full: there are no
overlays, includes or variables. Files are UTF-8 TOML with `\n` line endings, at most 1 MiB each, and symbolic
links are refused.

Names (project, host, environment, app, blueprint, file, secret) are `a-z`, `0-9` and `-`, at most 63
characters. Unknown keys are errors. No project may be named `node`: `secret://node/...` holds the Node's own secrets.

## `project.toml`

```toml
format = 1
name = "shop"
hosts = ["web1"]          # logical names only; each user maps them to their own connection profiles

[environments.dev]
apply = "auto"            # "ask" (default) or "auto"
drift = "correct"         # "report" (default) or "correct"

[environments.prod]       # prod and production may not use apply = "auto"
```

`Manifest::decide` applies an environment's `apply` to an operation through
[porthmos-ops](../porthmos-ops): `ask` needs consent; `auto` adds no restriction of its own, so what the
subject's grants allow still holds. Production always needs consent. `drift` is read but nothing acts on it yet.

## `env/<name>.toml`

```toml
[blueprints.docker-host]
hosts = ["web1"]
source = "builtin:docker-host"          # or "blueprints/<name>.toml"
version = 1

[apps.web]
image = "ghcr.io/acme/shop:1.4.2"
hosts = ["web1"]
ports = [8080, "9000:80"]               # "host:app"; two apps cannot take the same host port on a host

[apps.worker]                           # built on the server from a Dockerfile, in place of `image`
build = { git = "https://github.com/acme/shop.git", commit = "0123456789abcdef0123456789abcdef01234567", folder = "worker" }
hosts = ["web1"]

[apps.web.env]
LOG_LEVEL = "info"
DATABASE_URL = "secret://shop/prod/database-url"
PUBLIC_KEY = { plain = "ssh-ed25519 AAAA... deploy" }

[apps.web.files]                        # delivered to the app as files; references only
smtp-password = "secret://shop/prod/smtp-password"

[routes."shop.example.com"]             # one route per host name across all environments
app = "web"                             # an app of the same environment
port = 8080
tls = "auto"                            # "auto" (default) or "off"
```

An app has an `image` or a `build`, never both. `build` names a public Git repository over HTTPS, the full commit
(a branch or a tag is refused) and optionally the folder that holds the `Dockerfile`. It pins the source, not the
image: `FROM`, `apt` or `npm` fetch what is there on the day. Names under `porthmos.invalid` are the server's own
and refused in `image`.

## Secrets

A reference is `secret://<project>/<environment>/<name>` and is the whole value. It is allowed in `env` and
`files`, and only for the file's own project and environment. Whether the secret exists is not checked here.

These are refused as plaintext secrets:

- anything in `files` that is not a reference;
- a variable whose name contains `PASSWORD`, `PASSWD`, `PWD`, `SECRET`, `TOKEN`, `KEY` or `CREDENTIAL`, or has
  the word `PASS`, unless it is a reference or written `{ plain = "..." }`;
- anything [porthmos-redact](../porthmos-redact) recognises as a credential, and URLs with a password, in any
  value, key or whole-line comment. `{ plain = }` does not excuse these;
- in blueprint files, also any string under a secret-looking key that is not a reference.

This is pattern matching. A password in an innocently named variable, or in a comment at the end of a line, can
pass. Removing a secret from the file does not remove it from git history: change the secret.

## What is on the servers

`Inventory` holds what discovery found on each host. It is not part of the repository. Every resource has an
`Owner`: installed by Porthmos (for one manifest entry), discovered, managed by something else, or unknown.
`may_change` allows a change only to what Porthmos installed for that same entry, or to a name that is free on
a host where that kind of resource was listed. `relate` records that a resource uses another, as confirmed or
inferred, and `chain` follows those from a route to its container and certificate.

Nothing fills an inventory or calls `may_change` yet: discovery and planning are not built.

## Versioning

`format` covers the whole repository. Any new field raises it. A reader refuses a format newer than it knows.

## Use

```rust,no_run
use std::path::Path;
use porthmos_manifest::{load, open, save, toml_edit};

# fn main() -> Result<(), Vec<porthmos_error::Error>> {
let root = Path::new("checkout");
let manifest = load(root)?;

let mut file = open(root, "env/dev.toml")?;
file["apps"]["web"]["image"] = toml_edit::value("shop:2");
save(root, "env/dev.toml", &file)?; // validated first; nothing is written on an error
# Ok(())
# }
```

Assigning `toml_edit::value` like this drops a comment on that line; keep the old value's `decor` to keep it.

## License

MIT OR Apache-2.0.
