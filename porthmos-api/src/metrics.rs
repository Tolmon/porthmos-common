//! What a Node recorded about its server over time. Sent only to a Node that advertises `CAPABILITY`, after
//! `hello`, one question and one page per connection. A set of its own, like `crate::discovery`.

use porthmos_error::Error;
use porthmos_ops::Subject;
use serde::{Deserialize, Serialize};

use crate::{
    MAX_MESSAGE_BYTES,
    discovery::{Disk, MAX_NAME_BYTES, Memory},
    invalid, parse, subject_claim,
};

/// The capability a Node advertises when it answers `metrics`.
pub const CAPABILITY: &str = "metrics";
/// The most samples in one page. A page may hold fewer, to fit in a message.
pub const MAX_SAMPLES: usize = 512;
/// Of one sample. A Node leaves the rest out and says so in `truncated`.
pub const MAX_SAMPLE_DISKS: usize = 16;
pub const MAX_SAMPLE_INTERFACES: usize = 16;
pub const MAX_SAMPLE_CONTAINERS: usize = 64;
pub const MAX_SAMPLE_SERIES: usize = 32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// The samples from `from` to `to`, both included, in milliseconds since the Unix epoch. A Node may keep
    /// older days at a coarser stretch (an hour), so samples can be further apart there.
    Metrics {
        /// As in `Asking`.
        subject: Subject,
        from: u64,
        to: u64,
        /// In milliseconds: one sample for each such stretch, its `at` the stretch's start (a multiple of
        /// `step`, so it can be before `from`), averaged as a `Sample` is. Left out, the samples as recorded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<u64>,
    },
    /// The answer to `metrics`.
    MetricsPage {
        /// Oldest first, at most `MAX_SAMPLES`.
        samples: Vec<Sample>,
        /// Ask again with this as `from` for the rest; left out when there is no more.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<u64>,
    },
}

/// One stretch of time on a server. CPU and traffic are averages over it, the rest is as last read. A figure
/// that could not be read is left out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// When the stretch began, in milliseconds since the Unix epoch.
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_percent: Option<f32>,
    /// Over one minute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Memory>,
    #[serde(default)]
    pub disks: Vec<Disk>,
    #[serde(default)]
    pub interfaces: Vec<Traffic>,
    /// Left out when Docker could not be asked; empty when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub containers: Option<Vec<ContainerState>>,
    /// What the server's own Prometheus endpoints said, as far as the owner asked for it: the last reading of
    /// the stretch, never averaged, as a counter must not be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<Series>,
    /// Some entries did not fit.
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Series {
    /// Where it was read, such as `127.0.0.1:9100/metrics`.
    pub endpoint: String,
    /// The metric's name with its labels, as the endpoint wrote them: `up{job="node"}`.
    pub name: String,
    pub value: f64,
}

/// One reading of the endpoints, as the part of a Node that reads them hands it over.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scrape {
    pub series: Vec<Series>,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Traffic {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rx_per_second: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_per_second: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerState {
    pub name: String,
    /// Docker's word, such as `running`.
    pub state: String,
    /// Thousandths of one CPU, averaged over the stretch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_millicores: Option<u32>,
    /// Without the file cache it can give back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    /// Bytes received and sent a second over all of its networks, averaged over the stretch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rx_per_second: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_per_second: Option<u64>,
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

pub fn decode_scrape(bytes: &[u8]) -> Result<Scrape, Error> {
    let scrape: Scrape = parse(bytes)?;
    check_series(&scrape.series)?;
    Ok(scrape)
}

pub fn encode_scrape(scrape: &Scrape) -> Result<Vec<u8>, Error> {
    check_series(&scrape.series)?;
    let bytes = serde_json::to_vec(scrape).map_err(invalid)?;
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(Error::new("api.message_too_large"));
    }
    Ok(bytes)
}

fn check_series(series: &[Series]) -> Result<(), Error> {
    if series.len() > MAX_SAMPLE_SERIES {
        return Err(invalid("too many series"));
    }
    for one in series {
        // JSON has no other numbers.
        if !one.value.is_finite() {
            return Err(invalid("a value is not a number"));
        }
        check_name(&one.endpoint)?;
        check_name(&one.name)?;
    }
    Ok(())
}

// The names come from the server and are shown by a client.
fn check_name(name: &str) -> Result<(), Error> {
    if name.len() > MAX_NAME_BYTES || name.chars().any(char::is_control) {
        return Err(invalid("a name is too long or holds a control character"));
    }
    Ok(())
}

fn check(message: &Message) -> Result<(), Error> {
    match message {
        Message::Metrics { subject, from, to, step } => {
            if from > to {
                return Err(invalid("from is after to"));
            }
            if *step == Some(0) {
                return Err(invalid("a step is not zero"));
            }
            subject_claim(subject)
        }
        Message::MetricsPage { samples, next } => {
            if samples.len() > MAX_SAMPLES {
                return Err(invalid("too many samples"));
            }
            // Out of order, or not before its own cursor, would make a client repeat or skip samples.
            let past = samples.last().zip(*next).is_some_and(|(last, next)| next <= last.at);
            if past || !samples.is_sorted_by(|a, b| a.at < b.at) {
                return Err(invalid("at does not rise up to next"));
            }
            samples.iter().try_for_each(check_sample)
        }
    }
}

fn check_sample(sample: &Sample) -> Result<(), Error> {
    let containers = sample.containers.as_deref().unwrap_or_default();
    if sample.disks.len() > MAX_SAMPLE_DISKS
        || sample.interfaces.len() > MAX_SAMPLE_INTERFACES
        || containers.len() > MAX_SAMPLE_CONTAINERS
    {
        return Err(invalid("too many entries"));
    }
    let disks = sample.disks.iter().flat_map(|disk| [&disk.mount, &disk.device]);
    let interfaces = sample.interfaces.iter().map(|interface| &interface.name);
    let containers = containers.iter().flat_map(|container| [&container.name, &container.state]);
    disks.chain(interfaces).chain(containers).try_for_each(|name| check_name(name))?;
    check_series(&sample.series)
}
