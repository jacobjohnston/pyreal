//! The screens before any world, as the host hands them over: the player's worlds, their data
//! files and what the last request came to ([`FrontDoorView`]), and what the player asked of
//! them ([`FrontDoorRequest`]), for the host to carry out. The host keeps the worlds, the
//! accounts and the passwords; the interface only shows them.

/// One world on the player's list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldRow {
    /// Its id among the worlds.
    pub slug: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    /// The account last played there.
    pub account: Option<String>,
    /// Whether that account's password is kept.
    pub password_saved: bool,
    /// Every account kept for it, in the order first used.
    pub accounts: Vec<KeptAccount>,
}

/// An account kept for a world.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptAccount {
    pub name: String,
    /// Whether its password is kept.
    pub password_saved: bool,
}

/// One world of the list of known worlds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListedRow {
    /// Its id in the list.
    pub slug: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    /// The server software it runs, by name.
    pub emulator: String,
    /// Its rules (`PvE` or `PvP`), when the list says.
    pub ruleset: Option<String>,
    /// How settled it is (`Stable`, `Development`), when the list says.
    pub maturity: Option<String>,
    pub description: Option<String>,
    /// Whether it is on the player's list already.
    pub added: bool,
}

/// The list of known worlds, as the host last read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirectoryView {
    pub worlds: Vec<ListedRow>,
    /// Whether the list is being read now.
    pub reading: bool,
    /// Where and when the copy shown was read, or why there is none, in words.
    pub note: Option<String>,
}

/// The data files the client plays with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatsView {
    /// The folder they are looked for in, with the folders inside it.
    pub folder: Option<String>,
    /// Whether the later files are there and read.
    pub ready: bool,
    /// The folders and data files read so far, while the folder is being scanned.
    pub scanning: Option<(usize, usize)>,
    /// Whether a scan has ended this run, and whether its time ran out.
    pub scanned: bool,
    pub late: bool,
    /// Each set of files, in the order of [`DatsFolder::ALL`].
    pub sets: [DatsRow; 4],
}

impl DatsView {
    /// Whether the set was found.
    #[must_use]
    pub fn has(&self, folder: DatsFolder) -> bool {
        self.sets[folder as usize].mark.found()
    }
}

/// One set of data files on the checklist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatsRow {
    pub mark: DatsMark,
    /// Where its files are, from the folder scanned.
    pub place: Option<String>,
    /// What there is to say of them.
    pub note: Option<String>,
}

/// How a set of data files stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DatsMark {
    /// Not looked for yet.
    #[default]
    Unknown,
    Looking,
    Checking,
    Found,
    /// Found, with contents that are not the released files'.
    Modified,
    /// Found, in a version its servers don't use.
    WrongVersion,
    Missing,
}

impl DatsMark {
    #[must_use]
    pub fn found(self) -> bool {
        matches!(self, Self::Found | Self::Modified | Self::WrongVersion)
    }
}

/// A newer Pyreal the host found, shown on the world list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateNotice {
    /// As the player reads it: `0.7.0`, or `0.7.0 Preview 2`.
    pub version: String,
    pub stage: UpdateStage,
}

/// How far the update to a newer release is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateStage {
    /// This copy is not updated in place: its button opens the download page.
    #[default]
    Page,
    /// It can be downloaded and installed here.
    Offered,
    Downloading {
        percent: u8,
    },
    /// Being checked and unpacked.
    Preparing,
    /// The player's Cancel is being followed.
    Stopping,
    /// A restart installs it.
    Ready,
    /// Why it did not work, and whether trying again here may.
    Failed {
        why: String,
        again: bool,
    },
}

/// A release and what it changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseRow {
    pub version: String,
    /// The day it came out, `2026-12-24`.
    pub date: String,
    pub notes: Vec<String>,
}

/// The releases' notes, as the host last read them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseNotesView {
    /// Newest first.
    pub releases: std::sync::Arc<[ReleaseRow]>,
    /// The newest release's version, when it is newer than this Pyreal's.
    pub newer: Option<String>,
    /// Whether the last read failed.
    pub failed: bool,
}

/// A character Play Several offers: one named in an account's character list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CharacterRow {
    /// The world's id among the player's worlds, and its name.
    pub world_slug: String,
    pub world: String,
    pub account: String,
    pub name: String,
    /// Its world's sentence when the world allows one character at a time, shown on the
    /// characters that would not play ([`CharacterRow::held_by_world`]).
    pub note: Option<String>,
    /// A client of this machine already plays on its world.
    pub world_in_use: bool,
}

impl CharacterRow {
    /// Whether `other` is this character: the world the same, the account and name in any case.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        self.world_slug == other.world_slug
            && self.account.eq_ignore_ascii_case(&other.account)
            && self.name.eq_ignore_ascii_case(&other.name)
    }

    /// Whether its world's rule keeps it from playing with these characters `ticked`, in the
    /// order ticked: on a world that allows one character at a time, every character but the
    /// first ticked there, and every one while a client already plays there.
    #[must_use]
    pub fn held_by_world(&self, ticked: &[Self]) -> bool {
        if self.note.is_none() {
            return false;
        }
        if self.world_in_use {
            return true;
        }
        ticked
            .iter()
            .find(|t| t.world_slug == self.world_slug)
            .is_some_and(|first| !first.same(self))
    }
}

/// Play Several as it goes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeveralView {
    /// The worlds' rules are being checked before any client starts.
    pub checking: bool,
    /// The characters still to start, first to last.
    pub starting: Vec<String>,
    /// The ticked characters that were not started, each with why.
    pub held: Vec<(String, String)>,
}

/// What the host hands the screens before any world, each frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrontDoorView {
    pub worlds: Vec<WorldRow>,
    /// The world to select first: the one last played.
    pub last_world: Option<String>,
    pub dats: DatsView,
    /// What the last request came to, when it went wrong, or why the last session ended.
    pub message: Option<String>,
    /// Whether the host can show the system's folder picker.
    pub can_browse: bool,
    /// The list of known worlds.
    pub directory: DirectoryView,
    /// A newer release to tell the player about.
    pub update: Option<UpdateNotice>,
    /// What the releases changed, once the player has asked.
    pub release_notes: ReleaseNotesView,
    /// The characters Play Several offers, and how it goes.
    pub characters: Vec<CharacterRow>,
    pub several: SeveralView,
    /// Every Pyreal running on this machine.
    pub clients: crate::clients::ClientsView,
    /// Reconnecting after a lost connection, while it is tried or has just given up.
    pub reconnect: Option<ReconnectBox>,
}

/// What the player asked of the screens before any world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrontDoorRequest {
    /// Add a world (`slug` none) or change one: its name, host and port as typed.
    SaveWorld {
        slug: Option<String>,
        name: String,
        host: String,
        port: String,
    },
    RemoveWorld {
        slug: String,
    },
    /// Take an account off a world's list, with its kept password and characters.
    RemoveAccount {
        slug: String,
        account: String,
    },
    /// Move a world one place up the list (`up`) or down it.
    MoveWorld {
        slug: String,
        up: bool,
    },
    /// Add a world from the list of known worlds, by its id there.
    AddListedWorld {
        slug: String,
    },
    /// Read the list of known worlds: when the copy is old or missing, or always when `again`.
    ReadDirectory {
        again: bool,
    },
    /// Log in to a world: the account, and the password typed (empty for the one kept), kept
    /// for next time when `remember`.
    SignIn {
        slug: String,
        account: String,
        password: String,
        remember: bool,
    },
    /// Forget the kept password of an account on a world.
    ForgetPassword {
        slug: String,
        account: String,
    },
    /// Look for the data files in this folder and the folders inside it, and play with them.
    ScanDats {
        folder: String,
    },
    /// Pick that folder with the system's picker.
    BrowseDats,
    /// End the session and go back to the world list.
    LogOut,
    /// Fly through the files in one of the data files' folders, with no server.
    Explore {
        folder: DatsFolder,
    },
    /// End explore mode and go back to the world list.
    EndExplore,
    /// Open the website's download page in the browser.
    OpenUpdate,
    /// Download the newer release and make it ready.
    InstallUpdate,
    CancelUpdate,
    /// Close, install the update that is ready and open again.
    RestartToUpdate,
    /// Read the releases' notes for the Release Notes window.
    ReadReleaseNotes,
    /// Open Pyreal's website in the browser.
    OpenWebsite,
    /// Start a client for each of these characters, a few seconds apart.
    PlaySeveral {
        characters: Vec<CharacterRow>,
    },
    /// What the player asked of the Clients list.
    Clients(crate::clients::ClientsRequest),
    /// What the player pressed in the reconnect box.
    Reconnect(ReconnectAsk),
}

/// A button of the reconnect box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconnectAsk {
    /// Sign in now, ahead of the wait.
    TryNow,
    /// Stop trying and go back to the world list.
    Cancel,
    /// Close the box it gave up with.
    Close,
}

/// The reconnect box: what it says, whether it is still trying (a Cancel) or has given up (an
/// OK), and whether a wait can be cut short.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconnectBox {
    pub title: String,
    pub text: String,
    pub trying: bool,
    pub try_now: bool,
}

/// One of the sets of data files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatsFolder {
    /// The later files, from Throne of Destiny on.
    Modern,
    /// The February 2005 `portal.dat` and `cell.dat`.
    Classic,
    /// ClassicDereth's February 2005 files, in the later layout.
    ClassicDereth,
    /// The 1999 `portal.dat` and `cell.dat`.
    Original,
}

impl DatsFolder {
    pub const ALL: [DatsFolder; 4] = [
        DatsFolder::Modern,
        DatsFolder::Classic,
        DatsFolder::ClassicDereth,
        DatsFolder::Original,
    ];
}
