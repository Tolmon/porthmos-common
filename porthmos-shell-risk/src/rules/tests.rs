use super::*;

fn rules(allow: &[&str], deny: &[&str]) -> CommandRules {
    let owned = |list: &[&str]| list.iter().map(|rule| rule.to_string()).collect();
    CommandRules { allow: owned(allow), deny: owned(deny) }
}

#[test]
fn a_star_stands_for_anything_and_a_trailing_one_for_nothing_too() {
    let listed = rules(&["df -h", "systemctl status *", "journalctl * -n *"], &[]);
    for command in ["df -h", "  df   -h ", "systemctl status", "systemctl status nginx", "journalctl -u web -n 50"] {
        assert_eq!(listed.judge(command), Ruling::Allowed, "{command}");
    }
    for command in ["df", "df -h /", "systemctl statusx", "systemctl restart nginx", "journalctl -u web"] {
        assert_eq!(listed.judge(command), Ruling::Unlisted, "{command}");
    }
}

#[test]
fn every_part_of_a_command_must_be_allowed() {
    let listed = rules(&["uptime", "df *", "grep *"], &[]);
    for command in ["uptime; df -h", "df -h | grep sda", "uptime && df >/dev/null", "df -h 2>&1"] {
        assert_eq!(listed.judge(command), Ruling::Allowed, "{command}");
    }
    for command in [
        "uptime; id",
        "uptime && rm x",
        "df | sh",
        "uptime\nid",
        "uptime & id",
        "df $(id)",
        "df `id`",
        "df \"$(id)\"",
        "df $HOME",
        "df /*",
        "df {a,b}",
        "df > /etc/passwd",
        "df >> log",
        "df >& log",
        "df > 1x",
        "grep x < /etc/shadow",
        "grep x <<EOF",
        "PATH=/tmp uptime",
        "sudo uptime",
        "/tmp/uptime",
        "uptime 'unclosed",
        "",
        "# uptime",
    ] {
        assert_eq!(listed.judge(command), Ruling::Unlisted, "{command:?}");
    }
}

#[test]
fn a_denied_command_is_found_behind_prefixes_paths_and_shells() {
    let listed = rules(&["*"], &["reboot", "rm *", "systemctl stop *"]);
    for command in [
        "reboot",
        "rm -rf /tmp/x",
        "/bin/rm x",
        "sudo rm x",
        "sudo -u root rm x",
        "sudo --unknown rm x",
        "nohup nice -n 5 reboot",
        "env A=1 reboot",
        "A=1 reboot",
        "uptime; rm x",
        "uptime | xargs rm",
        "if true; then reboot; fi",
        "sh -c 'rm x'",
        "sudo bash -lc 'uptime; reboot'",
        "'r'm x",
        "\\rm x",
        "sudo systemctl stop nginx",
    ] {
        assert_eq!(listed.judge(command), Ruling::Denied, "{command}");
    }
    for command in ["grep reboot /var/log/syslog", "echo 'rm x'", "systemctl status nginx", "rmdir x"] {
        assert_ne!(listed.judge(command), Ruling::Denied, "{command}");
    }
}

#[test]
fn no_rules_change_nothing() {
    assert_eq!(CommandRules::default().judge("uptime"), Ruling::Unlisted);
    assert_eq!(rules(&["", "   "], &["", " "]).judge("uptime"), Ruling::Unlisted);
}

#[test]
fn commands_that_only_report_the_state_of_the_machine_count_as_read_only() {
    for command in [
        "df -h /",
        "uptime",
        "hostname",
        "ls -la /var/log",
        "ps aux | grep nginx",
        "ps aux | head -20",
        "ss -tlnp | wc -l",
        "systemctl status nginx",
        "ip addr show",
        "docker ps",
        "free -m; df -h",
    ] {
        assert!(is_read_only(command), "{command}");
    }
}

#[test]
fn anything_that_reads_files_writes_expands_or_changes_something_is_not_read_only() {
    for command in [
        "cat /etc/passwd",
        "tail -f /var/log/syslog",
        "ls > /etc/x",
        "ls $HOME",
        "ls `id`",
        "FOO=1 ls",
        "/tmp/evil/ls",
        "ps aux | grep nginx /etc/shadow",
        "ps aux | tail -f",
        "ip addr add 10.0.0.1/24 dev eth0",
        "systemctl restart nginx",
        "docker rm web",
        "df; rm x",
        "sort -o /etc/x",
        "grep password /etc/shadow",
        "",
    ] {
        assert!(!is_read_only(command), "{command:?}");
    }
}

// Per program: what it may be given, and what writes, runs, changes something or reads a named file.
#[test]
fn each_program_accepts_only_its_listed_shapes() {
    let cases: &[(&[&str], &[&str])] = &[
        (&["ls -lah --color=auto /etc", "ls -o"], &["ls --hyperlink=x", "ls --unknown"]),
        (&["df -hT", "df -t ext4 /"], &["df --sync", "df --output=source"]),
        (
            &["du -sh /var", "du -d 1 /", "du --max-depth=1"],
            &["du --files0-from=/etc/shadow", "du -X /etc/shadow", "du --exclude-from=x"],
        ),
        (&["free -h"], &["free -s 1", "free x"]),
        (&["uptime -p"], &["uptime x"]),
        (
            &["hostname -I", "hostname -f"],
            &["hostname evil", "hostname -F /etc/x", "hostname --file=x", "hostname -b x"],
        ),
        (&["whoami"], &["whoami x"]),
        (&["id -u root"], &["id --context"]),
        (&["uname -a"], &["uname x"]),
        (&["pwd -P"], &["pwd x"]),
        (
            &["date", "date -u +%F", "date -d yesterday", "date -Iu", "date --date=now +%s"],
            &[
                "date -f /etc/shadow",
                "date --file=/etc/shadow",
                "date -uf /etc/shadow",
                "date -s 2000-01-01",
                "date --set=2000-01-01",
                "date --s=2000-01-01",
                "date 010100002030",
                "date '010100002030'>&1",
                "date \\010100002030>&1",
                "date -d -s",
                "date -r /root/x",
            ],
        ),
        (
            &["ps", "ps aux", "ps -ef", "ps -aux", "ps -eo pid,cmd --sort=-%cpu", "ps -p 1", "ps -u root", "ps auxww"],
            &["ps e", "ps auxe", "ps eww", "ps -aue", "ps -ue", "ps -p 1 e", "ps --unknown"],
        ),
        (&["lsblk -f", "lsblk -o NAME,SIZE /dev/sda"], &["lsblk --sysroot=/x", "lsblk -x"]),
        (&["stat -c %s /etc/passwd"], &["stat --cached=never x"]),
        (
            &["ss -tlnp", "ss -tn state established", "ss -f inet"],
            &[
                "ss -K dst 10.0.0.1",
                "ss -tK",
                "ss --kill",
                "ss -D /etc/x",
                "ss --diag=/etc/x",
                "ss -F /etc/shadow",
                "ss -N x",
                "ss dst x -K",
            ],
        ),
        (&["netstat -tlnp"], &["netstat -c"]),
        (&["lscpu -J"], &["lscpu -s /x", "lscpu --sysroot=/x"]),
        (
            &["ip a", "ip -br addr show dev eth0", "ip r", "ip route list table all", "ip r get 1.1.1.1", "ip -s link"],
            &[
                "ip r d default",
                "ip a f dev eth0",
                "ip l s eth0 mtu 68",
                "ip r a default via 10.0.0.1",
                "ip link del x",
                "ip -b /etc/shadow",
                "ip -batch /etc/shadow",
                "ip -n ns a",
                "ip netns exec x sh",
                "ip -all netns exec reboot",
                "ip a get",
                "ip",
            ],
        ),
        (
            &["systemctl status nginx --no-pager", "systemctl list-units --type=service --state=failed"],
            &[
                "systemctl show nginx",
                "systemctl show-environment",
                "systemctl status -H root@x",
                "systemctl status --host=x",
                "systemctl status -M x",
                "systemctl list-unit-files --root=/x",
                "systemctl cat nginx",
            ],
        ),
        (
            &["docker ps -a", "docker ps -n 5 --no-trunc", "docker images nginx", "docker version"],
            &["docker -H tcp://x ps", "docker inspect x", "docker logs x", "docker ps --config=x"],
        ),
        (&["ls | head -n 5", "ls | head -20"], &["ls | head 5", "ls | head /etc/shadow", "ls | head -n 5 /etc/shadow"]),
        (&["ls | tail -n +2"], &["ls | tail -F x", "ls | tail --follow", "ls | tail +2"]),
        (&["ls | wc -l"], &["ls | wc --files0-from=/etc/shadow", "ls | wc /etc/shadow"]),
        (
            &["ls | sort -rn -k 2", "ls | sort -t: -k1"],
            &[
                "ls | sort -o/root/.ssh/authorized_keys",
                "ls | sort -o~/x",
                "ls | sort -ro x",
                "ls | sort --out=x",
                "ls | sort --compress-program=/tmp/x -S 1",
                "ls | sort -T /x",
                "ls | sort --files0-from=x",
                "ls | sort --random-source=/etc/shadow -R",
                "ls | sort 5",
                "sort",
            ],
        ),
        (&["ls | uniq -c"], &["ls | uniq 1 2", "ls | uniq - /etc/x"]),
        (
            &["ps | grep nginx", "ps | grep -i -e nginx", "ps | grep -enginx", "ps | grep -A 3 x", "ps | grep -v -c x"],
            &[
                "ps | grep -r password",
                "ps | grep -R x",
                "ps | grep --file=/etc/shadow x",
                "ps | grep -f /etc/shadow",
                "ps | grep -e x /etc/shadow",
                "ps | grep -Ae x /etc/shadow",
                "ps | grep -m 1 x /etc/shadow",
                "ps | grep --recursive x",
                "ps | grep -d recurse x",
                "ps | grep -- x /etc/shadow",
                "grep x",
            ],
        ),
    ];
    for (allowed, refused) in cases {
        for command in *allowed {
            assert!(is_read_only(command), "{command}");
        }
        for command in *refused {
            assert!(!is_read_only(command), "{command}");
        }
    }
}

#[test]
fn text_the_shell_and_the_lexer_could_read_differently_is_refused() {
    for command in ["ps | grep x { df /etc/shadow", "ls | sort { ls", "ls\r-l", "ls \u{b}x", "ls '{x}'"] {
        assert!(!is_read_only(command), "{command:?}");
    }
}
