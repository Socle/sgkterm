// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The options of `ssh_config` files SGKterm applies, on invented files.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use sgkterm_core::{
    i18n::Language,
    ssh::{Defaults, Delegation, Hop, Method, RouteError, SshConfig, route},
};

struct Home {
    folder: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join(".ssh")).unwrap();
        Self { folder }
    }

    fn path(&self) -> &Path {
        self.folder.path()
    }

    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.path().join(".ssh").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    fn config(&self) -> SshConfig {
        SshConfig::load(&self.path().join(".ssh/config"), self.path()).unwrap()
    }

    fn defaults(&self) -> Defaults {
        Defaults {
            user: "local".to_owned(),
            home: self.path().to_path_buf(),
            agent: Some(PathBuf::from("/run/agent")),
            config: self.config(),
            delegation: Delegation::Never,
            directory: Default::default(),
            directory_user: None,
            catalog: Default::default(),
        }
    }
}

/// A home whose configuration is `content`.
fn home(content: &str) -> Home {
    let home = Home::new();
    home.write("config", content);
    home
}

fn hops(content: &str, server: &str) -> Vec<Hop> {
    route(server, "", "", &home(content).defaults()).unwrap()
}

fn target(content: &str, server: &str) -> Hop {
    hops(content, server).pop().unwrap()
}

fn accounts(hops: &[Hop]) -> Vec<String> {
    hops.iter().map(Hop::account).collect()
}

#[test]
fn an_alias_stands_for_its_address_account_and_port() {
    let config = "Host web\n  HostName web.sgkterm.test\n  User deploy\n  Port 2222\n";
    let hop = target(config, "web");
    assert_eq!(hop.account(), "deploy@web.sgkterm.test:2222");
    assert_eq!(hop.alias.as_deref(), Some("web"));
    // What is typed wins over the file.
    let hop = target(config, "root@web:2200");
    assert_eq!(hop.account(), "root@web.sgkterm.test:2200");
}

#[test]
fn a_server_the_file_does_not_name_is_left_alone() {
    let hop = target("Host web\n  User deploy\n", "other.sgkterm.test");
    assert_eq!(hop.account(), "local@other.sgkterm.test");
    assert_eq!(hop.alias, None);
}

#[test]
fn the_first_value_found_wins() {
    let config = "User early\n\
                  Host web\n  User later\n  Port 2001\n\
                  Host web\n  Port 2002\n\
                  Host *\n  Port 2003\n  HostName %h.sgkterm.test\n";
    assert_eq!(
        target(config, "web").account(),
        "early@web.sgkterm.test:2001"
    );
    assert_eq!(target(config, "db").account(), "early@db.sgkterm.test:2003");
}

#[test]
fn patterns_choose_their_servers_and_exceptions() {
    let config = "Host *.sgkterm.test !gate.sgkterm.test web?\n  User matched\n";
    for server in ["a.sgkterm.test", "web1"] {
        assert_eq!(target(config, server).user, "matched", "{server}");
    }
    for server in ["gate.sgkterm.test", "web12", "other"] {
        assert_eq!(target(config, server).user, "local", "{server}");
    }
}

#[test]
fn reads_the_ways_of_writing_a_line() {
    let config = "# a comment\n\n\
                  host=web\n\
                  \tHOSTNAME = web.sgkterm.test\n\
                  user=\"deploy\"  # who\n\
                  IdentityFile \"~/keys/with space\"\n";
    let hop = target(config, "web");
    assert_eq!(hop.account(), "deploy@web.sgkterm.test");
    assert!(hop.identity_files[0].ends_with("keys/with space"));
}

#[test]
fn named_key_files_replace_the_usual_ones() {
    let config = "Host web\n\
                  IdentityFile ~/keys/%h-%r\n\
                  IdentityFile %d/keys/100%%\n\
                  IdentityFile relative\n\
                  User deploy\n";
    let home = home(config);
    let hop = route("web", "", "", &home.defaults()).unwrap().remove(0);
    assert_eq!(
        hop.identity_files,
        ["keys/web-deploy", "keys/100%", "relative"].map(|path| home.path().join(path))
    );
    assert!(!hop.identities_only);
    // Without any, the usual files are tried.
    assert_eq!(target("Host web\n", "web").identity_files.len(), 3);
}

#[test]
fn only_the_named_identities_when_asked() {
    assert!(target("IdentitiesOnly yes\n", "web").identities_only);
    assert!(!target("IdentitiesOnly no\n", "web").identities_only);
}

#[test]
fn the_agent_may_be_chosen() {
    let agent = |value: &str| target(&format!("IdentityAgent {value}\n"), "web").agent;
    assert_eq!(agent("none"), None);
    assert_eq!(agent("SSH_AUTH_SOCK"), Some(PathBuf::from("/run/agent")));
    assert_eq!(agent("/run/other"), Some(PathBuf::from("/run/other")));
    assert_eq!(target("", "web").agent, Some(PathBuf::from("/run/agent")));
    let home = home("IdentityAgent ~/agents/%h\n");
    let hop = route("web", "", "", &home.defaults()).unwrap().remove(0);
    assert_eq!(hop.agent, Some(home.path().join("agents/web")));
}

const CHAIN: &str = "Host gate\n  HostName gate.sgkterm.test\n  User door\n\
                     Host middle\n  HostName middle.sgkterm.test\n  ProxyJump gate\n\
                     Host inner\n  HostName inner.sgkterm.test\n  ProxyJump middle\n\
                     Host far\n  ProxyJump gate,jump@other.sgkterm.test:2022\n\
                     Host direct\n  ProxyJump none\n  ProxyJump gate\n";

#[test]
fn jump_hosts_are_followed_through_the_file() {
    assert_eq!(
        accounts(&hops(CHAIN, "inner")),
        [
            "door@gate.sgkterm.test",
            "local@middle.sgkterm.test",
            "local@inner.sgkterm.test"
        ]
    );
    assert_eq!(
        accounts(&hops(CHAIN, "far")),
        [
            "door@gate.sgkterm.test",
            "jump@other.sgkterm.test:2022",
            "local@far"
        ]
    );
    assert_eq!(hops(CHAIN, "direct").len(), 1);
}

#[test]
fn typed_jump_hosts_replace_those_of_the_file() {
    let home = home(CHAIN);
    let hops = route("inner", "gate", "", &home.defaults()).unwrap();
    assert_eq!(
        accounts(&hops),
        ["door@gate.sgkterm.test", "local@inner.sgkterm.test"]
    );
}

#[test]
fn a_chain_that_loops_is_refused() {
    let config = "Host a\n  ProxyJump b\nHost b\n  ProxyJump a\n";
    let error = route("a", "", "", &home(config).defaults()).unwrap_err();
    assert!(matches!(error, RouteError::JumpLoop(_)), "{error:?}");
}

#[test]
fn a_proxy_command_blocks_rather_than_be_bypassed() {
    let config = "Host web\n  ProxyCommand nc %h %p\n  ProxyJump gate\n\
                  Host app\n  ProxyJump web\n\
                  Host free\n  ProxyCommand none\n\
                  Host jumped\n  ProxyJump gate\n  ProxyCommand nc %h %p\n";
    let home = home(config);
    for server in ["web", "app"] {
        assert_eq!(
            route(server, "", "", &home.defaults()),
            Err(RouteError::ProxyCommand("web".to_owned())),
            "{server}"
        );
    }
    assert_eq!(route("free", "", "", &home.defaults()).unwrap().len(), 1);
    // The jump host came first.
    assert_eq!(route("jumped", "", "", &home.defaults()).unwrap().len(), 2);
    // Jump hosts typed by the user are the route they want.
    assert_eq!(route("web", "gate", "", &home.defaults()).unwrap().len(), 2);
}

#[test]
fn server_keys_follow_the_alias_and_the_named_files() {
    let hop = target("HostKeyAlias shared\n", "web");
    assert_eq!(hop.host_key_alias.as_deref(), Some("shared"));
    assert_eq!(hop.known_hosts, None);

    let home = home("UserKnownHostsFile ~/one ~/two\n");
    let hop = route("web", "", "", &home.defaults()).unwrap().remove(0);
    let files = hop.known_hosts.unwrap();
    assert_eq!(
        files[..2],
        ["one", "two"].map(|name| home.path().join(name))
    );
    assert_eq!(files[2], Path::new("/etc/ssh/ssh_known_hosts"));

    let hop = target("GlobalKnownHostsFile none\n", "web");
    let files = hop.known_hosts.unwrap();
    assert!(
        files
            .iter()
            .all(|file| file.ends_with("known_hosts") || file.ends_with("known_hosts2"))
    );
    assert_eq!(files.len(), 2);
}

#[test]
fn delays_come_from_the_file() {
    let hop = target(
        "ConnectTimeout 7\nServerAliveInterval 15\nServerAliveCountMax 5\n",
        "web",
    );
    assert_eq!(hop.connect_timeout, Some(Duration::from_secs(7)));
    assert_eq!(hop.keepalive, Some(Duration::from_secs(15)));
    assert_eq!(hop.keepalive_max, Some(5));
    let off = target("ServerAliveInterval 0\n", "web");
    assert_eq!(off.keepalive, Some(Duration::ZERO));
    let none = target("", "web");
    assert_eq!(
        (none.connect_timeout, none.keepalive, none.keepalive_max),
        (None, None, None)
    );
}

#[test]
fn the_ways_of_authenticating_are_ordered_and_limited() {
    use Method::{Kerberos, KeyboardInteractive, Password, PublicKey};

    let methods = |config: &str| target(config, "web").methods;
    assert_eq!(
        methods(""),
        [Kerberos, PublicKey, KeyboardInteractive, Password]
    );
    assert_eq!(
        methods("PreferredAuthentications password,gssapi-with-mic,publickey\n"),
        [Password, Kerberos, PublicKey]
    );
    assert_eq!(
        methods("PubkeyAuthentication no\n"),
        [Kerberos, KeyboardInteractive, Password]
    );
    assert_eq!(
        methods("PasswordAuthentication no\n"),
        [Kerberos, PublicKey, KeyboardInteractive]
    );
    assert_eq!(
        methods("GSSAPIAuthentication no\n"),
        [PublicKey, KeyboardInteractive, Password]
    );
}

#[test]
fn tickets_are_delegated_as_the_file_says_else_as_the_setting_says() {
    let delegations = |config: &str, setting: Delegation| -> Vec<Delegation> {
        let home = home(config);
        let mut defaults = home.defaults();
        defaults.delegation = setting;
        let hops = route("web", "jump", "", &defaults).unwrap();
        hops.iter().map(|hop| hop.delegation).collect()
    };
    use Delegation::{Always, IfTrusted, Never};

    // A jump host is only crossed: the setting does not give it the ticket.
    assert_eq!(delegations("", Never), [Never, Never]);
    assert_eq!(delegations("", IfTrusted), [Never, IfTrusted]);
    assert_eq!(
        delegations("Host web\n  GSSAPIDelegateCredentials no\n", IfTrusted),
        [Never, Never]
    );
    assert_eq!(
        delegations("Host *\n  GSSAPIDelegateCredentials yes\n", Never),
        [Always, Always]
    );
}

#[test]
fn the_agent_is_lent_when_the_file_says_so_to_the_destination_alone() {
    let lent = |config: &str| -> Vec<bool> {
        let hops = route("web", "jump", "", &home(config).defaults()).unwrap();
        hops.iter().map(|hop| hop.forward_agent).collect()
    };
    assert_eq!(lent(""), [false, false]);
    assert_eq!(lent("Host *\n  ForwardAgent yes\n"), [false, true]);
    assert_eq!(lent("Host jump\n  ForwardAgent yes\n"), [false, false]);
    assert_eq!(
        lent("Host web\n  ForwardAgent no\nHost *\n  ForwardAgent yes\n"),
        [false, false]
    );
}

#[test]
fn what_is_not_applied_is_named() {
    // Another socket than the agent in use is not something to lend.
    let config = "ForwardAgent /run/other\n\
                  Host web\n  StrictHostKeyChecking no\n  LocalForward 1 localhost:1\n\
                  forwardagent $OTHER\n\
                  Match host web\n  User intruder\n  ProxyCommand anything\n\
                  Host other\n  Compression yes\n\
                  Host web\n  Port 2222\n";
    let hop = target(config, "web");
    assert_eq!(
        hop.ignored,
        [
            "ForwardAgent",
            "StrictHostKeyChecking",
            "LocalForward",
            "Match"
        ]
    );
    // Nothing of a Match block applies; the next Host ends it.
    assert_eq!(hop.account(), "local@web:2222");
    assert!(
        target("Host x\n  Compression yes\n", "web")
            .ignored
            .is_empty()
    );
}

#[test]
fn included_files_are_read_in_place() {
    let home = home(
        "Include extra/*.conf missing\n\
         Host web\n  Include inside\n  Port 2222\n\
         Host *\n  User fallback\n",
    );
    home.write("extra/b.conf", "Host b\n  User from-b\n");
    home.write("extra/a.conf", "Host a b\n  User from-a\n");
    home.write("extra/skipped.txt", "User never\n");
    // Within a block, an included file only speaks for that block.
    home.write("inside", "User inside\nHost db\n  User never\n");
    let user = |server| {
        route(server, "", "", &home.defaults()).unwrap()[0]
            .user
            .clone()
    };
    assert_eq!(user("a"), "from-a");
    assert_eq!(user("b"), "from-a");
    assert_eq!(user("web"), "inside");
    assert_eq!(user("db"), "fallback");
    let hop = route("web", "", "", &home.defaults()).unwrap().remove(0);
    assert_eq!(hop.address.port(), 2222);
    assert_eq!(home.config().hosts(), ["a", "b", "web", "db"]);
}

#[test]
fn an_include_that_never_ends_is_refused() {
    let home = home("Include config\n");
    let error = SshConfig::load(&home.path().join(".ssh/config"), home.path()).unwrap_err();
    assert!(error.to_string().contains("config"), "{error}");
}

#[test]
fn a_wrong_value_blocks_the_servers_it_concerns() {
    for line in [
        "Port many",
        "Port 0",
        "ConnectTimeout soon",
        "IdentitiesOnly perhaps",
        "User",
        "User a b",
        "IdentityFile ~/%z",
        "HostName \"unfinished",
    ] {
        let home = home(&format!("Host web\n  {line}\n"));
        let error = route("web", "", "", &home.defaults()).unwrap_err();
        let keyword = line.split(' ').next().unwrap();
        assert!(
            matches!(&error, RouteError::Config { line: 2, option, .. } if option == keyword),
            "{line}: {error:?}"
        );
        assert!(route("other", "", "", &home.defaults()).is_ok(), "{line}");
    }
}

#[test]
fn a_host_name_that_is_not_an_address_is_refused() {
    let home = home("Host web\n  HostName -oProxy\n");
    let error = route("web", "", "", &home.defaults()).unwrap_err();
    assert!(matches!(error, RouteError::Invalid(_)), "{error:?}");
}

#[test]
fn lists_the_servers_that_can_be_chosen() {
    let home = home("Host web web2 *.test !x\nHost web\nHost ??\nHost db\n");
    assert_eq!(home.config().hosts(), ["web", "web2", "db"]);
}

#[test]
fn an_absent_file_says_nothing_and_an_unreadable_one_is_reported() {
    let home = Home::new();
    assert!(home.config().hosts().is_empty());
    let error = SshConfig::load(home.path(), home.path()).unwrap_err();
    assert!(error.to_string().contains(home.path().to_str().unwrap()));
}

#[test]
fn the_new_refusals_are_explained_in_every_language() {
    let errors = [
        RouteError::ProxyCommand("web".to_owned()),
        RouteError::JumpLoop("web".to_owned()),
        RouteError::Config {
            file: PathBuf::from("/home/test/.ssh/config"),
            line: 4,
            option: "Port".to_owned(),
        },
        RouteError::Unreadable("/home/test/.ssh/config: denied".to_owned()),
    ];
    for error in errors {
        for language in Language::ALL {
            let message = language.route_error(&error);
            assert!(
                message.contains("web") || message.contains("config"),
                "{message}"
            );
        }
    }
    for language in Language::ALL {
        let message =
            language.ignored_options("web", &["ForwardAgent".to_owned(), "Match".to_owned()]);
        for part in ["web", "ForwardAgent", "Match"] {
            assert!(message.contains(part), "{message}");
        }
    }
}

#[test]
fn aliases_for_git_are_not_offered_as_servers() {
    let home = home(
        "Host work\n  HostName GitHub.com\n\
         Host code\n  HostName git.example.org\n  User git\n\
         Host gitlab.com bitbucket.org codeberg.org\n  Port 22\n\
         Host azure\n  HostName ssh.dev.azure.com\n\
         Host github-runner\n  HostName 192.0.2.5\n\
         Host web\n  User deploy\n",
    );
    assert_eq!(home.config().hosts(), ["github-runner", "web"]);
    // Named by the user, they still apply.
    let hop = route("code", "", "", &home.defaults()).unwrap().remove(0);
    assert_eq!(hop.user, "git");
}

#[test]
fn every_server_of_a_route_gets_the_keys_the_directory_holds_for_it() {
    let home = home("Host web\n  HostName Web.SGKterm.Test.\n  ProxyJump gate.sgkterm.test\n");
    let mut defaults = home.defaults();
    defaults.directory = [
        (
            "web.sgkterm.test".to_owned(),
            vec!["ssh-ed25519 AAAA".to_owned()],
        ),
        ("gate.sgkterm.test".to_owned(), Vec::new()),
    ]
    .into();
    let hops = route("web", "", "", &defaults).unwrap();
    let keys: Vec<_> = hops.iter().map(|hop| hop.directory_keys.clone()).collect();
    assert_eq!(keys, [Vec::new(), vec!["ssh-ed25519 AAAA".to_owned()]]);
}

#[test]
fn a_discovered_server_is_opened_with_the_account_of_the_realm() {
    let home = home("Host named\n  HostName db.sgkterm.test\n  User deploy\n");
    let mut defaults = home.defaults();
    defaults.directory = [
        ("web.sgkterm.test".to_owned(), Vec::new()),
        ("db.sgkterm.test".to_owned(), Vec::new()),
    ]
    .into();
    defaults.directory_user = Some("carol".to_owned());
    let account = |server: &str| route(server, "", "", &defaults).unwrap()[0].user.clone();
    assert_eq!(account("web.sgkterm.test"), "carol");
    // What is typed, then what the file says, come first.
    assert_eq!(account("root@web.sgkterm.test"), "root");
    assert_eq!(account("named"), "deploy");
    assert_eq!(account("elsewhere.example"), "local");
}

#[test]
fn a_short_name_stands_for_the_only_discovered_server_bearing_it() {
    let home = home(
        "Host named\n  HostName elsewhere.example\nHost web3\n  Port 2200\n\
         Host db*\n  HostName db.other.example\nHost *\n  Port 2022\n",
    );
    let mut defaults = home.defaults();
    defaults.directory = [
        "web1.sgkterm.test",
        "web2.sgkterm.test",
        "web2.other.test",
        "web3.sgkterm.test",
        "named.sgkterm.test",
        "db1.sgkterm.test",
    ]
    .map(|name| (name.to_owned(), vec![format!("key of {name}")]))
    .into();
    defaults.directory_user = Some("carol".to_owned());
    let target = |server: &str| route(server, "", "", &defaults).unwrap().pop().unwrap();

    for typed in ["web1", "WEB1"] {
        let hop = target(typed);
        assert_eq!(hop.account(), "carol@web1.sgkterm.test:2022");
        assert_eq!(hop.directory_keys, ["key of web1.sgkterm.test"]);
    }
    assert_eq!(
        target("root@web1:2200").account(),
        "root@web1.sgkterm.test:2200"
    );
    // Two servers bear this name: none is guessed.
    assert_eq!(target("web2").account(), "local@web2:2022");
    // What the file says of a name comes first.
    assert_eq!(target("web3").account(), "local@web3:2200");
    assert_eq!(target("named").account(), "local@elsewhere.example:2022");
    assert_eq!(target("db1").account(), "local@db.other.example:2022");
    assert_eq!(target("web9").account(), "local@web9:2022");
    let through = route("web9", "web1", "", &defaults).unwrap();
    assert_eq!(through[0].account(), "carol@web1.sgkterm.test:2022");
}

#[test]
fn names_that_cannot_be_opened_are_not_offered() {
    let home = home(
        "Host machine\n  ProxyCommand /usr/local/bin/helper %h\n\
         Host behind\n  ProxyJump machine\nHost loop\n  ProxyJump loop\n\
         Host direct\n  ProxyCommand none\nHost plain\n  HostName plain.example\n",
    );
    let defaults = home.defaults();
    assert_eq!(defaults.offered_names(), ["direct", "plain"]);
    // Typed, it is still refused with the reason.
    assert_eq!(
        route("machine", "", "", &defaults),
        Err(RouteError::ProxyCommand("machine".to_owned()))
    );
}
