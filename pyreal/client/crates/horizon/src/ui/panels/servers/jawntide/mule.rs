//! JawnTide's My Mule: how full it is, the page its window shows and what a search found, from the
//! lines the server says as they change, and who else may use it from `/mule storage list`. Bare
//! `/mule` hands out a gem, so it is never sent to read anything.

use std::sync::LazyLock;

use regex::Regex;

use super::{re, REST};
use crate::ui::quiet::ServerAsk;

pub static GUESTS: ServerAsk = ServerAsk {
    key: "mule-guests",
    reads: "Reading who else can use your mule",
    commands: &["/mule storage list"],
    aliases: &[("/mule storage", 0)],
    give_up: 8.0,
    rest: REST,
    answers: |text, _, _| (guests(text).is_some() || text.trim() == OFF).then_some(true),
};

/// What the server says while guests are turned off for everyone.
const OFF: &str = "Mule guests are turned off right now.";

/// The part of the mule its window lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub page: u32,
    pub pages: u32,
    pub first: u32,
    pub last: u32,
    /// All that the present list holds: the whole mule, or what a search found.
    pub count: u32,
}

/// The command that turns to page `n`.
#[must_use]
pub fn page_command(n: u32) -> String {
    format!("/mule page {n}")
}

/// The command that lists spell components alone, or everything again.
#[must_use]
pub const fn components_command(only: bool) -> &'static str {
    if only {
        "/mule comps on"
    } else {
        "/mule comps off"
    }
}

/// The command that gives the character its gem. Only a click sends it.
pub const GEM: &str = "/mule";

/// The command that lets another character use the mule, or stops it; none without a name.
#[must_use]
pub fn guest_command(add: bool, name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    // `-all` would remove everyone.
    if name.is_empty() || name.starts_with('-') {
        return None;
    }
    let verb = if add { "add" } else { "remove" };
    Some(format!("/mule storage {verb} {name}"))
}

static STORAGE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^This mule is using ([\d,]+) of ([\d,]+) storage slots\.$"));
static OPENED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^The mule window lists [\d,]+ items at a time: showing ([\d,]+)-([\d,]+) of ([\d,]+) \(page (\d+) of (\d+)\)\.",
    )
});
static TURNED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^Page (\d+) of (\d+) now open: items ([\d,]+)-([\d,]+) of ([\d,]+) are now visible in the My Mule window\.$",
    )
});
static FOUND: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Mule search found ([\d,]+) matching items?\.$"));
static COMPONENTS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Showing only spell components: ([\d,]+) stacks?\."));
static LISTED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^Can use your mule while it's summoned \((\d+)/(\d+)\): (.+)$"));
static GUEST_ADDED: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(.+) can now use your mule while one of your characters has it summoned\.$")
});
static GUEST_REMOVED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(.+) can no longer use your mule\.$"));
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\(/mule search help lists the filter words\.\)$|^That search pattern isn't a valid regular expression: |",
        r"^Your mule already has \d+ guests\.|^Mule guests are turned off right now\.|",
        r" isn't on your mule's guest list\.$| is on your own account and can already use your mule\.$",
    ))
});
/// The lines that say the mule is gone, its window with it.
const GONE: [&str; 4] = [
    "You dismiss your mule.",
    "Your mule stays behind.",
    "Your mule bolts from the fighting.",
    "You wander too far from your mule, and it heads home.",
];

/// The page a line says the mule's window shows.
#[must_use]
pub fn page(text: &str) -> Option<Page> {
    let n = |s: &str| s.replace(',', "").parse::<u32>().ok();
    let text = text.trim();
    if let Some(c) = OPENED.captures(text) {
        return Some(Page {
            first: n(&c[1])?,
            last: n(&c[2])?,
            count: n(&c[3])?,
            page: n(&c[4])?,
            pages: n(&c[5])?,
        });
    }
    let c = TURNED.captures(text)?;
    Some(Page {
        page: n(&c[1])?,
        pages: n(&c[2])?,
        first: n(&c[3])?,
        last: n(&c[4])?,
        count: n(&c[5])?,
    })
}

/// The characters who may use the mule, and how many may at most, from `/mule storage list`.
#[must_use]
pub fn guests(text: &str) -> Option<(Vec<String>, Option<u32>)> {
    let text = text.trim();
    if text.starts_with("Nobody else can use your mule.") {
        return Some((Vec::new(), None));
    }
    let c = LISTED.captures(text)?;
    let names = c[3].split(", ").map(str::to_owned).collect();
    Some((names, c[2].parse().ok()))
}

/// What the mule's window lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Everything,
    /// A search's items, and how many.
    Search(u32),
    /// Spell components alone, and how many stacks.
    Components(u32),
}

/// The mule as last told of.
#[derive(Debug, Clone, Default)]
pub struct Mule {
    /// Its window was opened, and neither closed nor the mule gone since.
    pub open: bool,
    /// Its window was seen open in the game.
    seen: bool,
    /// The slots used and all there are.
    pub storage: Option<(u32, u32)>,
    /// None when everything fits in one window.
    pub page: Option<Page>,
    pub shown: Shown,
    pub guests: Option<Vec<String>>,
    pub most_guests: Option<u32>,
    /// A guest was just asked for: "There's no character named" is about it.
    adding: bool,
    /// Why the server last refused, until it does something.
    pub refused: Option<String>,
}

impl Mule {
    /// `text` was sent as a command, by the page or typed.
    pub fn sent(&mut self, text: &str) {
        let mut words = text.split_whitespace();
        self.adding = false;
        if !words
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("/mule"))
        {
            return;
        }
        self.refused = None;
        self.adding = words
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("storage") || w.eq_ignore_ascii_case("guest"))
            && words.next().is_some_and(|w| w.eq_ignore_ascii_case("add"));
    }

    /// Follows whether a vendor's window, which the mule's is, stands `open` in the game.
    pub fn follow(&mut self, open: bool) {
        if self.open && self.seen && !open {
            self.open = false;
            self.list(Shown::Everything);
        }
        self.seen = self.open && open;
    }

    /// The list starts again from everything on one page; a page line says when there are more.
    fn list(&mut self, shown: Shown) {
        self.shown = shown;
        self.page = None;
        self.refused = None;
    }

    /// One System message; whether it was the mule's.
    pub fn hear(&mut self, text: &str) -> bool {
        let text = text.trim();
        let n = |s: &str| s.replace(',', "").parse::<u32>().ok();
        if let Some(c) = STORAGE.captures(text) {
            self.open = true;
            self.storage = n(&c[1]).zip(n(&c[2]));
            // Opening it drops a search.
            self.list(Shown::Everything);
        } else if let Some(read) = page(text) {
            self.page = Some(read);
        } else if text == "Everything fits in one window." {
            self.page = None;
        } else if let Some(c) = FOUND.captures(text) {
            self.list(Shown::Search(n(&c[1]).unwrap_or(0)));
        } else if let Some(c) = COMPONENTS.captures(text) {
            self.list(Shown::Components(n(&c[1]).unwrap_or(0)));
        } else if text == "Mule search cleared." || text == "Showing everything in the mule again."
        {
            self.list(Shown::Everything);
        } else if GONE.contains(&text) {
            self.open = false;
            self.list(Shown::Everything);
        } else if let Some((names, most)) = guests(text) {
            self.guests = Some(names);
            self.most_guests = most.or(self.most_guests);
        } else if let Some(c) = GUEST_ADDED.captures(text) {
            let name = c[1].to_owned();
            if let Some(names) = self.guests.as_mut().filter(|g| !g.contains(&name)) {
                names.push(name);
            }
            self.adding = false;
            self.refused = None;
        } else if let Some(c) = GUEST_REMOVED.captures(text) {
            if let Some(names) = &mut self.guests {
                names.retain(|g| *g != c[1]);
            }
            self.refused = None;
        } else if REFUSED.is_match(text)
            || (self.adding && text.starts_with("There's no character named "))
        {
            self.adding = false;
            self.refused = Some(text.to_owned());
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{guest_command, guests, page, Mule, Page, Shown};

    const OPENED: &str = "The mule window lists 600 items at a time: showing 1-600 of 4100 (page 1 of 7). Buy a page entry to turn the page.";

    #[test]
    fn opening_the_mule_gives_its_slots_and_first_page() {
        let mut m = Mule::default();
        assert!(m.hear("This mule is using 4100 of 5100 storage slots."));
        assert!(m.open);
        assert_eq!(m.storage, Some((4_100, 5_100)));
        assert_eq!(m.page, None, "a small mule says nothing of pages");
        assert!(m.hear(OPENED));
        let first = Page {
            page: 1,
            pages: 7,
            first: 1,
            last: 600,
            count: 4_100,
        };
        assert_eq!(m.page, Some(first));
        assert_eq!(
            page("Page 7 of 7 now open: items 3601-4100 of 4100 are now visible in the My Mule window."),
            Some(Page { page: 7, first: 3_601, last: 4_100, ..first })
        );
        assert_eq!(page("Page 2 of 7"), None);
    }

    #[test]
    fn a_search_is_shown_until_it_is_cleared_or_the_mule_opens_again() {
        let mut m = Mule::default();
        m.hear("This mule is using 9 of 5100 storage slots.");
        m.hear(OPENED);
        assert!(m.hear("Mule search found 1 matching item."));
        assert_eq!((m.shown, m.page), (Shown::Search(1), None));
        assert!(m.hear("Mule search cleared."));
        assert_eq!(m.shown, Shown::Everything);
        assert!(m.hear("Showing only spell components: 41 stacks. Type /mule comps off, or reopen the mule, to see everything."));
        assert_eq!(m.shown, Shown::Components(41));
        m.hear("This mule is using 9 of 5100 storage slots.");
        assert_eq!(m.shown, Shown::Everything);
    }

    #[test]
    fn the_mule_is_closed_when_it_leaves() {
        for line in super::GONE {
            let mut m = Mule::default();
            m.hear("This mule is using 9 of 5100 storage slots.");
            assert!(m.hear(line), "{line}");
            assert!(!m.open, "{line}");
        }
        assert!(!Mule::default().hear("You summon your mule."));
    }

    #[test]
    fn the_mule_is_closed_with_its_window() {
        let mut m = Mule::default();
        m.hear("This mule is using 9 of 5100 storage slots.");
        m.follow(false);
        assert!(m.open, "its window comes after the line");
        m.follow(true);
        assert!(m.open);
        m.follow(false);
        assert!(!m.open);
    }

    #[test]
    fn the_guests_are_listed_added_and_removed() {
        let mut m = Mule::default();
        assert!(m.hear("Can use your mule while it's summoned (2/20): Brannoc, Sel of Arwic"));
        assert_eq!(
            m.guests.as_deref(),
            Some(&["Brannoc".to_owned(), "Sel of Arwic".to_owned()][..])
        );
        assert_eq!(m.most_guests, Some(20));
        m.hear("Quillon can now use your mule while one of your characters has it summoned.");
        m.hear("Brannoc can no longer use your mule.");
        assert_eq!(
            m.guests.as_deref(),
            Some(&["Sel of Arwic".to_owned(), "Quillon".to_owned()][..])
        );
        assert_eq!(
            guests("Nobody else can use your mule. Add someone with /mule storage add NAME."),
            Some((Vec::new(), None))
        );
        assert_eq!(
            guest_command(true, " Sel  of Arwic ").as_deref(),
            Some("/mule storage add Sel of Arwic")
        );
        assert_eq!(guest_command(false, "-all"), None);
        assert_eq!(guest_command(true, " "), None);
    }

    #[test]
    fn a_name_nobody_has_is_the_mule_s_only_after_adding_a_guest() {
        let mut m = Mule::default();
        let line = "There's no character named Nobody.";
        assert!(!m.hear(line), "a bank send says it too");
        m.sent("/mule storage add Nobody");
        assert!(m.hear(line));
        assert_eq!(m.refused.as_deref(), Some(line));
        m.sent("/mule search taper");
        assert_eq!(m.refused, None);
        assert!(m.hear("Unknown slot: elbow. Use head, chest or feet. (/mule search help lists the filter words.)"));
        assert!(m.refused.is_some());
    }
}
