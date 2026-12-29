//! A GDLE server's data check, end to end: a socket-free session signs in to a stand-in that sends
//! what GDLE sends after the login (`0xF658` with the characters, then `0xF7E5`), reads the
//! client's `0xF7E6` as GDLE does and compares the portal's and the cell's iteration records with
//! its own files' byte for byte. A difference is a `NetError` for a wrong client version, out of
//! sequence, and the end of the connection; no file is ever sent. A world with ClassicDereth's
//! files (Seedsow, Snowreap) therefore ends every session over the End of Retail set, and the
//! client says why; over a set that reports what ClassicDereth's does, the session goes on.

use std::path::{Path, PathBuf};

use pyreal_client::app::App;
use pyreal_client_contract::disconnect::FILES_REFUSED;
use pyreal_client_contract::pregame::{DisconnectNotice, GamePhase};
use pyreal_client_runtime::config::Config;
use pyreal_client_runtime::net::ClientNetwork;
use pyreal_client_runtime::present::NullPresentation;
use pyreal_dat::testing::ScratchDir;
use pyreal_dat::{divine::ITERATION_LIST, DatFile, ModernDat};
use pyreal_primitives::LocalTime;
use pyreal_protocol::admin::{DddEndDdd, DddInterrogation};
use pyreal_protocol::login::LoginCharacterSet;
use pyreal_transport::conn::{ConnectRequest, NetErrorCode};
use pyreal_transport::{
    CryptoSystem, Fragment, FragmentHeader, OutPacket, PacketFlags, ParsedPacket, ProtoHeader,
};

const PEER: &str = "127.0.0.1:19060";
const RECIPIENT: u16 = 0xB;
const SEED: u32 = 0xDEAD_BEEF;

/// A file's iteration record of one run up to `n`, as it lies in the file.
fn record(n: i32) -> [u8; 12] {
    let mut out = [0; 12];
    for (at, v) in out.as_chunks_mut::<4>().0.iter_mut().zip([n, -n, 1]) {
        *at = v.to_le_bytes();
    }
    out
}

/// The stand-in: its own files' iteration records, and its end of the link.
struct Gdle {
    portal: [u8; 12],
    cell: [u8; 12],
    crypto: CryptoSystem,
    seq: u32,
    blob: u32,
}

impl Gdle {
    fn new(portal: i32, cell: i32) -> Self {
        Self {
            portal: record(portal),
            cell: record(cell),
            crypto: CryptoSystem::new(SEED),
            seq: 1,
            blob: 0,
        }
    }

    fn feed(app: &mut App, raw: &[u8]) {
        let now = LocalTime(app.clock().local_time);
        app.replay_network_mut()
            .expect("the endpoint is attached")
            .feed(raw, PEER.parse().expect("an address"), now);
        for _ in 0..2 {
            assert!(app.frame());
        }
    }

    /// A packet out of sequence and unencrypted, with one optional header.
    fn loose(header: u32, body: Vec<u8>) -> Vec<u8> {
        let mut p = OutPacket::new(ProtoHeader {
            rec_id: RECIPIENT,
            iteration: 1,
            ..ProtoHeader::default()
        });
        p.add_optional_header(header, body).expect("a header");
        p.serialize(None).expect("a packet")
    }

    fn accept_login(app: &mut App) {
        let grant = ConnectRequest {
            server_time: 1234.5,
            cookie: 0x4399_1E0B_588A_C8BE,
            net_id: 1,
            outgoing_seed: SEED,
            incoming_seed: 0x1234_5678,
        };
        Self::feed(
            app,
            &Self::loose(PacketFlags::CONNECT_REQUEST, grant.to_bytes().to_vec()),
        );
    }

    fn send(&mut self, app: &mut App, queue: u16, bytes: &[u8]) {
        self.blob += 1;
        self.seq += 1;
        let mut p = OutPacket::new(ProtoHeader {
            seq_id: self.seq,
            rec_id: RECIPIENT,
            iteration: 1,
            ..ProtoHeader::default()
        });
        p.add_fragment(Fragment::new(
            FragmentHeader {
                blob_id_low: self.blob,
                blob_id_high: 0x8000_0000,
                num_frags: 1,
                blob_frag_size: 0,
                blob_num: 0,
                queue_id: queue,
            },
            bytes.to_vec(),
        ))
        .expect("one fragment");
        let raw = p.serialize(Some(self.crypto.next())).expect("a packet");
        Self::feed(app, &raw);
    }

    /// The client's `0xF7E6`, put together from what it sent.
    fn answer(app: &mut App) -> Vec<u8> {
        let mut parts: Vec<(u32, u16, Vec<u8>)> = Vec::new();
        for _ in 0..20 {
            assert!(app.frame());
            let net = app.replay_network_mut().expect("the endpoint is attached");
            for (raw, _) in net.take_outgoing() {
                for f in ParsedPacket::parse(&raw).expect("a packet").fragments {
                    parts.push((f.header.blob_id_low, f.header.blob_num, f.payload.clone()));
                }
            }
        }
        parts.sort();
        let of = parts
            .iter()
            .find(|(_, n, d)| *n == 0 && d.starts_with(&0xF7E6u32.to_le_bytes()))
            .expect("the client answered the interrogation")
            .0;
        let blob: Vec<u8> = parts
            .into_iter()
            .filter(|(id, ..)| *id == of)
            .flat_map(|(.., d)| d)
            .collect();
        blob[4..].to_vec()
    }

    /// GDLE's reading of the answer: whether the portal and the cell are its own. Three dwords a
    /// file, whatever the file; the language file is not compared.
    fn matches(&self, answer: &[u8]) -> (bool, bool) {
        let dword = |at: usize| {
            u32::from_le_bytes(
                answer[at..at + 4]
                    .try_into()
                    .expect("a dword in the answer"),
            )
        };
        let (mut portal, mut cell) = (true, true);
        for i in 0..dword(4) as usize {
            let at = 8 + i * 20;
            let theirs = &answer[at + 8..at + 20];
            match (dword(at), dword(at + 4)) {
                (0, 1) => portal = theirs == self.portal,
                (1, 2) => cell = theirs == self.cell,
                _ => {}
            }
        }
        (portal, cell)
    }
}

/// A folder in `scratch` that reports what ClassicDereth's files do: the End of Retail files, with
/// a copy of the cell whose iteration record is ClassicDereth's.
fn classicdereth_counts(scratch: &Path) -> PathBuf {
    use std::io::{Seek, SeekFrom, Write};
    let later = pyreal_dat::testing::dat_dir();
    let dir = scratch.join("classicdereth");
    std::fs::create_dir_all(&dir).expect("a folder");
    for dat in [ModernDat::Portal, ModernDat::Cell, ModernDat::Local] {
        std::fs::copy(dat.in_dir(&later), dat.in_dir(&dir)).expect("a copy");
    }
    let cell = ModernDat::Cell.in_dir(&dir);
    let at = DatFile::open(&cell)
        .expect("the cell opens")
        .entry(ITERATION_LIST)
        .expect("an iteration record")
        .offset;
    let mut perms = std::fs::metadata(&cell).expect("the copy").permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&cell, perms).expect("writable");
    let mut f = std::fs::File::options()
        .write(true)
        .open(&cell)
        .expect("the copy opens");
    // A block starts with the next one's offset.
    f.seek(SeekFrom::Start(u64::from(at) + 4)).expect("a seek");
    f.write_all(&record(4)).expect("the record");
    dir
}

/// A client over the files in `dat_dir` signed in to a GDLE world whose own files are `portal`
/// and `cell`: the client after the server's check, and what the check found.
fn signed_in(scratch: &Path, dat_dir: PathBuf, portal: i32, cell: i32) -> (App, (bool, bool)) {
    let mut app = App::with_presentation(
        Config {
            headless: true,
            sound: false,
            ui: true,
            preferences_file: scratch.join("prefs.ini"),
            dat_dir,
            ..Default::default()
        },
        Box::new(NullPresentation::new(800, 600)),
    )
    .expect("the application comes up with a null presentation");
    app.start_shell().expect("the UI shell comes up");
    let net = ClientNetwork::new(PEER, 7304, "player:secret", "", 0).expect("an endpoint");
    app.attach_replay_network(net)
        .map_err(|_| ())
        .expect("the endpoint attaches");
    assert!(app.frame());

    let mut server = Gdle::new(portal, cell);
    Gdle::accept_login(&mut app);
    let characters = LoginCharacterSet {
        account: "player".into(),
        ..Default::default()
    };
    server.send(
        &mut app,
        9,
        &pyreal_protocol::write_blob(&characters).expect("0xF658"),
    );
    let ask = DddInterrogation {
        servers_region: 1,
        name_rule_language: 1,
        ..Default::default()
    };
    server.send(
        &mut app,
        5,
        &pyreal_protocol::write_blob(&ask).expect("0xF7E5"),
    );
    assert!(app.host_state().received_set, "the characters came");

    let found = server.matches(&Gdle::answer(&mut app));
    if found == (true, true) {
        server.send(
            &mut app,
            5,
            &pyreal_protocol::write_blob(&DddEndDdd).expect("0xF7EA"),
        );
    } else {
        Gdle::feed(
            &mut app,
            &Gdle::loose(
                PacketFlags::NET_ERROR,
                NetErrorCode::NetVersionMismatch.pack().to_vec(),
            ),
        );
    }
    (app, found)
}

fn scratch(tag: &str) -> ScratchDir {
    assert!(pyreal_dat::testing::have_dats(), "set PYREAL_TEST_DAT_DIR");
    ScratchDir::new(tag).expect("a scratch folder")
}

#[test]
fn a_gdle_world_with_other_files_ends_the_session_after_the_characters_come() {
    // ClassicDereth's own counts, as Seedsow's server has them.
    let scratch = scratch("gdle-check-other");
    let (app, found) = signed_in(scratch.path(), pyreal_dat::testing::dat_dir(), 2072, 4);
    assert_eq!(
        found,
        (true, false),
        "the cell file is the one that differs"
    );
    let hs = app.host_state();
    assert_eq!(
        hs.phase,
        GamePhase::Disconnected(DisconnectNotice::Net(
            NetErrorCode::NetVersionMismatch.id_string().into()
        ))
    );
    assert_eq!(hs.error.as_deref(), Some(FILES_REFUSED));
}

#[test]
fn a_gdle_world_with_the_retail_files_goes_on_to_character_select() {
    let scratch = scratch("gdle-check-same");
    let (app, found) = signed_in(scratch.path(), pyreal_dat::testing::dat_dir(), 2072, 982);
    assert_eq!(found, (true, true));
    let hs = app.host_state();
    assert_eq!(hs.error, None);
    assert_eq!(hs.phase, GamePhase::CharacterSelect);
}

#[test]
fn a_gdle_world_with_classicdereths_files_goes_on_to_character_select_over_its_own() {
    let scratch = scratch("gdle-check-classicdereth");
    let dir = classicdereth_counts(scratch.path());
    let (app, found) = signed_in(scratch.path(), dir, 2072, 4);
    assert_eq!(found, (true, true));
    let hs = app.host_state();
    assert_eq!(hs.error, None);
    assert_eq!(hs.phase, GamePhase::CharacterSelect);
}
