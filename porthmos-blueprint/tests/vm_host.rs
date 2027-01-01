use porthmos_blueprint::{Blueprint, VM_HOST};

#[cfg(unix)]
#[test]
fn the_vm_host_blueprint_loads_and_its_commands_are_sh() {
    for step in Blueprint::parse(VM_HOST).unwrap().steps() {
        for line in [&step.check, &step.action, &step.verify].into_iter().chain(&step.reverse) {
            let status = std::process::Command::new("sh").args(["-n", "-c", line]).status().unwrap();
            assert!(status.success(), "{}: {line}", step.id);
        }
    }
}

/// The hook script is repeated in two commands, the pins in two; a drifted copy would break idempotence.
#[test]
fn the_repeated_parts_agree() {
    let blueprint = Blueprint::parse(VM_HOST).unwrap();
    let [group, _, _, image] = blueprint.steps() else { panic!("four steps") };
    let head = |text: &str| text[..text.find("\nhook=").unwrap()].to_owned();
    assert_eq!(head(&group.check), head(&group.action));
    for pin in image.check.split_whitespace().filter(|word| word.starts_with("sum=")) {
        assert_eq!(pin.len(), "sum=".len() + 64);
        assert!(image.action.contains(pin), "{pin}");
    }
    // The file is named for the build it holds, so that a newer pin never lands on an older image.
    let build = image.action.split("/trixie/").nth(1).unwrap().split('/').next().unwrap();
    let file = format!("debian-13-{build}.raw");
    for line in [&image.check, &image.action, &image.verify] {
        assert!(line.contains(&file), "{file}");
    }
}

/// What the blueprint must never do. `usermod -aG`, `adduser <user> libvirt` and the disk tools would appear here.
#[test]
fn it_adds_no_member_and_touches_no_disk() {
    for step in Blueprint::parse(VM_HOST).unwrap().steps() {
        for line in [&step.check, &step.action, &step.verify].into_iter().chain(&step.reverse) {
            for never in ["usermod", "adduser", "gpasswd -a", "vgcreate", "pvcreate", "lvcreate", "mkfs", "wipefs"] {
                assert!(!line.contains(never), "{}: {never}", step.id);
            }
        }
    }
}
