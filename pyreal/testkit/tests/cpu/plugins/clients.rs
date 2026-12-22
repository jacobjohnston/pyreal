//! The Clients list through the real plugin host: clients on one bus say what they are once a
//! second on the local peers and each hears the others; a client that stops is off the list a few
//! seconds later; a client refused by the server's own limit says so; and each button of the list
//! is one message that only the client it names carries out.

use pyreal_horizon::clients::ClientsRequest;
use pyreal_plugin_host::clients::{ClientRecord, Phase, Wish, GONE_SECS};
use pyreal_plugin_host::{LocalBus, PeerMessage, PluginPeers};
use pyreal_testkit::plugins::PluginRun;

/// A bus end that counts what its client sends.
#[derive(Debug)]
struct Counted {
    end: pyreal_plugin_host::BusEndpoint,
    sent: std::sync::Arc<std::sync::Mutex<Vec<PeerMessage>>>,
}

impl PluginPeers for Counted {
    fn send(&mut self, m: &PeerMessage) {
        self.sent.lock().unwrap().push(m.clone());
        self.end.send(m);
    }
    fn receive(&mut self) -> Vec<PeerMessage> {
        self.end.receive()
    }
}

struct Client {
    run: PluginRun,
    record: ClientRecord,
    sent: std::sync::Arc<std::sync::Mutex<Vec<PeerMessage>>>,
}

fn client(bus: &LocalBus, pid: u32, name: &str, phase: Phase) -> Client {
    let sent = std::sync::Arc::default();
    let mut run = PluginRun::new().with_peers(Box::new(Counted {
        end: bus.endpoint(),
        sent: std::sync::Arc::clone(&sent),
    }));
    run.host().set_client_id(pid);
    Client {
        run,
        record: ClientRecord {
            character: name.into(),
            world: "Leafcull".into(),
            world_slug: "custom-1".into(),
            address: "127.0.0.1:9000".into(),
            account: format!("acct-{pid}"),
            phase,
            doing: "Playing".into(),
            cpu: Some(0.02),
            memory: Some(610 << 20),
            power: Some(0.03),
            ..ClientRecord::default()
        },
        sent,
    }
}

/// Every client on for `secs`, a tenth of a second at a time, saying its record each frame.
fn together(clients: &mut [&mut Client], secs: f64) {
    let mut t = 0.0;
    while t < secs {
        for c in clients.iter_mut() {
            let r = c.record.clone();
            c.run.host().tell_clients(&r);
            c.run.advance(0.1);
        }
        t += 0.1;
    }
}

fn names(c: &mut Client) -> Vec<String> {
    let mut n: Vec<String> = c
        .run
        .host()
        .clients()
        .into_iter()
        .map(|r| r.character)
        .collect();
    n.sort();
    n
}

fn asks_sent(c: &Client) -> usize {
    c.sent
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m.channel == pyreal_plugin_host::clients::ASK)
        .count()
}

#[test]
fn one_client_alone_hears_nobody_and_four_hear_each_other() {
    let bus = LocalBus::new();
    let mut a = client(&bus, 101, "Aldric", Phase::InWorld);
    together(&mut [&mut a], 3.0);
    assert!(a.run.host().clients().is_empty());
    let own = a.record.clone();
    let view = pyreal_client::several::view(
        &ClientRecord {
            pid: 101,
            ..own.clone()
        },
        &a.run.host().clients(),
        false,
    );
    assert_eq!(view.rows.len(), 1);
    assert!(view.rows[0].this_client);

    let mut b = client(&bus, 102, "Mira", Phase::InWorld);
    let mut c = client(&bus, 103, "Borin", Phase::CharacterSelect);
    let mut d = client(&bus, 104, "Kaelis", Phase::SigningIn);
    together(&mut [&mut a, &mut b, &mut c, &mut d], 2.5);
    assert_eq!(names(&mut a), ["Borin", "Kaelis", "Mira"]);
    assert_eq!(names(&mut d), ["Aldric", "Borin", "Mira"]);
    // Once a second each: Aldric said five or six records in its five and a half seconds.
    let records = a
        .sent
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m.channel == pyreal_plugin_host::clients::CLIENT)
        .count();
    assert!(
        (5..=6).contains(&records),
        "{records} records in 5.5 seconds"
    );
    let heard = a.run.host().clients();
    let view = pyreal_client::several::view(&ClientRecord { pid: 101, ..own }, &heard, true);
    let rows: Vec<(u32, &str, bool)> = view
        .rows
        .iter()
        .map(|r| (r.pid, r.character.as_str(), r.signed_in))
        .collect();
    assert_eq!(
        rows,
        [
            (101, "Aldric", true),
            (102, "Mira", true),
            (103, "Borin", true),
            (104, "Kaelis", false)
        ]
    );
    assert_eq!(view.rows[1].memory, Some(610 << 20));
}

#[test]
fn a_client_that_stops_is_off_the_list_a_few_seconds_later() {
    let bus = LocalBus::new();
    let mut a = client(&bus, 201, "Aldric", Phase::InWorld);
    let mut b = client(&bus, 202, "Mira", Phase::InWorld);
    together(&mut [&mut a, &mut b], 1.5);
    assert_eq!(names(&mut a), ["Mira"]);
    drop(b);
    together(&mut [&mut a], GONE_SECS - 1.5);
    assert_eq!(names(&mut a), ["Mira"], "not gone at once");
    together(&mut [&mut a], 2.0);
    assert!(names(&mut a).is_empty());
}

#[test]
fn a_client_refused_by_the_servers_own_limit_says_so_in_the_list() {
    let bus = LocalBus::new();
    let mut a = client(&bus, 301, "Aldric", Phase::InWorld);
    let mut k = client(&bus, 302, "Kaelis", Phase::Refused);
    // Kaelis's sign-in on the server Aldric plays on was refused as full.
    let beside = a
        .run
        .host()
        .clients()
        .iter()
        .any(|r| pyreal_client::several::on_server(r, "127.0.0.1:9000"));
    assert!(!beside, "nobody heard yet");
    together(&mut [&mut a, &mut k], 1.5);
    let beside = k
        .run
        .host()
        .clients()
        .iter()
        .any(|r| pyreal_client::several::on_server(r, "127.0.0.1:9000"));
    k.record.refused = Some(pyreal_client::several::refusal_text(true, beside, None));
    together(&mut [&mut a, &mut k], 1.5);
    let heard = a.run.host().clients();
    let view = pyreal_client::several::view(&a.record, &heard, false);
    let row = view.rows.iter().find(|r| r.character == "Kaelis").unwrap();
    assert_eq!(
        row.refused.as_deref(),
        Some("Login failed. The server reported that it is full. The limit on simultaneous logins from this IP address may have been reached.")
    );
    assert!(!row.signed_in);
}

#[test]
fn show_low_power_and_log_out_each_send_one_request_that_only_its_client_takes() {
    let bus = LocalBus::new();
    let mut a = client(&bus, 401, "Aldric", Phase::InWorld);
    let mut b = client(&bus, 402, "Mira", Phase::InWorld);
    let mut c = client(&bus, 403, "Borin", Phase::InWorld);
    let mut d = client(&bus, 404, "Kaelis", Phase::InWorld);
    together(&mut [&mut a, &mut b, &mut c, &mut d], 1.2);
    for (request, wish) in [
        (ClientsRequest::Show(403), Wish::Show),
        (ClientsRequest::LowPower(403), Wish::LowPower),
        (ClientsRequest::LogOut(403), Wish::LogOut),
    ] {
        let before = asks_sent(&a);
        let (send, here) = pyreal_client::several::route(401, request);
        assert_eq!(here, None);
        a.run.host().ask_client(send.expect("one message"));
        assert_eq!(asks_sent(&a) - before, 1, "{request:?}");
        together(&mut [&mut a, &mut b, &mut c, &mut d], 0.2);
        assert_eq!(c.run.host().take_client_asks(), [wish], "{request:?}");
        for other in [&mut a, &mut b, &mut d] {
            assert!(
                other.run.host().take_client_asks().is_empty(),
                "{request:?}"
            );
        }
    }
    // Log Out All and the switch: one message, which every other client takes.
    for (request, wish) in [
        (ClientsRequest::LogOutAll, Wish::LogOut),
        (
            ClientsRequest::BackgroundLowPower(true),
            Wish::BackgroundLowPower(true),
        ),
    ] {
        let before = asks_sent(&a);
        let (send, here) = pyreal_client::several::route(401, request);
        assert_eq!(here, Some(wish));
        a.run.host().ask_client(send.expect("one message"));
        assert_eq!(asks_sent(&a) - before, 1);
        together(&mut [&mut a, &mut b, &mut c, &mut d], 0.2);
        for other in [&mut b, &mut c, &mut d] {
            assert_eq!(other.run.host().take_client_asks(), [wish], "{request:?}");
        }
        assert!(a.run.host().take_client_asks().is_empty());
    }
}
