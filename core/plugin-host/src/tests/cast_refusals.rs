//! What a plugin is told of a cast the server refused in words, and what its next one waits for;
//! RynthSuite's own casts are read and sent as they were before either.

use crate::actions::{plan_for, ActionQueue, Settled};
use crate::automation::metas::RUNNER;
use crate::automation::NATIVE;
use pyreal_client_contract::chat::interface::ChatMessage;
use pyreal_client_contract::feedback::Feedback;
use pyreal_client_contract::UiRequest;
use pyreal_client_model::cmd::CommandInterp;
use pyreal_client_model::{Weenie, World};
use pyreal_client_runtime::frame_hook::{HookFrame, Outcome};
use pyreal_plugin_api::Value;
use pyreal_primitives::ObjectId;

const PLUGIN: &str = "test.plugin";
const PLAYER: ObjectId = ObjectId(0x5000_0001);
const WAND: ObjectId = ObjectId(0x8000_0D20);
const FRIEND: ObjectId = ObjectId(0x8000_0D21);
/// The target is out of the spell's reach.
const OUT_OF_REACH: u32 = 0x0550;
const FRAME: f64 = 0.05;

/// A character in the magic stance.
#[derive(Debug)]
struct Caster;

impl pyreal_client_contract::view::GameView for Caster {
    fn player(&self) -> Option<ObjectId> {
        Some(PLAYER)
    }
    fn combat_mode(&self) -> u32 {
        pyreal_client_contract::combat_mode::MAGIC
    }
}

/// The queue in a world with a wielded wand, its uses and casts counted as the client counts them.
struct Casting {
    actions: ActionQueue,
    world: World,
    table: CommandInterp,
    time: f64,
}

impl Casting {
    fn new() -> Self {
        let mut world = World::new();
        world.player = Some(PLAYER);
        for id in [WAND, FRIEND] {
            let mut w = Weenie::new(id);
            w.valid = true;
            if id == WAND {
                w.pwd.wielder_id = Some(PLAYER);
                w.pwd.obj_type = pyreal_rules::weenie::item_type::CASTER;
            }
            world.tables.weenies.insert(id, w);
        }
        Self {
            actions: ActionQueue::default(),
            world,
            table: CommandInterp::new(),
            time: 10.0,
        }
    }

    fn ask(&mut self, owner: &str, action: &str) {
        let args = match action {
            "magic.cast" => Value::map().with("spell", 1),
            "act.select" => Value::map().with("id", i64::from(FRIEND.0)),
            _ => Value::map()
                .with("item", i64::from(WAND.0))
                .with("target", i64::from(FRIEND.0)),
        };
        let frame = HookFrame::new(
            &Caster,
            &self.world,
            &self.table,
            self.time,
            self.time,
            &[],
            &[],
        );
        let plan = plan_for(owner, action, &args, &frame).expect("planned");
        self.actions.push(owner, plan, self.time).expect("queued");
    }

    /// A frame in which the server says these: what it settled, and what was sent.
    fn frame(&mut self, chat: &[ChatMessage], ends: &[Outcome]) -> (Vec<Settled>, Vec<UiRequest>) {
        self.time += FRAME;
        let busy = &mut self.world.magic.busy_count;
        for _ in ends.iter().filter(|o| matches!(o, Outcome::UseDone { .. })) {
            *busy = busy.saturating_sub(1);
        }
        let mut frame = HookFrame::new(
            &Caster,
            &self.world,
            &self.table,
            self.time,
            self.time,
            chat,
            &[],
        )
        .with_outcomes(ends);
        let settled = self.actions.settle(&frame);
        self.actions.start(&mut frame);
        let sent: Vec<UiRequest> = frame
            .into_output()
            .take_marked_requests()
            .into_iter()
            .map(|(r, _)| r)
            .collect();
        for r in &sent {
            if matches!(r, UiRequest::CastSpell { .. } | UiRequest::UseOn { .. }) {
                self.world.magic.busy_count += 1;
            }
        }
        (settled, sent)
    }

    /// Whether the next quiet frame sent a use or a cast.
    fn sends(&mut self) -> bool {
        !self.frame(&[], &[]).1.is_empty()
    }

    /// `owner`'s cast sent, and refused once the character has said its words.
    fn refused_after_words(&mut self, owner: &str) {
        self.ask(owner, "magic.cast");
        assert!(self.sends());
        self.frame(&[words()], &[]);
        let (settled, _) = self.frame(&[], &[done(OUT_OF_REACH)]);
        assert_eq!(settled[0].result, Err("failed (0x0550)".into()));
    }
}

fn said(feedback: Feedback, body: &str, spell_words: bool) -> ChatMessage {
    ChatMessage {
        feedback,
        ty: 0,
        body: body.to_owned(),
        prefix: None,
        window: 0,
        spell_words,
    }
}

/// A transient line of the server's.
fn line(body: &str) -> ChatMessage {
    said(Feedback::SERVER_TRANSIENT, body, false)
}

/// The character heard saying a spell's words.
fn words() -> ChatMessage {
    said(Feedback::ORDINARY, "You say, \"Malar Cazael\"", true)
}

const fn done(failure: u32) -> Outcome {
    Outcome::UseDone { failure }
}

const fn error(code: u32) -> Outcome {
    Outcome::WeenieError { code }
}

#[test]
fn a_cast_refused_in_words_fails_for_a_plugin_and_rynthsuite_reads_it_as_before() {
    type Frames = Vec<(Vec<ChatMessage>, Vec<Outcome>)>;
    let ok = || Ok(Value::Nil);
    let no = |why: &str| Err(why.to_owned());
    let others = said(Feedback::ORDINARY, "Bob says, \"Malar Cazael\"", true);
    // What the server says, frame by frame; how it ends for a plugin, and for RynthSuite.
    let casts: Vec<(Frames, _, _)> = vec![
        (
            vec![(vec![line("No spell for them.")], vec![done(0)])],
            no("refused (No spell for them.)"),
            ok(),
        ),
        (
            vec![
                (vec![line("Not on them.")], vec![]),
                (vec![], vec![done(0)]),
            ],
            no("refused (Not on them.)"),
            ok(),
        ),
        // Another's spell words begin no cast of the character's.
        (
            vec![(vec![others, line("Not now.")], vec![done(0)])],
            no("refused (Not now.)"),
            ok(),
        ),
        (
            vec![(vec![], vec![error(0x03FF), done(0)])],
            no("refused (0x03FF)"),
            no("refused (0x03FF)"),
        ),
        (
            vec![(
                vec![],
                vec![error(0x03FF), Outcome::AttackCommenced, done(0)],
            )],
            no("refused (0x03FF)"),
            ok(),
        ),
        // An error that comes after the end is not the cast's.
        (vec![(vec![], vec![done(0), error(0x03FF)])], ok(), ok()),
        (
            vec![
                (vec![words()], vec![]),
                (vec![line("You're exhausted!")], vec![done(0)]),
            ],
            ok(),
            ok(),
        ),
        (
            vec![
                (vec![line("Someone is busy.")], vec![]),
                (vec![words()], vec![]),
                (vec![], vec![done(0)]),
            ],
            ok(),
            ok(),
        ),
        // Linked with a portal.
        (
            vec![(vec![], vec![error(0x04A1)]), (vec![], vec![done(0)])],
            ok(),
            ok(),
        ),
        (
            vec![(vec![line("Not on them.")], vec![done(0x0402)])],
            no("failed (0x0402)"),
            no("failed (0x0402)"),
        ),
        (vec![(vec![], vec![done(0)])], ok(), ok()),
    ];
    // A caster's own spell has no words, so a line counts whenever it comes.
    let wands: Vec<(Frames, _, _)> = vec![
        (
            vec![(vec![line("Not with a wand.")], vec![done(0)])],
            no("refused (Not with a wand.)"),
            ok(),
        ),
        (
            vec![(vec![], vec![error(0x03FF), done(0)])],
            no("refused (0x03FF)"),
            ok(),
        ),
        (vec![(vec![], vec![done(0)])], ok(), ok()),
    ];
    for (action, cases) in [("magic.cast", casts), ("act.use_on", wands)] {
        for (i, (frames, plugin, suite)) in cases.into_iter().enumerate() {
            for (owner, expected) in [(PLUGIN, &plugin), (NATIVE, &suite), (RUNNER, &suite)] {
                let mut c = Casting::new();
                c.ask(owner, action);
                assert!(c.sends());
                let mut results = Vec::new();
                for (chat, ends) in &frames {
                    results.extend(c.frame(chat, ends).0.into_iter().map(|s| s.result));
                }
                assert_eq!(
                    results,
                    std::slice::from_ref(expected),
                    "{owner} {action} {i}"
                );
            }
        }
    }
}

#[test]
fn a_plugins_next_cast_waits_for_the_second_end_of_the_refused_one() {
    // The end comes: the next cast goes then, and is answered by its own.
    let mut c = Casting::new();
    c.refused_after_words(PLUGIN);
    c.ask(PLUGIN, "magic.cast");
    for _ in 0..10 {
        assert!(!c.sends(), "sent before the server was done");
    }
    let (settled, sent) = c.frame(&[], &[done(0)]);
    assert!(settled.is_empty() && sent.len() == 1);
    let (settled, _) = c.frame(&[], &[done(0x0402)]);
    assert_eq!(settled[0].result, Err("failed (0x0402)".into()));

    // None comes: the next goes after two seconds.
    let mut c = Casting::new();
    c.refused_after_words(PLUGIN);
    c.ask(PLUGIN, "magic.cast");
    let refused = c.time;
    while !c.sends() {
        assert!(c.time - refused < 3.0, "held up for good");
    }
    assert!((c.time - refused - 2.0).abs() < 2.0 * FRAME);

    // Refused before the words, or for another reason, or "too busy": nothing is owed.
    for (said, why) in [
        (None, OUT_OF_REACH),
        (Some(words()), 0x0402),
        (Some(words()), 0x001D),
    ] {
        let mut c = Casting::new();
        c.ask(PLUGIN, "magic.cast");
        assert!(c.sends());
        c.frame(said.as_slice(), &[]);
        c.ask(PLUGIN, "magic.cast");
        let (_, sent) = c.frame(&[], &[done(why)]);
        assert_eq!(sent.len(), 1, "{why:04X}");
    }

    // A wand's own spell has no words, so its refusal is always waited on.
    let mut c = Casting::new();
    c.ask(PLUGIN, "act.use_on");
    assert!(c.sends());
    c.ask(PLUGIN, "magic.cast");
    assert!(c.frame(&[], &[done(OUT_OF_REACH)]).1.is_empty());
    assert!(!c.sends());
    assert_eq!(c.frame(&[], &[done(0)]).1.len(), 1);
}

#[test]
fn rynthsuite_never_waits_for_the_second_end_of_a_refused_cast() {
    for own in [NATIVE, RUNNER] {
        for refused in [PLUGIN, own] {
            let mut c = Casting::new();
            c.refused_after_words(refused);
            c.ask(own, "magic.cast");
            assert!(c.sends(), "{own} after {refused}");
            // The second end answers it, as it always has.
            let (settled, _) = c.frame(&[], &[done(0)]);
            assert_eq!(settled[0].result, Ok(Value::Nil), "{own} after {refused}");
        }
    }
}

#[test]
fn a_plugins_waiting_cast_never_holds_rynthsuite_back() {
    for own in [NATIVE, RUNNER] {
        let mut c = Casting::new();
        c.refused_after_words(PLUGIN);
        c.ask(PLUGIN, "magic.cast");
        c.ask(PLUGIN, "act.select");
        assert!(!c.sends());
        assert!(!c.actions.is_acting(), "the sorter goes on meanwhile");
        c.ask(own, "act.use_on");
        assert!(c.actions.is_acting());
        let (_, sent) = c.frame(&[], &[]);
        assert!(matches!(sent[..], [UiRequest::UseOn { .. }]), "{sent:?}");
        // Then the plugin's, in the order it asked for them.
        let (settled, sent) = c.frame(&[], &[done(0)]);
        assert_eq!(settled[0].plugin, own);
        assert!(
            matches!(sent[..], [UiRequest::CastSpell { .. }]),
            "{sent:?}"
        );
        assert!(c.actions.is_acting());
    }
}
