//! Blueprints: a TOML file of steps, each with a check, an action, a verification and maybe a reverse,
//! for Debian and Ubuntu. [`Blueprint::parse`] treats the text as untrusted, [`plan`] finds out what is
//! missing, [`apply`] changes only that, and [`revert`] undoes what `apply` changed.
//!
//! No error holds command text or command output: either may contain secrets. A failed step of a [`Report`]
//! carries its redacted [`ErrorOutput`] beside the error.
#![warn(missing_docs)]

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod engine;
mod format;
mod text;

pub use engine::{Checks, Outcome, Plan, PlannedStep, Report, apply, plan, revert};
pub use format::{Blueprint, FORMAT, MAX_BYTES, MAX_COMMAND_BYTES, MAX_STEPS, Step};
pub use text::ErrorOutput;

/// The `docker-host` blueprint: firewall, Docker, security updates and key-only SSH. See the README.
pub const DOCKER_HOST: &str = include_str!("../blueprints/docker-host.toml");

/// The `caddy` blueprint: Caddy with a base configuration that loads one file per site. See the README.
pub const CADDY: &str = include_str!("../blueprints/caddy.toml");

/// The `k3s-server` blueprint: a k3s server. See the README.
pub const K3S_SERVER: &str = include_str!("../blueprints/k3s-server.toml");

/// The `k3s-agent` blueprint: an agent node of an existing k3s cluster. See the README.
pub const K3S_AGENT: &str = include_str!("../blueprints/k3s-agent.toml");

/// The `argocd` blueprint: Argo CD Core in the cluster of a k3s server. See the README.
pub const ARGOCD: &str = include_str!("../blueprints/argocd.toml");

/// The `ssh-ca` blueprint: a server trusts the CA named in `/etc/porthmos/ssh-ca`. See the README.
pub const SSH_CA: &str = include_str!("../blueprints/ssh-ca.toml");

/// The `node` blueprint: installs or updates the Porthmos Node from its latest signed release. See the README.
pub const NODE: &str = include_str!("../blueprints/node.toml");

/// The `node-remove` blueprint: removes the Node and keeps its data and routes. See the README.
pub const NODE_REMOVE: &str = include_str!("../blueprints/node-remove.toml");

/// The `vm-host` blueprint: libvirt, QEMU, the default NAT network and one cloud image. See the README.
pub const VM_HOST: &str = include_str!("../blueprints/vm-host.toml");

/// Every blueprint that comes with this crate, in the order to offer them.
pub const BUILT_IN: &[&str] = &[DOCKER_HOST, CADDY, K3S_SERVER, K3S_AGENT, ARGOCD, VM_HOST, SSH_CA, NODE, NODE_REMOVE];
