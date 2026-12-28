//! What is on the servers, who owns it and how it hangs together. This is observed state, kept outside git:
//! who installed something is never written into the manifest.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use porthmos_error::Error;

use crate::read;

/// What sort of thing a resource is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A container.
    Container,
    /// A route, named by its public host name.
    Route,
    /// A TLS certificate, named by its host name.
    Certificate,
}

/// One thing on one host, named as the server names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ResourceRef {
    /// The logical host name.
    pub host: String,
    /// The kind.
    pub kind: Kind,
    /// The name on the server. Route and certificate names ignore case and a trailing dot.
    pub name: String,
}

/// The manifest entry a resource was installed for; with its [`Kind`], `<project>/<env>/<kind>/<name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestId {
    /// The project.
    pub project: String,
    /// The environment.
    pub environment: String,
    /// The name in the manifest.
    pub name: String,
}

/// Who owns a resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// Porthmos installed it, for this manifest entry.
    Porthmos(ManifestId),
    /// Found on the host, with nothing saying who manages it.
    Discovered,
    /// Managed by something else.
    Other,
    /// It could not be told.
    Unknown,
}

/// How a relationship is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Certainty {
    /// Read from configuration that states it.
    Confirmed,
    /// Guessed, for example from matching names or ports.
    Inferred,
}

/// `from` uses `to`: a route uses a container and a certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relation {
    /// The user.
    pub from: ResourceRef,
    /// The used.
    pub to: ResourceRef,
    /// How it is known.
    pub certainty: Certainty,
}

/// What discovery found. A plan asks [`may_change`](Inventory::may_change) before it touches anything.
#[derive(Debug, Clone, Default)]
pub struct Inventory {
    listed: BTreeSet<(String, Kind)>,
    owners: BTreeMap<ResourceRef, Owner>,
    relations: Vec<Relation>,
}

impl Inventory {
    /// Records the complete list of one kind on one host, replacing an earlier one. A name listed with two
    /// different owners is [`Owner::Unknown`].
    pub fn record(&mut self, host: &str, kind: Kind, found: impl IntoIterator<Item = (String, Owner)>) {
        self.listed.insert((host.to_string(), kind));
        self.owners.retain(|resource, _| resource.host != host || resource.kind != kind);
        for (name, owner) in found {
            let resource = key(&ResourceRef { host: host.to_string(), kind, name });
            self.owners
                .entry(resource)
                .and_modify(|known| {
                    if *known != owner {
                        *known = Owner::Unknown;
                    }
                })
                .or_insert(owner);
        }
    }

    /// The owner, or `None` if nothing of that name was found.
    pub fn owner(&self, resource: &ResourceRef) -> Option<&Owner> {
        self.owners.get(&key(resource))
    }

    /// Whether a plan for the manifest entry `id` may create, change or remove `target`: only if Porthmos
    /// installed it for that entry, or the name is free on a host where that kind was listed.
    pub fn may_change(&self, target: &ResourceRef, id: &ManifestId) -> Result<(), Error> {
        let (code, cause) = match self.owner(target) {
            Some(Owner::Porthmos(owner)) if owner == id => return Ok(()),
            Some(_) => ("resource.not_owned", "Porthmos did not install it for this manifest entry"),
            None if self.listed.contains(&(target.host.clone(), target.kind)) => return Ok(()),
            None => ("resource.not_listed", "what is on the host was not listed, so the name may be taken"),
        };
        let kind = format!("{:?}", target.kind).to_ascii_lowercase();
        let affects = format!("{}/{kind}/{}", target.host, target.name);
        Err(read::error(code, affects, cause))
    }

    /// Adds a relationship. One already known keeps the surer of the two certainties.
    pub fn relate(&mut self, relation: Relation) {
        let relation = Relation { from: key(&relation.from), to: key(&relation.to), ..relation };
        match self.relations.iter_mut().find(|known| known.from == relation.from && known.to == relation.to) {
            Some(known) if relation.certainty == Certainty::Confirmed => known.certainty = Certainty::Confirmed,
            Some(_) => {}
            None => self.relations.push(relation),
        }
    }

    /// Every relationship reachable from `start`, nearest first: for a route, its container and certificate
    /// and whatever those use.
    pub fn chain(&self, start: &ResourceRef) -> Vec<&Relation> {
        let start = key(start);
        let mut seen = BTreeSet::from([&start]);
        let mut queue = VecDeque::from([&start]);
        let mut chain = Vec::new();
        // shortcut: scans every relation per resource; index by `from` if a host ever has thousands.
        while let Some(from) = queue.pop_front() {
            for relation in self.relations.iter().filter(|relation| relation.from == *from) {
                chain.push(relation);
                if seen.insert(&relation.to) {
                    queue.push_back(&relation.to);
                }
            }
        }
        chain
    }
}

// DNS names ignore case and a trailing dot; another spelling must not read as a free name.
fn key(resource: &ResourceRef) -> ResourceRef {
    let mut resource = resource.clone();
    if resource.kind != Kind::Container {
        resource.name = resource.name.trim_end_matches('.').to_ascii_lowercase();
    }
    resource
}
