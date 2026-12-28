//! Each environment's policy, applied to an operation.

use std::path::Path;

use porthmos_manifest::{Apply, Manifest, load};
use porthmos_ops::{Decision, DenyReason, Mode, Operation, Policy, Risk, Subject, Tier};

fn shop() -> Manifest {
    load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/valid/shop")).unwrap()
}

fn deploy() -> Operation {
    Operation::new(Subject::system(), "deploy", "web1", Risk::Execute)
}

fn decide(manifest: &Manifest, environment: &str, mode: Option<Mode>) -> Option<Decision> {
    manifest.decide(environment, &Policy::default(), deploy(), mode)
}

#[test]
fn each_of_the_three_environments_applies_its_policy() {
    let shop = shop();
    for (environment, expected) in
        [("dev", Decision::Allow), ("staging", Decision::NeedsConsent), ("prod", Decision::NeedsConsent)]
    {
        assert_eq!(decide(&shop, environment, Some(Mode::Allow)), Some(expected), "{environment}");
    }
    assert_eq!(decide(&shop, "qa", Some(Mode::Allow)), None);
}

#[test]
fn a_permissive_environment_does_not_raise_what_was_granted() {
    let shop = shop();
    let refused = Some(Decision::Deny(DenyReason::RiskNotPermitted));
    assert_eq!(decide(&shop, "dev", None), refused);
    assert_eq!(decide(&shop, "dev", Some(Mode::ReadOnly)), refused);
    assert_eq!(decide(&shop, "dev", Some(Mode::Ask)), Some(Decision::NeedsConsent));
    assert_eq!(decide(&shop, "dev", Some(Mode::Auto)), Some(Decision::NeedsConsent));

    let mut operation = deploy();
    operation.tier = Some(Tier::Prod);
    let decision = shop.decide("dev", &Policy::default(), operation, Some(Mode::Allow));
    assert_eq!(decision, Some(Decision::NeedsConsent));
}

#[test]
fn a_permissive_setting_cannot_weaken_production() {
    let mut shop = shop();
    // `load` refuses this; the fields are public, so deciding must not rely on that.
    let mut prod = shop.environments["prod"].clone();
    prod.apply = Apply::Auto;
    for name in ["prod", "production"] {
        shop.environments.insert(name.to_string(), prod.clone());
        assert_eq!(decide(&shop, name, Some(Mode::Allow)), Some(Decision::NeedsConsent), "{name}");
    }
}
