//! Several clients at once on the desktop: Play Several's clients started a few seconds apart, each
//! as its own Pyreal process ([`Spawner`]); each world's `multi_client` rule read from the same
//! sources as the plugin host's policy ([`rule_of_world`]); this client's word on the Clients list
//! ([`own_record`]) and the list handed to the screens ([`view`]); and why a sign-in was refused,
//! in words ([`refusal_text`]).
//!
//! A client is started by running this same program again, with the switches
//! [`pyreal_launch::several::child_args`] gives and never a password: the new client reads the
//! account's kept password from the system's secret store as its front door would. On macOS the
//! program inside the app bundle is run directly, which starts a second copy of the app as `open
//! -n` would and gives this client its process id.

use std::path::PathBuf;

use pyreal_horizon::clients::ClientsRequest;
use pyreal_horizon::clients::{ClientRow, ClientsView};
use pyreal_launch::several::{SavedCharacter, WorldRule};
use pyreal_plugin_api::{gate, published_rule, BotFeature, Gate, GateContext, PolicySource};
use pyreal_plugin_host::clients::{ClientAsk, ClientRecord, Phase, Wish};
use pyreal_plugin_host::policy_source::{is_url, known_server, read, Sources};

/// Starts a client for a character.
pub trait Spawner: std::fmt::Debug {
    /// Start this program with `args`: the new process's id.
    ///
    /// # Errors
    /// Why it could not be started.
    fn spawn(&mut self, args: &[String]) -> Result<u32, String>;
}

/// The program itself, started again for each character.
#[derive(Debug)]
pub struct ProcessSpawner {
    exe: PathBuf,
    /// Switches every client is given before its own: the settings this run was given.
    base: Vec<String>,
    /// The clients started, waited for once they end so none is left a zombie.
    children: Vec<std::process::Child>,
}

impl ProcessSpawner {
    /// This program, each client given `base` before its own switches.
    ///
    /// # Errors
    /// The program's own path could not be found.
    pub fn this_program(base: Vec<String>) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(Self {
            exe,
            base,
            children: Vec::new(),
        })
    }

    /// `exe` in place of this program: for tests.
    #[must_use]
    pub fn program(exe: PathBuf, base: Vec<String>) -> Self {
        Self {
            exe,
            base,
            children: Vec::new(),
        }
    }

    /// The clients started that have not ended.
    #[must_use]
    pub fn live(&mut self) -> usize {
        self.reap();
        self.children.len()
    }

    /// Wait for the clients that have ended.
    pub fn reap(&mut self) {
        self.children
            .retain_mut(|c| matches!(c.try_wait(), Ok(None)));
    }
}

impl Spawner for ProcessSpawner {
    fn spawn(&mut self, args: &[String]) -> Result<u32, String> {
        self.reap();
        let mut cmd = std::process::Command::new(&self.exe);
        cmd.args(&self.base)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // Its own process group, so ending the client that started it ends none of the others.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            cmd.process_group(0);
        }
        let child = cmd.spawn().map_err(|e| e.to_string())?;
        let pid = child.id();
        self.children.push(child);
        Ok(pid)
    }
}

/// A world's rule for several characters at once from a policy document `source` gave.
#[must_use]
pub fn rule_of(source: PolicySource, doc: &str) -> WorldRule {
    let (policy, origin) = read(source, Ok(doc.to_owned()), None, None);
    match gate(
        &policy,
        &origin,
        BotFeature::MultiClient,
        None,
        &GateContext::default(),
    ) {
        Gate::NotAllowed { .. } => WorldRule::NotAllowed,
        Gate::AtTheKeyboard { .. } => WorldRule::AtTheKeyboard,
        Gate::Allowed if published_rule(&policy, BotFeature::MultiClient) => WorldRule::Allowed,
        Gate::Allowed => WorldRule::Unknown,
    }
}

/// Where `world`'s policy comes from as Play Several reads it: its status ping, its list entry
/// and Pyreal's list of known servers' rules (a welcome line is read only in the world).
#[must_use]
pub fn sources_of(world: &pyreal_launch::World) -> Sources {
    let doc = world.policy().map(str::to_owned);
    let from = world.policy_source();
    Sources {
        server: doc.clone().filter(|_| from == Some("server")),
        world_list: doc.filter(|_| from == Some("list")),
        welcome: None,
        known: world
            .endpoint
            .as_ref()
            .and_then(|e| known_server(&e.address)),
    }
}

/// `world`'s rule, its policy fetched with `fetch` where a source gives an address.
#[must_use]
pub fn rule_of_world(
    world: &pyreal_launch::World,
    fetch: &dyn Fn(&str) -> Result<String, String>,
) -> WorldRule {
    let Some((source, text)) = sources_of(world).choose() else {
        return WorldRule::Unknown;
    };
    if is_url(&text) {
        match fetch(&text) {
            Ok(doc) => rule_of(source, &doc),
            Err(e) => {
                tracing::warn!("the rules at {text} could not be read: {e}");
                WorldRule::Unknown
            }
        }
    } else {
        rule_of(source, &text)
    }
}

/// `world`'s rule from what is at hand without asking anyone: `None` when its policy is at an
/// address.
#[must_use]
pub fn rule_at_hand(world: &pyreal_launch::World) -> Option<WorldRule> {
    match sources_of(world).choose() {
        None => Some(WorldRule::Unknown),
        Some((_, text)) if is_url(&text) => None,
        Some((source, text)) => Some(rule_of(source, &text)),
    }
}

/// What the Clients list says of a refused sign-in. `full` when the server refused for being
/// full, which is also what ACE answers a sign-in over its own limit of sessions from one address;
/// `beside` when another of this machine's clients is on the same server, which makes that limit
/// the likely reason.
#[must_use]
pub fn refusal_text(full: bool, beside: bool, said: Option<&str>) -> String {
    match (full, beside) {
        (true, true) => {
            "Login failed. The server reported that it is full. The limit on simultaneous logins from this IP address may have been reached.".to_owned()
        }
        (true, false) => {
            "Login failed. The server is full or you have reached its character limit for this IP address."
                .to_owned()
        }
        (false, _) => said.map_or_else(
            || "The server refused this sign-in.".to_owned(),
            |s| format!("The server refused this sign-in. {}", s.trim()),
        ),
    }
}

/// Whether `record` is a client of this machine on the server at `address`.
#[must_use]
pub fn on_server(record: &ClientRecord, address: &str) -> bool {
    !address.is_empty()
        && record.address.eq_ignore_ascii_case(address)
        && matches!(
            record.phase,
            Phase::SigningIn | Phase::CharacterSelect | Phase::InWorld
        )
}

/// The world and account of each client that is signed in or signing in, for Play Several's
/// choice.
#[must_use]
pub fn running(records: &[ClientRecord]) -> Vec<(String, String)> {
    records
        .iter()
        .filter(|r| {
            !r.world_slug.is_empty()
                && matches!(
                    r.phase,
                    Phase::SigningIn | Phase::CharacterSelect | Phase::InWorld
                )
        })
        .map(|r| (r.world_slug.clone(), r.account.clone()))
        .collect()
}

/// The Clients list for the screens: this client first, then the others by process id.
#[must_use]
pub fn view(
    own: &ClientRecord,
    others: &[ClientRecord],
    background_low_power: bool,
) -> ClientsView {
    let row = |r: &ClientRecord, this_client: bool| ClientRow {
        pid: r.pid,
        character: r.character.clone(),
        world: r.world.clone(),
        doing: r.doing.clone(),
        refused: r.refused.clone().filter(|_| r.phase == Phase::Refused),
        #[allow(clippy::cast_possible_truncation)]
        cpu: r.cpu.map(|c| c as f32),
        memory: r.memory,
        #[allow(clippy::cast_possible_truncation)]
        power: r.power.map(|p| p as f32),
        power_estimated: r.power_estimated,
        low_power: r.low_power,
        this_client,
        signed_in: matches!(r.phase, Phase::CharacterSelect | Phase::InWorld),
    };
    let mut others: Vec<&ClientRecord> = others.iter().filter(|r| r.pid != own.pid).collect();
    others.sort_by_key(|r| r.pid);
    ClientsView {
        rows: std::iter::once(row(own, true))
            .chain(others.into_iter().map(|r| row(r, false)))
            .collect(),
        background_low_power,
    }
}

/// This client's record, its process id filled in by the host.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn own_record(
    phase: Phase,
    character: &str,
    world: (&str, &str, &str),
    account: &str,
    doing: String,
    refused: Option<String>,
    figures: Option<&pyreal_client_runtime::monitor::Figures>,
    low_power: (bool, bool),
    play_several: bool,
) -> ClientRecord {
    ClientRecord {
        pid: 0,
        character: character.to_owned(),
        world: world.0.to_owned(),
        world_slug: world.1.to_owned(),
        address: world.2.to_owned(),
        account: account.to_owned(),
        phase,
        doing,
        refused,
        cpu: figures.map(|f| f64::from(f.cpu_now)),
        memory: figures.map(|f| f.memory),
        power: figures.map(|f| f64::from(f.watts)),
        power_estimated: figures.is_some_and(|f| f.estimated),
        low_power: low_power.0,
        background_low_power: low_power.1,
        play_several,
    }
}

/// The other clients in a line for the log: "2 other clients: 4242 Aldric in the world, 4250
/// Kaelis refused".
#[must_use]
pub fn summary(others: &[ClientRecord]) -> String {
    let mut sorted: Vec<&ClientRecord> = others.iter().collect();
    sorted.sort_by_key(|r| r.pid);
    let each: Vec<String> = sorted
        .iter()
        .map(|r| {
            let phase = match r.phase {
                Phase::FrontDoor => "at the server list",
                Phase::SigningIn => "signing in",
                Phase::CharacterSelect => "at character select",
                Phase::InWorld => "in the world",
                Phase::Refused => "refused",
            };
            let who = if r.character.is_empty() {
                "a client"
            } else {
                &r.character
            };
            format!("{} {who} {phase}", r.pid)
        })
        .collect();
    match each.len() {
        0 => "no other clients".to_owned(),
        1 => format!("1 other client: {}", each[0]),
        n => format!("{n} other clients: {}", each.join(", ")),
    }
}

/// Where a request from the Clients list goes, for the client `me`: the one message to send, to
/// the client it names or to every client, and what this client does itself. Its own client's
/// request is carried out here and sent nowhere.
#[must_use]
pub fn route(me: u32, r: ClientsRequest) -> (Option<ClientAsk>, Option<Wish>) {
    let (to, wish) = match r {
        ClientsRequest::Show(pid) => (Some(pid), Wish::Show),
        ClientsRequest::LowPower(pid) => (Some(pid), Wish::LowPower),
        ClientsRequest::LogOut(pid) => (Some(pid), Wish::LogOut),
        ClientsRequest::Retry(pid) => (Some(pid), Wish::Retry),
        ClientsRequest::LogOutAll => (None, Wish::LogOut),
        ClientsRequest::BackgroundLowPower(on) => (None, Wish::BackgroundLowPower(on)),
    };
    let send = (to != Some(me)).then_some(ClientAsk { to, wish });
    let here = to.is_none_or(|t| t == me).then_some(wish);
    (send, here)
}

/// Play Several's characters in the order to start them, each held one with why.
#[derive(Debug, Default)]
pub struct Several {
    /// Ticked and waiting for their worlds' checks.
    pub pending: Vec<SavedCharacter>,
    /// Each world's rule, read off the frame's thread.
    pub rules: Option<std::sync::mpsc::Receiver<Vec<(String, WorldRule)>>>,
    /// The rules last read, by world.
    pub known: std::collections::BTreeMap<String, WorldRule>,
    pub stagger: pyreal_launch::several::Stagger<SavedCharacter>,
    pub held: Vec<(String, String)>,
    /// The clients started, with their process ids.
    pub started: Vec<(SavedCharacter, u32)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Behaviour: none (Pyreal's own: the `multi_client` key read as each source gives it)
    #[test]
    fn the_multi_client_key_reads_allowed_denied_and_unknown() {
        let doc = |v: &str| format!("policy_version = 1\n[bots]\nmulti_client = \"{v}\"\n");
        assert_eq!(
            rule_of(PolicySource::Server, &doc("allow")),
            WorldRule::Allowed
        );
        assert_eq!(
            rule_of(PolicySource::Server, &doc("deny")),
            WorldRule::NotAllowed
        );
        assert_eq!(
            rule_of(PolicySource::WorldList, &doc("attended")),
            WorldRule::AtTheKeyboard
        );
        // A policy that names neither it nor a default, or none that reads, is Unknown.
        assert_eq!(
            rule_of(
                PolicySource::Server,
                "policy_version = 1\n[bots]\nloot = \"deny\"\n"
            ),
            WorldRule::Unknown
        );
        assert_eq!(
            rule_of(PolicySource::Server, "not a policy ["),
            WorldRule::Unknown
        );
        assert_eq!(
            rule_of(
                PolicySource::Server,
                "policy_version = 1\n[bots]\ndefault = \"deny\"\n"
            ),
            WorldRule::NotAllowed
        );
        // The domains don't limit it: it acts in none.
        assert_eq!(
            rule_of(
                PolicySource::Server,
                "policy_version = 1\n[automation]\ndefault = \"deny\"\n"
            ),
            WorldRule::Unknown
        );
    }

    /// Behaviour: none (Pyreal's own: the `multi_client` key read as each source gives it)
    #[test]
    fn a_worlds_rule_comes_from_its_ping_its_entry_or_an_address_fetched() {
        let mut w = pyreal_launch::World::new("eor", "Leafcull");
        w.endpoint = Some(pyreal_launch::world::Endpoint {
            address: "127.0.0.1".into(),
            port: 9000,
            transport: None,
        });
        let never = |_: &str| -> Result<String, String> { panic!("nothing to fetch") };
        assert_eq!(rule_of_world(&w, &never), WorldRule::Unknown);
        assert_eq!(rule_at_hand(&w), Some(WorldRule::Unknown));
        w.plugin_policy = Some("policy_version = 1\n[bots]\nmulti_client = \"deny\"\n".into());
        assert_eq!(rule_of_world(&w, &never), WorldRule::NotAllowed);
        assert_eq!(rule_at_hand(&w), Some(WorldRule::NotAllowed));
        w.plugin_policy = Some("https://example.org/rules.toml".into());
        assert_eq!(rule_at_hand(&w), None, "an address is not read at hand");
        let fetched = |url: &str| {
            assert_eq!(url, "https://example.org/rules.toml");
            Ok("policy_version = 1\n[bots]\nmulti_client = \"allow\"\n".to_owned())
        };
        assert_eq!(rule_of_world(&w, &fetched), WorldRule::Allowed);
        let fails = |_: &str| Err("offline".to_owned());
        assert_eq!(rule_of_world(&w, &fails), WorldRule::Unknown);
    }

    fn record(pid: u32, phase: Phase, address: &str) -> ClientRecord {
        ClientRecord {
            pid,
            character: format!("C{pid}"),
            world: "Leafcull".into(),
            world_slug: "eor".into(),
            address: address.into(),
            account: format!("a{pid}"),
            phase,
            doing: "Playing".into(),
            ..ClientRecord::default()
        }
    }

    /// Behaviour: none (Pyreal's own: the Clients list says plainly why a sign-in was refused)
    #[test]
    fn a_refusal_names_the_servers_limit_only_beside_another_client_there() {
        let others = [
            record(2, Phase::InWorld, "127.0.0.1:9000"),
            record(3, Phase::FrontDoor, "127.0.0.1:9010"),
        ];
        let beside = |at: &str| others.iter().any(|r| on_server(r, at));
        assert!(beside("127.0.0.1:9000"));
        assert!(
            !beside("127.0.0.1:9010"),
            "a client at the server list is on no server"
        );
        assert!(!beside(""));
        let limit = refusal_text(true, beside("127.0.0.1:9000"), None);
        assert_eq!(
            limit,
            "Login failed. The server reported that it is full. The limit on simultaneous logins from this IP address may have been reached."
        );
        assert!(refusal_text(true, false, None).contains("full"));
        assert_eq!(
            refusal_text(false, true, Some("Your account is banned.")),
            "The server refused this sign-in. Your account is banned."
        );
    }

    /// Behaviour: none (Pyreal's own: each client its own process)
    #[test]
    #[cfg(unix)]
    fn a_client_is_its_own_process_in_its_own_group_and_is_waited_for() {
        let dir = std::env::temp_dir().join(format!("pyreal-spawn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("args");
        let script = dir.join("client.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nps -o pgid= -p $$ >> '{}'\nsleep 0.3\n",
                out.display(),
                out.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut s = ProcessSpawner::program(script, vec!["--prefs".into(), "/p/User.ini".into()]);
        let who = SavedCharacter {
            world_slug: "custom-1".into(),
            account: "acct".into(),
            name: "Aldric Thistledown".into(),
        };
        let pid = s
            .spawn(&pyreal_launch::several::child_args(&who, true))
            .expect("started");
        assert!(pid > 0);
        assert_eq!(s.live(), 1);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while s.live() > 0 {
            assert!(std::time::Instant::now() < deadline, "it never ended");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let text = std::fs::read_to_string(&out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            &lines[..9],
            [
                "--prefs",
                "/p/User.ini",
                "--play-world",
                "custom-1",
                "--play-account",
                "acct",
                "--play-character",
                "Aldric Thistledown",
                "--background-low-power"
            ]
        );
        // Its own process group: the group's id is its own process id.
        assert_eq!(lines[9].trim(), pid.to_string());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Behaviour: none (Pyreal's own: the Clients list's buttons)
    #[test]
    fn each_button_is_one_request_to_the_client_it_names_and_its_own_is_done_here() {
        for (r, wish) in [
            (ClientsRequest::Show(7), Wish::Show),
            (ClientsRequest::LowPower(7), Wish::LowPower),
            (ClientsRequest::LogOut(7), Wish::LogOut),
            (ClientsRequest::Retry(7), Wish::Retry),
        ] {
            assert_eq!(
                route(3, r),
                (Some(ClientAsk { to: Some(7), wish }), None),
                "{r:?} from another client"
            );
            assert_eq!(route(7, r), (None, Some(wish)), "{r:?} on its own row");
        }
        // Every client's: one message to all, and done here too.
        assert_eq!(
            route(3, ClientsRequest::LogOutAll),
            (
                Some(ClientAsk {
                    to: None,
                    wish: Wish::LogOut
                }),
                Some(Wish::LogOut)
            )
        );
        assert_eq!(
            route(3, ClientsRequest::BackgroundLowPower(true)),
            (
                Some(ClientAsk {
                    to: None,
                    wish: Wish::BackgroundLowPower(true)
                }),
                Some(Wish::BackgroundLowPower(true))
            )
        );
    }

    /// Behaviour: none (Pyreal's own: the Clients list built from recorded peer messages)
    #[test]
    fn the_list_puts_this_client_first_and_the_rest_by_process_id() {
        let me = record(5, Phase::InWorld, "h:1");
        let mut refused = record(3, Phase::Refused, "h:1");
        refused.refused = Some("too many".into());
        let others = [
            record(9, Phase::CharacterSelect, "h:1"),
            refused,
            me.clone(),
        ];
        let v = view(&me, &others, true);
        let pids: Vec<u32> = v.rows.iter().map(|r| r.pid).collect();
        assert_eq!(pids, [5, 3, 9]);
        assert!(v.rows[0].this_client && !v.rows[1].this_client);
        assert_eq!(v.rows[1].refused.as_deref(), Some("too many"));
        assert!(!v.rows[1].signed_in);
        assert!(
            v.rows[2].signed_in,
            "character select has a character to log out"
        );
        assert!(v.background_low_power);
        assert_eq!(
            running(&others),
            [
                ("eor".to_owned(), "a9".to_owned()),
                ("eor".to_owned(), "a5".to_owned())
            ]
        );
    }
}
