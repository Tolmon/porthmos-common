use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectKind {
    User,
    Agent,
    ApiClient,
    System,
}

/// Who is asking. Every operation carries one; nothing below reads global state to find out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subject {
    pub kind: SubjectKind,
    /// Stable: a user name, a key fingerprint, an agent name.
    pub id: String,
    /// The user an agent or client acts for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
    /// The device certificate, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Role names, resolved by the caller from certificate principals.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
}

/// The role of the person who owns the machine the app runs on. Its grant is the desktop's to define.
pub const OWNER_ROLE: &str = "owner";

impl Subject {
    pub fn user(id: impl Into<String>) -> Self {
        Self::new(SubjectKind::User, id)
    }

    pub fn agent(id: impl Into<String>) -> Self {
        Self::new(SubjectKind::Agent, id)
    }

    pub fn system() -> Self {
        Self::new(SubjectKind::System, "system")
    }

    pub fn new(kind: SubjectKind, id: impl Into<String>) -> Self {
        Self { kind, id: id.into(), on_behalf_of: None, device: None, roles: Vec::new() }
    }

    pub fn with_roles<S: Into<String>>(mut self, roles: impl IntoIterator<Item = S>) -> Self {
        self.roles = roles.into_iter().map(Into::into).collect();
        self
    }

    pub fn on_behalf_of(mut self, user: impl Into<String>) -> Self {
        self.on_behalf_of = Some(user.into());
        self
    }

    pub fn on_device(mut self, device: impl Into<String>) -> Self {
        self.device = Some(device.into());
        self
    }

    /// The readable form the audit log keeps: `user:ann`, `agent:ops`, `api_client:key1`, `system:app`.
    pub fn label(&self) -> String {
        let kind = match self.kind {
            SubjectKind::User => "user",
            SubjectKind::Agent => "agent",
            SubjectKind::ApiClient => "api_client",
            SubjectKind::System => "system",
        };
        format!("{kind}:{}", self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_names_kind_and_id() {
        assert_eq!(Subject::agent("ops").label(), "agent:ops");
        assert_eq!(Subject::system().label(), "system:system");
        assert_eq!(Subject::user("ann").label(), "user:ann");
        assert_eq!(Subject::new(SubjectKind::ApiClient, "ab12").label(), "api_client:ab12");
    }

    #[test]
    fn a_bare_subject_serializes_without_the_empty_parts() {
        let bare = Subject::new(SubjectKind::User, "ann");
        assert_eq!(serde_json::to_string(&bare).unwrap(), r#"{"kind":"user","id":"ann"}"#);
        let full = Subject::new(SubjectKind::Agent, "ops").on_behalf_of("ann").on_device("laptop").with_roles(["web"]);
        let back: Subject = serde_json::from_str(&serde_json::to_string(&full).unwrap()).unwrap();
        assert_eq!(back, full);
    }
}
