//! Who owns what is on a server, and how those resources hang together.

use porthmos_manifest::{Certainty, Inventory, Kind, ManifestId, Owner, Relation, ResourceRef};

fn id(environment: &str) -> ManifestId {
    ManifestId { project: "shop".into(), environment: environment.into(), name: "web".into() }
}

fn web(kind: Kind, name: &str) -> ResourceRef {
    ResourceRef { host: "web1".into(), kind, name: name.into() }
}

fn holding(kind: Kind, name: &str, owner: Owner) -> Inventory {
    let mut inventory = Inventory::default();
    inventory.record("web1", kind, [(name.to_string(), owner)]);
    inventory
}

fn refusal(inventory: &Inventory, target: &ResourceRef) -> Option<String> {
    inventory.may_change(target, &id("dev")).err().map(|error| error.code.to_string())
}

#[test]
fn only_what_porthmos_installed_for_this_entry_may_change() {
    let target = web(Kind::Container, "web");
    assert_eq!(refusal(&holding(Kind::Container, "web", Owner::Porthmos(id("dev"))), &target), None);
    for owner in [Owner::Discovered, Owner::Other, Owner::Unknown, Owner::Porthmos(id("prod"))] {
        let inventory = holding(Kind::Container, "web", owner.clone());
        assert_eq!(refusal(&inventory, &target).as_deref(), Some("resource.not_owned"), "{owner:?}");
    }
}

#[test]
fn a_free_name_may_be_taken_only_where_the_host_was_listed() {
    let inventory = holding(Kind::Container, "db", Owner::Other);
    assert_eq!(refusal(&inventory, &web(Kind::Container, "web")), None);
    assert_eq!(refusal(&inventory, &web(Kind::Route, "shop.example.com")).as_deref(), Some("resource.not_listed"));
    let elsewhere = ResourceRef { host: "web2".into(), ..web(Kind::Container, "web") };
    assert_eq!(refusal(&inventory, &elsewhere).as_deref(), Some("resource.not_listed"));
}

#[test]
fn a_host_name_in_another_spelling_is_the_same_resource() {
    let inventory = holding(Kind::Route, "Shop.Example.com.", Owner::Other);
    let target = web(Kind::Route, "shop.example.com");
    assert_eq!(refusal(&inventory, &target).as_deref(), Some("resource.not_owned"));
    assert_eq!(inventory.owner(&target), Some(&Owner::Other));
}

#[test]
fn two_owners_for_one_name_is_unknown() {
    let mut inventory = Inventory::default();
    let found = [Owner::Other, Owner::Porthmos(id("dev"))].map(|owner| ("web".to_string(), owner));
    inventory.record("web1", Kind::Container, found);
    assert_eq!(inventory.owner(&web(Kind::Container, "web")), Some(&Owner::Unknown));
}

#[test]
fn a_route_leads_to_its_container_and_certificate() {
    let route = web(Kind::Route, "shop.example.com");
    let container = web(Kind::Container, "web");
    let certificate = web(Kind::Certificate, "shop.example.com");
    let serves = Relation { from: route.clone(), to: container.clone(), certainty: Certainty::Confirmed };
    let secured = Relation { from: container.clone(), to: certificate.clone(), certainty: Certainty::Inferred };
    let back = Relation { from: certificate, to: route.clone(), certainty: Certainty::Inferred };
    let unrelated = Relation { from: web(Kind::Route, "other.example.com"), ..serves.clone() };

    let mut inventory = Inventory::default();
    for relation in [unrelated, secured.clone(), serves.clone(), back.clone()] {
        inventory.relate(relation);
    }
    assert_eq!(inventory.chain(&route), [&serves, &secured, &back]);
    assert_eq!(inventory.chain(&web(Kind::Route, "none.example.com")), Vec::<&Relation>::new());
}

#[test]
fn a_confirmed_relation_is_not_downgraded_by_a_guess() {
    let mut inventory = Inventory::default();
    let from = web(Kind::Route, "shop.example.com");
    let sure = Relation { from: from.clone(), to: web(Kind::Container, "web"), certainty: Certainty::Confirmed };
    inventory.relate(Relation { certainty: Certainty::Inferred, ..sure.clone() });
    inventory.relate(sure.clone());
    inventory.relate(Relation { certainty: Certainty::Inferred, ..sure.clone() });
    assert_eq!(inventory.chain(&from), [&sure]);
}
