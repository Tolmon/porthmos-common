use serde_json::Value;

use crate::Subject;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Dev,
    Staging,
    Prod,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Read,
    Execute,
}

/// Declared by the tool, not guessed from the command text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Privilege {
    #[default]
    Normal,
    Root,
}

/// One request, built at an entry point and passed down by value.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    pub subject: Subject,
    pub name: String,
    /// The connection the operation touches, for now just its name (`web-1`).
    pub resource: String,
    pub risk: Risk,
    pub privilege: Privilege,
    pub tier: Option<Tier>,
    pub args: Value,
}

impl Operation {
    pub fn new(subject: Subject, name: impl Into<String>, resource: impl Into<String>, risk: Risk) -> Self {
        Self {
            subject,
            name: name.into(),
            resource: resource.into(),
            risk,
            privilege: Privilege::Normal,
            tier: None,
            args: Value::Null,
        }
    }
}
