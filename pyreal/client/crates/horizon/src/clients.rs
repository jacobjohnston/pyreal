//! The Clients list as the host hands it over: every Pyreal running on this machine, what each is
//! doing and what it costs ([`ClientsView`]), and what the player asked of them
//! ([`ClientsRequest`]), for the host to send to the right client. The front door shows it under
//! Play Several and each client shows it in its Clients window.

/// One Pyreal running on this machine.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClientRow {
    /// What a request names it by.
    pub pid: u32,
    /// The character in the world, or the one it is signing in as; empty at the world list.
    pub character: String,
    pub world: String,
    /// What it is doing, in words.
    pub doing: String,
    /// Why its sign-in was refused, in words: the row says so in place of its figures.
    pub refused: Option<String>,
    /// CPU now as a share of one core, memory in use in bytes, and power in watts.
    pub cpu: Option<f32>,
    pub memory: Option<u64>,
    pub power: Option<f32>,
    pub power_estimated: bool,
    /// Low-Power Mode shows in it now.
    pub low_power: bool,
    /// This window's own client.
    pub this_client: bool,
    /// It has a character in the world, or at character select, to log out.
    pub signed_in: bool,
}

/// Every Pyreal running on this machine, this client first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClientsView {
    pub rows: Vec<ClientRow>,
    /// Play Several's switch: every client goes Low-Power while its window isn't the active one.
    pub background_low_power: bool,
}

/// What the player asked of the Clients list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientsRequest {
    /// Bring the client's window to the front.
    Show(u32),
    /// Put the client in Low-Power Mode now.
    LowPower(u32),
    /// Log the client's character out.
    LogOut(u32),
    /// Sign the client in again after a refusal.
    Retry(u32),
    /// Log every client's character out.
    LogOutAll,
    /// Play Several's switch, for every client.
    BackgroundLowPower(bool),
}
