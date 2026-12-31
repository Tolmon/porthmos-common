//! What a Node sees of the server it runs on. Sent only to a Node that advertises `CAPABILITY`, after `hello`,
//! one question and one answer per connection. A set of its own, so that adding it breaks no match on
//! `crate::Message`.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};

use crate::{MAX_MESSAGE_BYTES, code_like, invalid, parse, subject_claim};

/// The capability a Node advertises when it answers `discovery`.
pub const CAPABILITY: &str = "discovery";
pub const MAX_DISKS: usize = 64;
pub const MAX_INTERFACES: usize = 64;
pub const MAX_LISTENING: usize = 256;
pub const MAX_CONTAINERS: usize = 256;
/// Of one container.
pub const MAX_PORTS: usize = 64;
pub const MAX_SERVICES: usize = 2000;
/// Of one interface.
pub const MAX_ADDRESSES: usize = 64;
/// The longest name, path or address in a report.
pub const MAX_NAME_BYTES: usize = 256;
/// The longest encoded report, leaving room in a message for its frame.
pub const MAX_REPORT_BYTES: usize = MAX_MESSAGE_BYTES - 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Discovery {
        /// As in `Asking`.
        subject: Subject,
    },
    /// The answer to `discovery`.
    DiscoveryReport {
        /// The newest reading; left out when the Node has none, as just after a start.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        report: Option<Box<Report>>,
    },
}

/// One reading of a server. A figure that could not be read is left out; a part not listed here is not read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// When it was read, in milliseconds since the Unix epoch.
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<Host>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<Cpu>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<Load>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Memory>,
    #[serde(default)]
    pub disks: Vec<Disk>,
    #[serde(default)]
    pub interfaces: Vec<Interface>,
    /// Sockets waiting for connections.
    #[serde(default)]
    pub listening: Vec<Listening>,
    /// Docker's containers, running or not. Left out when they could not be asked for, which is not the same as
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub containers: Option<Vec<Container>>,
    /// systemd's services, loaded or only installed. Left out when they could not be asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub services: Option<Vec<Service>>,
    /// Whether it can run virtual machines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtualization: Option<Virtualization>,
    /// Some entries did not fit.
    #[serde(default)]
    pub truncated: bool,
    /// The parts that could not be read, such as `disks`.
    #[serde(default)]
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime_seconds: Option<u64>,
}

/// What running virtual machines needs, as found on the server. A client says from it whether the server can,
/// and why not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Virtualization {
    /// The CPU offers hardware virtualization (`vmx` or `svm`). Left out where that cannot be told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<bool>,
    /// The kernel's KVM is loaded.
    pub kvm: bool,
    /// KVM's guests can run virtual machines of their own. Left out when that could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nested: Option<bool>,
    /// libvirt's daemon is installed. Whether it runs is among the services.
    pub libvirt: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cpu {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cores: Option<u32>,
    /// Since the reading before, so the first one has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Load {
    pub one: f32,
    pub five: f32,
    pub fifteen: f32,
}

/// In bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

/// In bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disk {
    pub mount: String,
    pub device: String,
    pub total: u64,
    pub used: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interface {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtu: Option<u32>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rx_per_second: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_per_second: Option<u64>,
    /// Each with its prefix, such as `10.0.0.2/24`; none when they could not be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Tcp,
    Udp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listening {
    pub protocol: Protocol,
    /// Address and port, such as `0.0.0.0:22`.
    pub local: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    /// Docker's word, such as `running`.
    pub state: String,
    /// Docker's text, such as `Up 2 hours`.
    pub status: String,
    #[serde(default)]
    pub ports: Vec<Port>,
    /// Thousandths of one CPU used since the reading before, so 1500 is one and a half. Left out for one
    /// that does not run, and on the first reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_millicores: Option<u32>,
    /// Without the file cache it can give back. Left out for one that does not run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    /// Bytes received and sent a second since the reading before, over all of its networks. Left out for one that
    /// does not run or shares the server's network or another container's, and on the first reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rx_per_second: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_per_second: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    /// The host address it is published on, if it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    pub private: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public: Option<u16>,
    pub protocol: String,
}

/// systemd's words for a service, such as `active` and `enabled`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub load: String,
    pub active: String,
    pub sub: String,
    /// What happens to it at boot, if it has a unit file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot: Option<String>,
}

pub fn decode(bytes: &[u8]) -> Result<Message, Error> {
    let message = parse(bytes)?;
    check(&message)?;
    Ok(message)
}

pub fn encode(message: &Message) -> Result<Vec<u8>, Error> {
    check(message)?;
    let bytes = serde_json::to_vec(message).map_err(invalid)?;
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(Error::new("api.message_too_large"));
    }
    Ok(bytes)
}

/// A report on its own, as the part of a Node that reads it hands it over.
pub fn decode_report(bytes: &[u8]) -> Result<Report, Error> {
    if bytes.len() > MAX_REPORT_BYTES {
        return Err(Error::new("api.message_too_large"));
    }
    let report = parse(bytes)?;
    check_report(&report)?;
    Ok(report)
}

pub fn encode_report(report: &Report) -> Result<Vec<u8>, Error> {
    check_report(report)?;
    let bytes = serde_json::to_vec(report).map_err(invalid)?;
    if bytes.len() > MAX_REPORT_BYTES {
        return Err(Error::new("api.message_too_large"));
    }
    Ok(bytes)
}

fn check(message: &Message) -> Result<(), Error> {
    match message {
        Message::Discovery { subject } => subject_claim(subject),
        Message::DiscoveryReport { report } => report.as_deref().map_or(Ok(()), check_report),
    }
}

// The names come from the server and are shown by a client.
fn name(field: &str, value: &str) -> Result<(), Error> {
    if value.len() > MAX_NAME_BYTES || value.chars().any(char::is_control) {
        return Err(invalid(format!("{field} is too long or holds a control character")));
    }
    Ok(())
}

fn check_report(report: &Report) -> Result<(), Error> {
    if report.disks.len() > MAX_DISKS
        || report.interfaces.len() > MAX_INTERFACES
        || report.listening.len() > MAX_LISTENING
        || report.problems.len() > MAX_DISKS
        || report.containers.as_ref().is_some_and(|all| all.len() > MAX_CONTAINERS)
        || report.services.as_ref().is_some_and(|all| all.len() > MAX_SERVICES)
    {
        return Err(invalid("too many entries"));
    }
    if let Some(host) = &report.host {
        for value in [&host.hostname, &host.os, &host.kernel].into_iter().flatten() {
            name("host", value)?;
        }
    }
    for disk in &report.disks {
        name("mount", &disk.mount)?;
        name("device", &disk.device)?;
    }
    for interface in &report.interfaces {
        name("interface", &interface.name)?;
        interface.mac.as_deref().map_or(Ok(()), |mac| name("mac", mac))?;
        if interface.addresses.len() > MAX_ADDRESSES {
            return Err(invalid("too many addresses"));
        }
        interface.addresses.iter().try_for_each(|address| name("address", address))?;
    }
    report.listening.iter().try_for_each(|socket| name("local", &socket.local))?;
    for container in report.containers.iter().flatten() {
        if container.ports.len() > MAX_PORTS {
            return Err(invalid("too many ports"));
        }
        let Container { id, name: called, image, state, status, ports, .. } = container;
        for value in [id, called, image, state, status] {
            name("container", value)?;
        }
        for port in ports {
            name("protocol", &port.protocol)?;
            port.ip.as_deref().map_or(Ok(()), |ip| name("ip", ip))?;
        }
    }
    for service in report.services.iter().flatten() {
        let Service { name: called, description, load, active, sub, boot } = service;
        for value in [called, description, load, active, sub].into_iter().chain(boot) {
            name("service", value)?;
        }
    }
    report.problems.iter().try_for_each(|problem| code_like("problem", problem))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtualization_is_optional_and_so_are_the_parts_that_may_be_unknown() {
        assert_eq!(decode_report(br#"{"at":1}"#).unwrap().virtualization, None);
        let sent = br#"{"at":1,"virtualization":{"kvm":true,"libvirt":false}}"#;
        let report = decode_report(sent).unwrap();
        assert_eq!(report.virtualization, Some(Virtualization { kvm: true, ..Virtualization::default() }));
        assert_eq!(decode_report(&encode_report(&report).unwrap()), Ok(report));
    }

    #[test]
    fn services_and_addresses_are_optional_bounded_and_checked() {
        // As a Node from before them sends it.
        let old = br#"{"at":1,"interfaces":[{"name":"eth0","rx_bytes":0,"tx_bytes":0}]}"#;
        let report = decode_report(old).unwrap();
        assert_eq!((&report.services, report.interfaces[0].addresses.len()), (&None, 0));

        let service = Service { name: "ssh.service".into(), ..Service::default() };
        let mut report = Report { services: Some(vec![service]), ..report };
        report.interfaces[0].addresses = vec!["10.0.0.2/24".into()];
        assert_eq!(decode_report(&encode_report(&report).unwrap()), Ok(report.clone()));

        report.interfaces[0].addresses = vec![String::new(); MAX_ADDRESSES + 1];
        assert!(encode_report(&report).is_err());
        report.interfaces[0].addresses = vec!["a\nb".into()];
        assert!(encode_report(&report).is_err());
        report.interfaces.clear();
        report.services = Some(vec![Service { description: "a\u{1b}b".into(), ..Service::default() }]);
        assert!(encode_report(&report).is_err());
    }
}
