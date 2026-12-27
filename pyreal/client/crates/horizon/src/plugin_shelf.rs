//! The plugins the player installs, as the Plugins screen shows them ([`PluginShelfView`]), and
//! what the player asked of them ([`PluginShelfRequest`]), for the host to carry out. The host
//! keeps the sources, the installed zips and the folders; the interface only shows them.

/// One installed plugin, or one plugin in a folder on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledRow {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Where it came from, in words: its source, a file, or its folder.
    pub from: String,
    /// Whether it sees the account's name.
    pub account: bool,
    /// Whether the client loads it; `None` until the client has found it.
    pub on: Option<bool>,
    /// The newer release its source lists, when one waits.
    pub update: Option<String>,
    /// Why it cannot run, when it cannot.
    pub problem: Option<String>,
    /// The websites its manifest lets it connect to; none for one that uses no network.
    pub sites: Vec<String>,
    /// The websites the waiting update adds.
    pub update_adds: Vec<String>,
    /// The folder on the list it was found in, for a plugin on this computer: removing it takes
    /// that folder off the list.
    pub folder: Option<String>,
}

impl InstalledRow {
    /// Its second line: whether it sees the account's name, then where it came from.
    #[must_use]
    pub fn about(&self) -> String {
        let account = if self.account {
            "Can read your account name.  "
        } else {
            ""
        };
        format!("{account}{}", self.from)
    }
}

/// One plugin source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceRow {
    pub url: String,
    pub name: String,
    /// How many plugins its last list named.
    pub plugins: usize,
    /// Why its list could not be read last time.
    pub error: Option<String>,
}

/// One plugin a source lists that is not installed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AvailableRow {
    pub source: String,
    pub source_name: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// The websites its manifest lets it connect to; none for one that uses no network.
    pub sites: Vec<String>,
    /// Why it cannot be installed here, when it cannot.
    pub problem: Option<String>,
}

/// What a plugin asks for that the player is shown before it is installed or updated.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallQuestion {
    pub name: String,
    pub version: String,
    /// The websites it can connect to, or in an update the ones the installed release could not.
    pub websites: Vec<String>,
    /// Whether it asks for the account's name.
    pub account: bool,
    pub update: bool,
}

/// The websites a question names one by one; the rest are counted.
const WEBSITES_NAMED: usize = 10;
/// The longest a plugin's own name is shown.
const NAME_SHOWN: usize = 48;

impl InstallQuestion {
    /// The question, in words. The plugin's own name is cut to its length, on one line.
    #[must_use]
    pub fn text(&self) -> String {
        let name: String = self
            .name
            .chars()
            .filter(|c| !c.is_control())
            .take(NAME_SHOWN)
            .collect();
        let version: String = self.version.chars().take(NAME_SHOWN).collect();
        let (sites, now) = if self.update {
            ("requests additional access", "can now also")
        } else {
            ("can connect", "can")
        };
        let mut lines = Vec::new();
        if !self.websites.is_empty() {
            lines.push(format!(
                "\"{name}\" {version} {sites} to the following websites and all addresses under them:"
            ));
            lines.extend(self.websites.iter().take(WEBSITES_NAMED).cloned());
            match self.websites.len().saturating_sub(WEBSITES_NAMED) {
                0 => {}
                1 => lines.push("and 1 more website".to_owned()),
                n => lines.push(format!("and {n} more websites")),
            }
        }
        if self.account {
            if lines.is_empty() {
                lines.push(format!(
                    "\"{name}\" {version} {now} read your account name."
                ));
            } else {
                lines.push(String::new());
                lines.push(format!("This plugin {now} read your account name."));
            }
        }
        lines.join("\n")
    }
}

/// What the host hands the Plugins screen, each frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginShelfView {
    pub installed: Vec<InstalledRow>,
    pub sources: Vec<SourceRow>,
    pub available: Vec<AvailableRow>,
    /// What the last request came to, or what the host is doing.
    pub status: Option<String>,
    /// A download is under way: the requests that fetch wait.
    pub busy: bool,
    /// The plugin waiting for the player's word before it is installed or updated.
    pub asking: Option<InstallQuestion>,
    /// Whether the host can show the system's file picker.
    pub can_browse: bool,
}

/// Which websites a plugin may connect to, in a sentence.
#[must_use]
pub fn sites_said(sites: &[String]) -> String {
    match sites {
        [] => "No website access.".to_owned(),
        [one] => format!("Can connect to {one}."),
        [most @ .., last] => format!("Can connect to {} and {last}.", most.join(", ")),
    }
}

/// What the player asked of the plugins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginShelfRequest {
    /// Load the plugin or not.
    SetOn {
        id: String,
        on: bool,
    },
    /// Remove an installed plugin and its zip.
    Remove {
        id: String,
    },
    /// Take a folder on this computer off the list; nothing in it is touched.
    RemoveFolder {
        folder: String,
    },
    /// Pick a plugin package's zip with the system's picker and install it.
    InstallFile,
    /// Pick a plugin's folder (or a folder of plugins) with the system's picker and add it.
    AddFolder,
    /// Add the source at this address, and read its list.
    AddSource {
        url: String,
    },
    RemoveSource {
        url: String,
    },
    /// Read every source's list again, and apply the updates that apply on their own.
    Refresh,
    /// Install a plugin a source lists.
    Install {
        source: String,
        id: String,
    },
    /// Go ahead with the install or update asked about ([`PluginShelfView::asking`]), or not.
    Answer {
        yes: bool,
    },
    /// Update an installed plugin from its source.
    Update {
        id: String,
    },
}

#[cfg(test)]
mod tests {
    use super::sites_said;

    #[test]
    fn every_website_a_plugin_names_is_said() {
        let said = |s: &[&str]| sites_said(&s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>());
        assert_eq!(said(&[]), "No website access.");
        assert_eq!(said(&["a.org"]), "Can connect to a.org.");
        assert_eq!(
            said(&["a.org", "b.org", "c.org:8443"]),
            "Can connect to a.org, b.org and c.org:8443."
        );
    }
}
