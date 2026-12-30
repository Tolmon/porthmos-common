use porthmos_blueprint::{Blueprint, Step};

const SERVER: &str = include_str!("../blueprints/k3s-server.toml");
const AGENT: &str = include_str!("../blueprints/k3s-agent.toml");

fn commands(step: &Step) -> impl Iterator<Item = &String> {
    [&step.check, &step.action, &step.verify].into_iter().chain(&step.reverse)
}

fn step(text: &str, id: &str) -> Step {
    Blueprint::parse(text).unwrap().steps().iter().find(|step| step.id == id).unwrap().clone()
}

#[cfg(unix)]
#[test]
fn the_k3s_blueprints_load_and_their_commands_are_sh() {
    for text in [SERVER, AGENT] {
        for step in Blueprint::parse(text).unwrap().steps() {
            for line in commands(step) {
                let status = std::process::Command::new("sh").args(["-n", "-c", line]).status().unwrap();
                assert!(status.success(), "{}: {line}", step.id);
            }
        }
    }
}

#[test]
fn both_roles_pin_the_same_binary_and_check_what_they_download() {
    let binary = step(SERVER, "k3s-binary");
    assert_eq!(binary, step(AGENT, "k3s-binary"));
    // The checksums are repeated in three commands; a drifted copy would break idempotence or revert.
    let pins = |text: &str| text[..text.find("esac").unwrap()].to_owned();
    assert_eq!(pins(&binary.check), pins(&binary.action));
    assert_eq!(pins(&binary.check), pins(binary.reverse.as_deref().unwrap()));
    assert!(binary.action.find("sha256sum -c").unwrap() < binary.action.find("mv \"$t\"").unwrap());
}

#[test]
fn each_service_step_writes_checks_and_removes_the_same_unit() {
    for (text, id) in [(SERVER, "k3s-service"), (AGENT, "k3s-agent-service")] {
        let step = step(text, id);
        let want = |text: &str| text[..text.find("\nf=/etc/systemd/").unwrap()].to_owned();
        assert_eq!(want(&step.action), want(&step.check));
        assert_eq!(want(step.reverse.as_deref().unwrap()), want(&step.check));
    }
}

#[test]
fn the_agent_checks_its_join_settings_before_it_installs_anything() {
    assert_eq!(Blueprint::parse(AGENT).unwrap().steps()[0].id, "k3s-join-settings");
}

#[test]
fn the_firewall_step_reads_the_node_file_alike_and_opens_only_the_ports_of_the_role() {
    let (server, agent) = (step(SERVER, "k3s-firewall"), step(AGENT, "k3s-firewall"));
    let reader = |text: &str| text[..text.find("\nwant()").unwrap()].to_owned();
    for step in [&server, &agent] {
        assert_eq!(reader(&step.check), reader(&server.check));
        assert_eq!(reader(&step.action), reader(&server.check));
        // Every rule for a port names a listed source: nothing is opened to all addresses.
        assert!(step.action.contains("allow from $a to any port $p"));
        assert!(!step.action.contains("ufw allow"));
    }
    assert!(server.action.contains("set -- '6443 proto tcp' '8472 proto udp' '10250 proto tcp'"));
    assert!(agent.action.contains("set -- '8472 proto udp' '10250 proto tcp'"));
    // An agent can join only once the server lets it in, so the rules come before the services.
    for (text, service) in [(SERVER, "k3s-service"), (AGENT, "k3s-agent-service")] {
        let ids: Vec<_> = Blueprint::parse(text).unwrap().steps().iter().map(|step| step.id.clone()).collect();
        let at = |id: &str| ids.iter().position(|found| found == id).unwrap();
        assert!(at("k3s-firewall") < at(service));
    }
}
