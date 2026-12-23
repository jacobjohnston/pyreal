//! Several players in one world: `cargo xtask rynth-sim party/<scenario>`.
//!
//! Each player ([`seat`]) is a whole client with its own account, settings and RynthSuite folder,
//! on a thread of its own, as the client keeps much of its state to its thread. The server and the
//! clients step together: all of them draw step N while the server works on it, and no step begins
//! before every one has answered the last, so the threads' order changes nothing and a seed plays
//! out the same each time.
//!
//! The players' scripts and the checks are the scenario's ([`script`]); [`books`] keeps the record
//! and does the checking, from the server's own account of who holds what.

pub mod books;
pub mod navigate;
pub mod script;
pub mod seat;

use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};

use super::{pipe, settings, RunPaths, FRAME, TICKS_PER_FRAME};
use seat::{Done, Frame, Seat, WORLD};

pub use script::Party;

/// Seconds a run goes on once every script has ended, for the lines that follow.
const AFTER_SCRIPTS: f64 = 5.0;
/// Seconds everyone has to be in the world.
const TO_ENTER: f64 = 120.0;
/// A whole client's frame goes deeper than a thread's usual stack.
const STACK: usize = 64 << 20;

struct Chair {
    name: String,
    to: Sender<Frame>,
    from: Receiver<Done>,
    thread: std::thread::JoinHandle<()>,
    inbox: Vec<(u8, Vec<u8>)>,
}

/// Run `p` and write its results; the results' summary.
///
/// # Errors
/// A server or a client that does not come up or stops.
#[allow(clippy::too_many_lines)]
pub fn run(
    p: &Party,
    paths: &RunPaths,
    seed: u64,
    quiet: bool,
) -> Result<super::report::Results, String> {
    let wall = Instant::now();
    // The run's folder is its own, made new.
    let out = &paths.out;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let out = &out.canonicalize().map_err(|e| e.to_string())?;
    let folders: Vec<_> = p
        .players
        .iter()
        .map(|x| out.join(x.name.to_lowercase().replace(' ', "-")))
        .collect();
    let recipes = script::folder().join("recipes");
    let mut cast = Vec::new();
    for (x, folder) in p.players.iter().zip(&folders) {
        if folder.exists() {
            std::fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        }
        let set = folder.join("settings");
        std::fs::create_dir_all(&set).map_err(|e| e.to_string())?;
        settings::change_character_settings(&set, WORLD, &x.name, &x.settings)?;
        for (name, text) in &x.files {
            let file = folder.join("RynthSuite").join(WORLD).join(name);
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        let mut row = json!({
            "name": x.name,
            "recipe": recipes.join(format!("{}.json", x.recipe)),
            "at": x.at,
            "pk": x.pk,
            "items": x.items.iter().map(|i| json!({"class": i.class, "count": i.count}))
                .collect::<Vec<_>>(),
        });
        if x.every_spell {
            row["spells"] = json!(recipes.join("every-spell.json"));
        }
        cast.push(row);
    }
    let cast_file = out.join("cast.json");
    std::fs::write(&cast_file, json!({ "players": cast }).to_string())
        .map_err(|e| e.to_string())?;
    let policy = match &p.policy {
        Some(t) => {
            let file = out.join("policy.toml");
            std::fs::write(&file, toml::to_string(t).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            Some(file.display().to_string())
        }
        None => None,
    };
    let mut args: Vec<String> = vec![
        "--dats".into(),
        paths.dats.display().to_string(),
        "--pack".into(),
        paths.pack.display().to_string(),
        "--cast".into(),
        cast_file.display().to_string(),
        "--seed".into(),
        seed.to_string(),
        "--world-name".into(),
        WORLD.into(),
        "--log".into(),
        out.join("server.log").display().to_string(),
    ];
    for line in &p.console_after {
        args.extend(["--console-after".to_owned(), line.clone()]);
    }
    let mut server = pipe::Server::start(&paths.server, &args, &p.console)?;
    let made: Vec<Value> = server
        .hello
        .get("players")
        .and_then(Value::as_array)
        .cloned()
        .ok_or("the server made no players: it is older than this scenario")?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let ids: BTreeMap<String, u32> = made
        .iter()
        .filter_map(|m| {
            let id = m.get("id").and_then(Value::as_u64)?;
            Some((text(m, "character"), u32::try_from(id).ok()?))
        })
        .collect();
    let mut chairs = Vec::with_capacity(p.players.len());
    for (i, ((x, folder), m)) in p.players.iter().zip(&folders).zip(&made).enumerate() {
        let seat = Seat {
            player: x.clone(),
            account: text(m, "account"),
            folder: folder.clone(),
            policy: policy.clone(),
            paths: paths.clone(),
            seed: seed.wrapping_mul(1009).wrapping_add(i as u64),
            ids: ids.clone(),
        };
        let (to, steps) = channel();
        let (answers, from) = channel();
        let thread = std::thread::Builder::new()
            .name(x.name.clone())
            .stack_size(STACK)
            .spawn(move || seat::play(&seat, &steps, &answers))
            .map_err(|e| e.to_string())?;
        chairs.push(Chair {
            name: x.name.clone(),
            to,
            from,
            thread,
            inbox: Vec::new(),
        });
    }
    // Every client is up before the first step.
    for c in &chairs {
        answer(c)?;
    }
    let mut books = books::Books::new(p, seed, out)?;
    let mut t = 0.0_f64;
    let mut begun = false;
    let mut ends_at = p.minutes * 60.0;
    let mut facts: Arc<Vec<Value>> = Arc::default();
    let mut outbox: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut console: Vec<String> = Vec::new();
    let mut next_note = 60.0;
    let mut timed_out = true;
    while t < ends_at + 1e-9 {
        server.send_step(TICKS_PER_FRAME, &outbox, &console)?;
        outbox.clear();
        console.clear();
        t += FRAME;
        for c in &mut chairs {
            let f = Frame {
                t,
                datagrams: std::mem::take(&mut c.inbox),
                facts: facts.clone(),
                begin: begun,
            };
            if c.to.send(f).is_err() {
                return Err(format!("{}'s client is gone", c.name));
            }
        }
        let mut all_in = true;
        let mut all_done = true;
        for (i, c) in chairs.iter().enumerate() {
            let d = answer(c)?;
            let base = u8::try_from(i * 2).map_err(|_| "too many players")?;
            outbox.extend(d.datagrams.into_iter().map(|(p, b)| (base + p, b)));
            console.extend(d.console);
            for e in d.events {
                books.event(t, &c.name, e);
            }
            all_in &= d.in_world;
            all_done &= d.finished;
        }
        let reply = server.read_reply()?;
        for (port, bytes) in reply.datagrams {
            if let Some(c) = chairs.get_mut(usize::from(port / 2)) {
                c.inbox.push((port % 2, bytes));
            }
        }
        for f in &reply.facts {
            books.fact(f);
        }
        for line in super::trace::LINES
            .lock()
            .map(|mut l| std::mem::take(&mut *l))
            .unwrap_or_default()
        {
            books.event(t, "", json!({"kind": "trace", "text": line}));
        }
        books.balance(t);
        facts = Arc::new(reply.facts);
        if !begun {
            if all_in {
                begun = true;
                ends_at += t;
                books.begin(t);
            } else if t > TO_ENTER {
                return Err("not everyone entered the world in two minutes".into());
            }
        }
        if begun && all_done && timed_out {
            timed_out = false;
            ends_at = t + AFTER_SCRIPTS;
        }
        if !quiet && t >= next_note {
            next_note += 60.0;
            eprintln!(
                "rynth-sim: {} {:.0} min, {:.0}x",
                p.name,
                t / 60.0,
                t / wall.elapsed().as_secs_f64()
            );
        }
    }
    for c in chairs {
        drop(c.to);
        let _ = c.thread.join();
    }
    server.quit();
    books.finish(t, timed_out, wall.elapsed().as_secs_f64())
}

fn answer(c: &Chair) -> Result<Done, String> {
    let d = c
        .from
        .recv()
        .map_err(|_| format!("{}'s client stopped", c.name))?;
    match d.failed {
        Some(why) => Err(format!("{}: {why}", c.name)),
        None => Ok(d),
    }
}
