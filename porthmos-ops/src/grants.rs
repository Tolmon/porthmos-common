use std::collections::BTreeMap;

use crate::{CommandRules, Mode, Subject};

/// What one role may do: the loosest mode it allows (a ceiling) and the command rules that go with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub mode: Mode,
    pub rules: CommandRules,
}

/// Role name to grant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grants(pub BTreeMap<String, Grant>);

pub fn mode_word(mode: Mode) -> &'static str {
    match mode {
        Mode::ReadOnly => "read-only",
        Mode::Ask => "ask",
        Mode::Auto => "auto",
        Mode::Allow => "allow",
    }
}

pub fn parse_mode(text: &str) -> Option<Mode> {
    [Mode::ReadOnly, Mode::Ask, Mode::Auto, Mode::Allow]
        .into_iter()
        .find(|mode| mode_word(*mode) == text.trim().to_lowercase())
}

fn looseness(mode: Mode) -> u8 {
    match mode {
        Mode::ReadOnly => 0,
        Mode::Ask => 1,
        Mode::Auto => 2,
        Mode::Allow => 3,
    }
}

pub fn stricter(first: Mode, second: Mode) -> Mode {
    if looseness(first) <= looseness(second) { first } else { second }
}

pub fn looser(first: Mode, second: Mode) -> Mode {
    if looseness(first) >= looseness(second) { first } else { second }
}

impl Grants {
    /// The loosest of the grants of every role the subject holds: roles add up, so holding one more role
    /// never removes power (a union, as Kubernetes, Vault, AWS and Teleport do). No role means read-only; a
    /// role with no grant (removed or misspelled) counts as always ask, which never loosens another role.
    pub fn ceiling(&self, subject: &Subject) -> Mode {
        subject
            .roles
            .iter()
            .map(|role| self.0.get(role).map_or(Mode::Ask, |grant| grant.mode))
            .reduce(looser)
            .unwrap_or(Mode::ReadOnly)
    }

    /// The command rules of every role the subject holds, added together. A deny in any role wins over an
    /// allow in another, because `CommandRules::judge` checks the deny list first.
    pub fn rules_for(&self, subject: &Subject) -> CommandRules {
        let mut merged = CommandRules::default();
        for grant in subject.roles.iter().filter_map(|role| self.0.get(role)) {
            for pattern in &grant.rules.allow {
                if !merged.allow.contains(pattern) {
                    merged.allow.push(pattern.clone());
                }
            }
            for pattern in &grant.rules.deny {
                if !merged.deny.contains(pattern) {
                    merged.deny.push(pattern.clone());
                }
            }
        }
        merged
    }

    /// The mode a call really runs in: the one asked for, held under the ceiling. `None` stays read-only.
    pub fn effective(&self, subject: &Subject, requested: Option<Mode>) -> Option<Mode> {
        requested.map(|mode| stricter(mode, self.ceiling(subject)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SubjectKind;

    fn grants() -> Grants {
        let grant = |mode| Grant { mode, rules: CommandRules::default() };
        Grants(BTreeMap::from([("owner".into(), grant(Mode::Allow)), ("web".into(), grant(Mode::Auto))]))
    }

    fn holding(roles: &[&str]) -> Subject {
        Subject::new(SubjectKind::Agent, "ops").with_roles(roles.iter().copied())
    }

    #[test]
    fn a_policy_only_ever_makes_the_mode_stricter() {
        assert_eq!(stricter(Mode::Allow, Mode::Auto), Mode::Auto);
        assert_eq!(stricter(Mode::Ask, Mode::Allow), Mode::Ask);
        assert_eq!(stricter(Mode::Auto, Mode::Auto), Mode::Auto);
    }

    #[test]
    fn the_ceiling_is_the_loosest_of_the_roles_held() {
        assert_eq!(grants().ceiling(&holding(&["web"])), Mode::Auto);
        assert_eq!(grants().ceiling(&holding(&["owner", "web"])), Mode::Allow);
        assert_eq!(grants().ceiling(&holding(&["web", "owner"])), Mode::Allow);
    }

    #[test]
    fn holding_one_more_role_never_removes_power() {
        let one = grants().ceiling(&holding(&["owner"]));
        let more = grants().ceiling(&holding(&["owner", "web", "Misspelled"]));
        assert_eq!(one, Mode::Allow);
        assert_eq!(more, Mode::Allow);
    }

    #[test]
    fn rules_add_up_and_a_deny_in_any_role_wins() {
        let rules = |allow: &[&str], deny: &[&str]| CommandRules {
            allow: allow.iter().map(|text| text.to_string()).collect(),
            deny: deny.iter().map(|text| text.to_string()).collect(),
        };
        let grant = |rules| Grant { mode: Mode::Allow, rules };
        let grants = Grants(BTreeMap::from([
            ("deployer".into(), grant(rules(&["systemctl restart *"], &[]))),
            ("safety".into(), grant(rules(&[], &["systemctl restart nginx"]))),
        ]));
        let both = grants.rules_for(&holding(&["deployer", "safety"]));
        assert_eq!(both.judge("systemctl restart web"), crate::Ruling::Allowed);
        assert_eq!(both.judge("systemctl restart nginx"), crate::Ruling::Denied);
        assert_eq!(grants.rules_for(&holding(&["deployer"])).judge("systemctl restart nginx"), crate::Ruling::Allowed);
    }

    #[test]
    fn no_role_is_read_only_and_a_role_without_a_grant_asks() {
        assert_eq!(grants().ceiling(&holding(&[])), Mode::ReadOnly);
        assert_eq!(grants().ceiling(&holding(&["Web"])), Mode::Ask);
        assert_eq!(Grants::default().ceiling(&holding(&["web"])), Mode::Ask);
    }

    #[test]
    fn the_requested_mode_never_goes_above_the_ceiling() {
        let web = holding(&["web"]);
        assert_eq!(grants().effective(&web, Some(Mode::Allow)), Some(Mode::Auto));
        assert_eq!(grants().effective(&web, Some(Mode::Ask)), Some(Mode::Ask));
        assert_eq!(grants().effective(&web, None), None);
    }

    #[test]
    fn modes_parse_from_their_words() {
        assert_eq!(parse_mode(" Read-Only "), Some(Mode::ReadOnly));
        assert_eq!(parse_mode("loud"), None);
    }
}
