//! A bug report's content, before anything leaves the machine: the recent log lines
//! ([`RECENT`](crate::bug_report::ring::RECENT)), the scrubber that takes private values out of
//! text ([`Scrubber`](crate::bug_report::scrub::Scrubber)), and the details sent first
//! ([`Details`](crate::bug_report::details::Details), format 1). Sending, saving and the window
//! are the client's; nothing here makes an OS call.

/// The last lines the log wrote, kept in memory for a report.
pub mod ring;

/// Account names, addresses, the home folder, the user name and secrets taken out of text.
pub mod scrub;

/// The details JSON: what Pyreal and the machine are, the player's words, what follows.
pub mod details;

/// The scene part: every object around the player, in text.
pub mod scene;

/// The automation part: the automation log, its last stop and the plugin consoles, in text.
pub mod automation;

/// Each sent report's number, title and delete token, kept for the Sent Reports list.
pub mod sent;
