use porthmos_blueprint::Blueprint;

const SSH_CA: &str = include_str!("../blueprints/ssh-ca.toml");

#[cfg(unix)]
#[test]
fn the_ssh_ca_blueprint_loads_and_its_commands_are_sh() {
    for step in Blueprint::parse(SSH_CA).unwrap().steps() {
        for line in [&step.check, &step.action, &step.verify].into_iter().chain(&step.reverse) {
            let status = std::process::Command::new("sh").args(["-n", "-c", line]).status().unwrap();
            assert!(status.success(), "{}: {line}", step.id);
        }
    }
}
