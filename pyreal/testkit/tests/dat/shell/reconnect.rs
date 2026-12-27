//! Reconnecting after a lost connection, through the screens before the world and a whole
//! client: a shard that goes silent, one that says the character is still in the world, one that
//! logs the character off itself, and the option off. Each session is on a socket-free endpoint
//! of its own with a shard on the other end.

use std::cell::RefCell;
use std::rc::Rc;

use pyreal_client::front_door::{Connector, FrontDoor};
use pyreal_client_contract::pregame::{CharacterAction, DisconnectNotice, GamePhase};
use pyreal_client_net::client_session::{DddEvent, SessionEvent, SessionState};
use pyreal_horizon::front_door::{FrontDoorRequest, ReconnectAsk};
use pyreal_launch::vault::{legacy_target, MemoryVault, Vault};
use pyreal_testkit::replay::Peer;
use pyreal_testkit::{ClientSpec, HeadlessClient};

/// The character every session plays.
const LARK: pyreal_primitives::ObjectId = pyreal_primitives::ObjectId(0x5000_0001);

/// A client, the screens before the world over it, and the shards its sessions began on.
struct Rig {
    c: HeadlessClient,
    door: FrontDoor,
    shards: Rc<RefCell<Vec<Peer>>>,
    begun: Rc<RefCell<usize>>,
}

impl Rig {
    /// The world list holds one world, `Home`, with a kept password for `lark`.
    fn new(tag: &str) -> Self {
        let mut c = HeadlessClient::new(ClientSpec::gameplay(2).with_scratch_settings(tag));
        let dir = c.scratch_settings().expect("a folder").dir().to_path_buf();
        let modern = c.view().expect_app().config().dat_dir.clone();
        std::fs::write(
            dir.join("worlds.json"),
            r#"{"schema":1,"worlds":[{"slug":"custom-1","name":"Home","host":"127.0.0.1","port":9,"imported":true}]}"#,
        )
        .expect("the list");
        let mut vault = MemoryVault::default();
        vault
            .set(&legacy_target("custom-1", "lark"), "lark", "s3cret")
            .expect("kept");
        let mut door = FrontDoor::open(&dir, None, Box::new(vault), Some(&modern));
        let shards: Rc<RefCell<Vec<Peer>>> = Rc::default();
        let begun: Rc<RefCell<usize>> = Rc::default();
        let (made, count) = (Rc::clone(&shards), Rc::clone(&begun));
        door.set_connector(Connector(Box::new(move |app, start| {
            made.borrow_mut()
                .push(Peer::begin_on_app(app, LARK, start)?);
            *count.borrow_mut() += 1;
            Ok(())
        })));
        // The interface shows the screens before the world from the first frame.
        door.step(c.app_mut());
        c.tick(1);
        Self {
            c,
            door,
            shards,
            begun,
        }
    }

    /// `n` frames, the screens before the world first in each, as the client runs them.
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.door.step(self.c.app_mut());
            self.c.tick(1);
        }
    }

    /// Frames until `done`, or a panic saying `what` never came.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let began = std::time::Instant::now();
        while began.elapsed().as_secs() < 20 {
            if done(self) {
                return;
            }
            self.frames(1);
        }
        panic!("{what} never came");
    }

    /// The shard the newest session began on, its link past the login a test endpoint skips.
    fn shard(&mut self) -> Peer {
        self.c
            .replay_net_mut()
            .expect("the endpoint")
            .assume_connected();
        self.shards.borrow_mut().pop().expect("a session began")
    }

    /// Sign in from the world list, by hand.
    fn sign_in(&mut self) -> Peer {
        self.c
            .app_mut()
            .shell_mut()
            .horizon_mut()
            .expect("the interface is up")
            .ui
            .front_door_requests
            .push(FrontDoorRequest::SignIn {
                slug: "custom-1".into(),
                account: "Lark".into(),
                password: String::new(),
                remember: true,
            });
        self.door.step(self.c.app_mut());
        // The world is asked which era it plays first; nothing answers on its port.
        for _ in 0..500 {
            if self.c.app_mut().in_session() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.door.step(self.c.app_mut());
        }
        assert!(self.c.app_mut().in_session(), "the session is up");
        self.shard()
    }

    /// The shard names its world and lists the character, and the data check is over.
    fn list(&mut self, shard: &mut Peer) {
        shard.send(
            &mut self.c,
            9,
            pyreal_protocol::write_blob(&pyreal_protocol::login::LoginWorldInfo {
                connections: 1,
                max_connections: 100,
                world_name: "Home".into(),
            })
            .expect("the world name encodes"),
        );
        shard.send(
            &mut self.c,
            9,
            pyreal_protocol::write_blob(&pyreal_protocol::login::LoginCharacterSet {
                status: 0,
                characters: vec![pyreal_protocol::login::CharacterIdentity {
                    gid: LARK,
                    name: "Lark".into(),
                    seconds_greyed_out: 0,
                }],
                deleted: vec![],
                num_allowed_characters: 5,
                account: "lark".into(),
                use_turbine_chat: 0,
                has_throne_of_destiny: 0,
            })
            .expect("the list encodes"),
        );
        self.frames(1);
        self.c
            .app_mut()
            .process_logon_event_queue(vec![SessionEvent::Ddd(DddEvent::End)]);
        self.frames(2);
    }

    /// The player presses Enter on the character.
    fn enter(&mut self) {
        self.c
            .app_mut()
            .run_character_actions(vec![CharacterAction::LogOn(LARK)]);
        self.frames(1);
    }

    /// The shard lets the character in and describes it.
    fn let_in(&mut self, shard: &mut Peer) {
        shard.send(
            &mut self.c,
            9,
            pyreal_protocol::write_blob(&pyreal_protocol::login::LoginEnterGameServerReady)
                .expect("the ready message encodes"),
        );
        self.frames(1);
        let module = pyreal_protocol::login::PlayerModule {
            spell_bars: vec![Vec::new()],
            spell_filters: pyreal_protocol::login::PlayerModule::DEFAULT_SPELL_FILTERS,
            options: pyreal_client_model::player::options::DEFAULT_OPTIONS,
            options2: pyreal_client_model::player::options::DEFAULT_OPTIONS2,
            option_flags: pyreal_protocol::login::player_module_flags::SPELLBOOK_FILTERS
                | pyreal_protocol::login::player_module_flags::CHARACTER_OPTIONS_2,
            ..pyreal_protocol::login::PlayerModule::default()
        };
        shard.send(
            &mut self.c,
            9,
            pyreal_protocol::write_blob(&pyreal_protocol::login::LoginPlayerDescription {
                player_module: module,
                ..pyreal_protocol::login::LoginPlayerDescription::default()
            })
            .expect("the description encodes"),
        );
        self.frames(3);
    }

    /// Signed in by hand and in the world as Lark.
    fn in_world(tag: &str) -> (Self, Peer) {
        let mut rig = Self::new(tag);
        let mut shard = rig.sign_in();
        rig.list(&mut shard);
        rig.enter();
        rig.let_in(&mut shard);
        assert_eq!(rig.phase(), GamePhase::InWorld);
        (rig, shard)
    }

    fn phase(&mut self) -> GamePhase {
        self.c.app_mut().host_state().phase.clone()
    }

    fn session(&mut self) -> SessionState {
        self.c
            .replay_net_mut()
            .expect("the endpoint")
            .session_state()
    }

    /// The reconnect box's words, while it shows.
    fn box_text(&self) -> Option<(String, bool)> {
        self.door.view().reconnect.map(|b| (b.text, b.trying))
    }

    /// A button of the reconnect box.
    fn press(&mut self, ask: ReconnectAsk) {
        self.c
            .app_mut()
            .shell_mut()
            .horizon_mut()
            .expect("the interface is up")
            .ui
            .front_door_requests
            .push(FrontDoorRequest::Reconnect(ask));
        self.door.step(self.c.app_mut());
    }

    /// Turn the Reconnect After a Lost Connection option on or off.
    fn option(&mut self, on: bool) {
        let h = self.c.app_mut().shell_mut().horizon_mut().expect("up");
        h.ui.options.reconnect = on;
    }

    /// The interface's automatic log-in: on, and for whom.
    fn auto_login(&mut self) -> (bool, Option<String>) {
        let h = self.c.app_mut().shell_mut().horizon_mut().expect("up");
        (
            h.ui.options.auto_login,
            h.ui.options.start_character.clone(),
        )
    }
}

/// A shard that goes silent is called lost (after 3 seconds here, 40 in play); the lost session
/// is ended, the sign-in is made again after the first wait, the character enters by itself, and
/// the player's settings are as they were.
#[test]
fn a_silent_shard_is_signed_in_to_again_and_the_character_enters_the_world_again() {
    let (mut rig, _silent) = Rig::in_world("reconnect-silent");
    assert_eq!(rig.box_text(), None);
    rig.door.reconnect_quiet_limit(3.0);
    let before = rig.c.app_mut().clock().local_time;
    rig.until("the lost link's box", |r| r.box_text().is_some());
    let quiet = rig.c.app_mut().clock().local_time - before;
    assert!(
        (2.0..6.0).contains(&quiet),
        "the link was called lost after {quiet} s of silence"
    );
    assert_eq!(
        rig.c.app_mut().host_state().disconnect,
        Some(DisconnectNotice::ServerDied)
    );
    let (text, trying) = rig.box_text().expect("the box");
    assert!(trying);
    assert!(
        text.contains(
            "Pyreal will sign in to Home again as Lark in 2 seconds. This is try 1 of 9."
        ),
        "{text}"
    );
    // The lost session is kept a moment, then ended, a frame ahead of the sign-in.
    assert!(rig.c.app_mut().in_session());
    rig.door.reconnect_clock_ahead(1.6);
    rig.frames(1);
    assert!(!rig.c.app_mut().in_session(), "the lost session is ended");
    assert_eq!(*rig.begun.borrow(), 1, "no sign-in before its time");
    rig.door.reconnect_clock_ahead(0.5);
    rig.frames(1);
    assert!(rig.c.app_mut().in_session(), "signed in again");
    assert_eq!(*rig.begun.borrow(), 2);
    assert_eq!(
        rig.c.view().expect_app().config().vg_password,
        "s3cret",
        "with the password the session began with"
    );
    assert_eq!(rig.auto_login(), (true, Some("Lark".into())));
    let mut shard = rig.shard();
    rig.list(&mut shard);
    // Nobody presses Enter: the interface enters as the character.
    rig.until("the entry", |r| r.session() == SessionState::EnteringWorld);
    rig.let_in(&mut shard);
    assert_eq!(rig.phase(), GamePhase::InWorld);
    assert_eq!(
        rig.c.app_mut().host_state().entered_character.as_deref(),
        Some("Lark")
    );
    rig.frames(2);
    assert_eq!(rig.box_text(), None, "the box is gone");
    assert_eq!(rig.auto_login(), (false, None), "the settings are back");
    // Back in the world, a log-off by hand leaves the client at character select.
    rig.c.shutdown();
}

/// Cancel ends it: the world list, and no sign-in however long it waits.
#[test]
fn cancel_ends_reconnecting_at_the_world_list() {
    let (mut rig, _silent) = Rig::in_world("reconnect-cancel");
    rig.c.app_mut().link_lost();
    rig.until("the lost link's box", |r| r.box_text().is_some());
    rig.press(ReconnectAsk::Cancel);
    assert!(!rig.c.app_mut().in_session());
    assert_eq!(rig.box_text(), None);
    rig.door.reconnect_clock_ahead(900.0);
    rig.frames(5);
    assert!(!rig.c.app_mut().in_session());
    assert_eq!(*rig.begun.borrow(), 1, "nothing was signed in to again");
    rig.c.shutdown();
}

/// Try Now signs in at once, and a try nothing lets in leads to the next one.
#[test]
fn try_now_signs_in_at_once_and_a_try_that_is_lost_leads_to_the_next() {
    let (mut rig, _silent) = Rig::in_world("reconnect-try-now");
    rig.c.app_mut().link_lost();
    rig.until("the lost link's box", |r| r.box_text().is_some());
    rig.press(ReconnectAsk::TryNow);
    rig.frames(2);
    assert_eq!(*rig.begun.borrow(), 2, "signed in at once");
    let (text, _) = rig.box_text().expect("the box");
    assert!(
        text.contains("Signing in to Home again. This is try 1 of 9."),
        "{text}"
    );
    // The second session is lost before its character list.
    let _silent_too = rig.shard();
    rig.c.app_mut().link_lost();
    rig.until("the second wait", |r| {
        r.box_text().is_some_and(|(t, _)| t.contains("try 2 of 9"))
    });
    let (text, trying) = rig.box_text().expect("the box");
    assert!(trying);
    assert!(text.contains("again as Lark in 5 seconds"), "{text}");
    rig.c.shutdown();
}

/// A character the shard says is still in the world is asked for again 3 seconds later, on the
/// same session, and enters when the shard lets it.
#[test]
fn a_character_still_in_the_world_is_asked_for_again_on_the_same_session() {
    let mut rig = Rig::new("reconnect-still-in-world");
    let mut shard = rig.sign_in();
    rig.list(&mut shard);
    rig.enter();
    assert_eq!(rig.session(), SessionState::EnteringWorld);
    let still =
        pyreal_protocol::write_blob(&pyreal_protocol::login::CharacterError { char_error: 13 })
            .expect("the error encodes");
    shard.send(&mut rig.c, 9, still.clone());
    rig.until("the box", |r| r.box_text().is_some());
    let (text, trying) = rig.box_text().expect("the box");
    assert!(trying);
    assert!(
        text.ends_with("Pyreal is asking again for up to 75 seconds more."),
        "{text}"
    );
    // Not before its time.
    rig.door.reconnect_clock_ahead(2.0);
    rig.frames(2);
    assert!(rig.c.app_mut().host_state().disconnect.is_some());
    rig.door.reconnect_clock_ahead(1.1);
    rig.frames(1);
    assert_eq!(rig.c.app_mut().host_state().disconnect, None);
    assert_eq!(rig.session(), SessionState::EnteringWorld, "asked again");
    // Still there: the notice comes again, and the next ask is 3 seconds on.
    shard.send(&mut rig.c, 9, still);
    rig.until("the notice again", |r| {
        r.c.app_mut().host_state().disconnect.is_some()
    });
    rig.frames(1);
    let (text, _) = rig.box_text().expect("the box");
    assert!(text.ends_with("for up to 72 seconds more."), "{text}");
    rig.door.reconnect_clock_ahead(3.1);
    rig.frames(1);
    assert_eq!(rig.session(), SessionState::EnteringWorld);
    rig.let_in(&mut shard);
    assert_eq!(rig.phase(), GamePhase::InWorld);
    rig.frames(2);
    assert_eq!(rig.box_text(), None);
    assert_eq!(*rig.begun.borrow(), 1, "on the one session");
    rig.c.shutdown();
}

/// The shard logs the character off itself, after a line saying why: the client is at character
/// select with that line, and nothing signs in or enters again, then or after a later loss.
#[test]
fn a_log_off_by_the_shard_is_said_and_never_fought() {
    let (mut rig, mut shard) = Rig::in_world("reconnect-server-log-off");
    let line = "You have been logged out because another character entered the world.";
    shard.send(
        &mut rig.c,
        9,
        pyreal_protocol::write_blob(&pyreal_protocol::comms::CommunicationTextboxString {
            text: line.into(),
            text_type: 0,
        })
        .expect("the line encodes"),
    );
    rig.frames(2);
    shard.send(
        &mut rig.c,
        9,
        pyreal_protocol::write_blob(&pyreal_protocol::login::LoginExecuteLogOff)
            .expect("the log-off encodes"),
    );
    rig.frames(3);
    assert_eq!(rig.session(), SessionState::CharacterSelect);
    let hs = rig.c.app_mut().host_state().clone();
    assert_eq!(hs.server_log_offs, 1);
    assert_eq!(hs.server_log_off_line.as_deref(), Some(line));
    assert_eq!(hs.disconnect, None, "it is no loss");
    assert_eq!(rig.box_text(), None);
    rig.door.reconnect_clock_ahead(600.0);
    for _ in 0..10 {
        shard.keep_alive(&mut rig.c);
        rig.frames(30);
    }
    assert_eq!(
        rig.session(),
        SessionState::CharacterSelect,
        "nothing entered"
    );
    assert_eq!(*rig.begun.borrow(), 1);
    // The link goes after it: the line is still fresh, and the loss is final.
    rig.c.app_mut().link_lost();
    rig.frames(3);
    assert_eq!(
        rig.c.app_mut().host_state().disconnect,
        Some(DisconnectNotice::ServerDied)
    );
    assert_eq!(rig.box_text(), None, "the old box stands");
    rig.door.reconnect_clock_ahead(600.0);
    rig.frames(5);
    assert_eq!(*rig.begun.borrow(), 1, "nothing was signed in to again");
    rig.c.shutdown();
}

/// Another client signing in to the account ends this one with character error 1: final.
#[test]
fn another_client_taking_the_account_is_final() {
    let (mut rig, mut shard) = Rig::in_world("reconnect-account-taken");
    shard.send(
        &mut rig.c,
        9,
        pyreal_protocol::write_blob(&pyreal_protocol::login::CharacterError { char_error: 1 })
            .expect("the error encodes"),
    );
    rig.frames(3);
    assert_eq!(
        rig.c.app_mut().host_state().disconnect,
        Some(DisconnectNotice::CharacterError(1))
    );
    assert_eq!(rig.box_text(), None, "the old box stands");
    rig.door.reconnect_clock_ahead(600.0);
    rig.frames(5);
    assert_eq!(*rig.begun.borrow(), 1);
    rig.c.shutdown();
}

/// With the option off a lost link ends at the old box.
#[test]
fn with_the_option_off_a_lost_link_ends_at_the_old_box() {
    let (mut rig, _silent) = Rig::in_world("reconnect-off");
    rig.c
        .app_mut()
        .shell_mut()
        .horizon_mut()
        .expect("up")
        .ui
        .options
        .reconnect = false;
    rig.c.app_mut().link_lost();
    rig.frames(3);
    assert_eq!(
        rig.c.app_mut().host_state().disconnect,
        Some(DisconnectNotice::ServerDied)
    );
    assert_eq!(rig.box_text(), None);
    rig.door.reconnect_clock_ahead(600.0);
    rig.frames(5);
    assert!(rig.c.app_mut().in_session(), "the box waits for its OK");
    assert_eq!(*rig.begun.borrow(), 1);
    rig.c.shutdown();
}

/// A sign-in the shard refuses because the account's last session is still closing is made
/// again a moment later, and stops at character select as a sign-in by hand does.
#[test]
fn an_account_in_use_at_sign_in_is_signed_in_to_again() {
    let mut rig = Rig::new("reconnect-in-use");
    let mut closing = rig.sign_in();
    closing.send(
        &mut rig.c,
        9,
        pyreal_protocol::write_blob(&pyreal_protocol::login::CharacterError { char_error: 1 })
            .expect("the error encodes"),
    );
    rig.until("the box", |r| r.box_text().is_some());
    let (text, trying) = rig.box_text().expect("the box");
    assert!(trying);
    assert!(
        text.ends_with("Pyreal will sign in again in 1 second."),
        "{text}"
    );
    rig.door.reconnect_clock_ahead(1.1);
    rig.frames(2);
    assert_eq!(*rig.begun.borrow(), 2, "signed in again");
    let mut shard = rig.shard();
    rig.list(&mut shard);
    rig.frames(2);
    assert_eq!(rig.phase(), GamePhase::CharacterSelect);
    assert_eq!(rig.box_text(), None);
    assert_eq!(rig.auto_login(), (false, None), "the player chooses");
    rig.c.shutdown();
}

/// A try the shard boots (a changed password, for one) is final: the box says why with an OK,
/// and the OK leaves the world list.
#[test]
fn a_try_the_shard_boots_is_final() {
    let (mut rig, _silent) = Rig::in_world("reconnect-booted");
    rig.c.app_mut().link_lost();
    rig.until("the lost link's box", |r| r.box_text().is_some());
    rig.press(ReconnectAsk::TryNow);
    rig.frames(2);
    let mut shard = rig.shard();
    shard.send(
        &mut rig.c,
        9,
        pyreal_protocol::write_blob(&pyreal_protocol::login::LoginAccountBooted {
            reason: Some(" because the password entered for this account was not correct".into()),
        })
        .expect("the boot encodes"),
    );
    rig.until("the box it gives up with", |r| {
        r.box_text().is_some_and(|(_, trying)| !trying)
    });
    let (text, _) = rig.box_text().expect("the box");
    assert_eq!(
        text,
        "You have been booted from Asheron's Call because the password entered for this \
         account was not correct."
    );
    rig.door.reconnect_clock_ahead(900.0);
    rig.frames(5);
    assert_eq!(*rig.begun.borrow(), 2, "nothing more is tried");
    rig.press(ReconnectAsk::Close);
    assert!(!rig.c.app_mut().in_session());
    assert_eq!(rig.box_text(), None);
    assert_eq!(rig.auto_login(), (false, None));
    rig.c.shutdown();
}

/// With the option off at sign-in nothing is kept to sign in again with, and turning it on in
/// the session brings nothing back: a lost link ends at the old box.
#[test]
fn with_the_option_off_no_password_is_kept_and_turning_it_on_waits_for_the_next_sign_in() {
    let mut rig = Rig::new("reconnect-keep-off");
    rig.option(false);
    let mut shard = rig.sign_in();
    assert!(!rig.door.reconnect_keeps_password());
    rig.list(&mut shard);
    rig.enter();
    rig.let_in(&mut shard);
    assert_eq!(rig.phase(), GamePhase::InWorld);
    rig.option(true);
    rig.frames(3);
    assert!(!rig.door.reconnect_keeps_password());
    rig.c.app_mut().link_lost();
    rig.frames(3);
    assert_eq!(rig.box_text(), None);
    rig.door.reconnect_clock_ahead(600.0);
    rig.frames(5);
    assert_eq!(*rig.begun.borrow(), 1, "nothing signed in again");
    rig.c.shutdown();
}

/// The option turned off in the session lets the kept password go at once, for good.
#[test]
fn turning_the_option_off_in_the_session_drops_the_kept_password_at_once() {
    let (mut rig, _shard) = Rig::in_world("reconnect-keep-turned-off");
    assert!(rig.door.reconnect_keeps_password());
    rig.option(false);
    rig.frames(1);
    assert!(!rig.door.reconnect_keeps_password());
    rig.option(true);
    rig.frames(3);
    assert!(!rig.door.reconnect_keeps_password());
    rig.c.shutdown();
}

/// A world whose policy refuses reconnecting has nothing kept for it, and a lost link there
/// ends at the old box.
#[test]
fn a_world_that_refuses_reconnecting_has_no_password_kept() {
    let (mut rig, _shard) = Rig::in_world("reconnect-keep-policy");
    assert!(rig.door.reconnect_keeps_password());
    // This client has no plugin host to hold a policy: the refusal is given by hand.
    rig.door.reconnect_world_refuses();
    rig.frames(1);
    assert!(!rig.door.reconnect_keeps_password());
    rig.c.app_mut().link_lost();
    rig.frames(3);
    assert_eq!(rig.box_text(), None);
    assert_eq!(*rig.begun.borrow(), 1, "nothing signed in again");
    rig.c.shutdown();
}

/// Log Out lets the kept password go with the session.
#[test]
fn log_out_drops_the_kept_password() {
    let (mut rig, _shard) = Rig::in_world("reconnect-keep-log-out");
    assert!(rig.door.reconnect_keeps_password());
    rig.c
        .app_mut()
        .shell_mut()
        .horizon_mut()
        .expect("the interface is up")
        .ui
        .front_door_requests
        .push(FrontDoorRequest::LogOut);
    rig.door.step(rig.c.app_mut());
    assert!(!rig.door.reconnect_keeps_password());
    rig.frames(3);
    assert!(!rig.door.reconnect_keeps_password());
    rig.c.shutdown();
}
