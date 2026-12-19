//! The details sent first (`POST /v1/reports`, format 1), and shown under Show Details as the
//! exact bytes sent. The fields are written in a fixed order so the text reads the same each time.
//! pyreal-site's `report/README.md` is the other side.

use serde_json::Value;

/// The details' format.
pub const FORMAT: u64 = 1;

/// The most letters in a title.
pub const TITLE_MAX: usize = 120;

/// The most letters in a description.
pub const DESCRIPTION_MAX: usize = 4000;

/// The most bytes of details the service takes.
pub const DETAILS_MAX: usize = 32 * 1024;

/// What a world not on the world list is called in a report.
pub const PRIVATE_WORLD: &str = super::scrub::mark::PRIVATE_WORLD;

/// Which game files the player uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatSet {
    Launch1999,
    Feb2005,
    EndOfRetail,
    Unknown,
}

impl DatSet {
    /// The name the service reads.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Launch1999 => "launch-1999",
            Self::Feb2005 => "2005",
            Self::EndOfRetail => "end-of-retail",
            Self::Unknown => "unknown",
        }
    }
}

/// Where the world the player is on came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldKind {
    /// On the world list: its name is sent.
    Public,
    /// Added by the player: its name is not.
    Private,
    /// On this machine or a private network: its name is not.
    Local,
}

impl WorldKind {
    const fn name(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
            Self::Local => "local",
        }
    }
}

/// The world the report was made on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
    pub name: String,
    pub kind: WorldKind,
}

/// Which attachment a part is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PartKind {
    Log,
    Crash,
    /// The place and the objects around the player ([`super::scene`]).
    Scene,
    /// The automation log, its last stop and the plugin consoles ([`super::automation`]).
    Automation,
}

impl PartKind {
    /// Its name in the details and in the upload's address.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Log => "log",
            Self::Crash => "crash",
            Self::Scene => "scene",
            Self::Automation => "automation",
        }
    }

    /// Its content type.
    #[must_use]
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Log | Self::Crash | Self::Scene | Self::Automation => "text/plain; charset=utf-8",
        }
    }

    /// The most bytes the service takes.
    #[must_use]
    pub const fn max_bytes(self) -> usize {
        match self {
            Self::Log => 2 * 1024 * 1024,
            Self::Crash => 1024 * 1024,
            Self::Scene => 1024 * 1024,
            Self::Automation => 2 * 1024 * 1024,
        }
    }
}

/// One attachment as the details announce it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub kind: PartKind,
    pub bytes: usize,
    /// Lower-case hex.
    pub sha256: String,
}

/// Everything the details say, already scrubbed.
#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    pub version: String,
    /// The commit the build was made from.
    pub build: String,
    /// `release` for a published build, else `local`.
    pub channel: String,
    pub os: String,
    pub arch: String,
    pub gpu: String,
    pub gpu_driver: String,
    pub backend: String,
    pub dat_set: DatSet,
    /// Graphics settings, then the Interface tab's, in the order shown.
    pub settings: Vec<(String, Value)>,
    /// The `@report` line, or none before the world.
    pub place: Option<String>,
    pub world: Option<World>,
    pub title: String,
    pub description: String,
    pub log_lines: usize,
    pub attachments: Vec<Attachment>,
}

/// Why details can't be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    NoTitle,
    TitleTooLong,
    DescriptionTooLong,
    TooLarge,
}

impl Details {
    /// The JSON sent.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut client = Obj::default();
        client.put("version", self.version.as_str());
        client.put("build", self.build.as_str());
        client.put("channel", self.channel.as_str());
        let mut system = Obj::default();
        system.put("os", self.os.as_str());
        system.put("arch", self.arch.as_str());
        system.put("gpu", self.gpu.as_str());
        system.put("gpu_driver", self.gpu_driver.as_str());
        system.put("backend", self.backend.as_str());
        let mut settings = Obj::default();
        for (k, v) in &self.settings {
            settings.put(k, v.clone());
        }
        let mut root = Obj::default();
        root.put("format", FORMAT);
        root.obj("client", client);
        root.obj("system", system);
        root.put("dat_set", self.dat_set.name());
        root.obj("settings", settings);
        root.put(
            "place",
            self.place.clone().map_or(Value::Null, Value::String),
        );
        match &self.world {
            Some(w) => {
                let mut world = Obj::default();
                let name = if w.kind == WorldKind::Public {
                    w.name.as_str()
                } else {
                    PRIVATE_WORLD
                };
                world.put("name", name);
                world.put("kind", w.kind.name());
                root.obj("world", world);
            }
            None => root.put("world", Value::Null),
        }
        root.put("title", self.title.trim());
        root.put("description", self.description.as_str());
        root.put("log_lines", self.log_lines);
        let list = self
            .attachments
            .iter()
            .map(|a| {
                let mut o = Obj::default();
                o.put("kind", a.kind.name());
                o.put("type", a.kind.content_type());
                o.put("bytes", a.bytes);
                o.put("sha256", a.sha256.as_str());
                o
            })
            .collect();
        root.list("attachments", list);
        let mut out = String::new();
        root.write(&mut out, 0);
        out.push('\n');
        out
    }

    /// Whether the service would take these details.
    ///
    /// # Errors
    /// The first [`Problem`] found.
    pub fn check(&self) -> Result<(), Problem> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err(Problem::NoTitle);
        }
        if title.chars().count() > TITLE_MAX {
            return Err(Problem::TitleTooLong);
        }
        if self.description.chars().count() > DESCRIPTION_MAX {
            return Err(Problem::DescriptionTooLong);
        }
        if self.to_json().len() > DETAILS_MAX {
            return Err(Problem::TooLarge);
        }
        Ok(())
    }
}

/// A JSON object whose keys keep the order they were put in.
#[derive(Debug, Default)]
struct Obj(Vec<(String, Node)>);

#[derive(Debug)]
enum Node {
    Value(Value),
    Obj(Obj),
    List(Vec<Obj>),
}

impl Obj {
    fn put(&mut self, key: &str, v: impl Into<Value>) {
        self.0.push((key.to_owned(), Node::Value(v.into())));
    }
    fn obj(&mut self, key: &str, o: Obj) {
        self.0.push((key.to_owned(), Node::Obj(o)));
    }
    fn list(&mut self, key: &str, l: Vec<Obj>) {
        self.0.push((key.to_owned(), Node::List(l)));
    }
    fn write(&self, out: &mut String, depth: usize) {
        if self.0.is_empty() {
            out.push_str("{}");
            return;
        }
        out.push_str("{\n");
        for (i, (k, node)) in self.0.iter().enumerate() {
            pad(out, depth + 1);
            out.push_str(&Value::String(k.clone()).to_string());
            out.push_str(": ");
            match node {
                Node::Value(v) => out.push_str(&v.to_string()),
                Node::Obj(o) => o.write(out, depth + 1),
                Node::List(l) if l.is_empty() => out.push_str("[]"),
                Node::List(l) => {
                    out.push_str("[\n");
                    for (j, o) in l.iter().enumerate() {
                        pad(out, depth + 2);
                        o.write(out, depth + 2);
                        out.push_str(if j + 1 < l.len() { ",\n" } else { "\n" });
                    }
                    pad(out, depth + 1);
                    out.push(']');
                }
            }
            out.push_str(if i + 1 < self.0.len() { ",\n" } else { "\n" });
        }
        pad(out, depth);
        out.push('}');
    }
}

fn pad(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details() -> Details {
        Details {
            version: "0.4.0".into(),
            build: "becdcd87a1b2".into(),
            channel: "release".into(),
            os: "macOS 26.1".into(),
            arch: "aarch64".into(),
            gpu: "Apple M5 Pro".into(),
            gpu_driver: String::new(),
            backend: "Metal".into(),
            dat_set: DatSet::EndOfRetail,
            settings: vec![
                ("RenderScale".into(), 50.into()),
                ("Quality".into(), "High".into()),
            ],
            place: None,
            world: Some(World {
                name: "Coldeve".into(),
                kind: WorldKind::Public,
            }),
            title: "  Trees flicker ".into(),
            description: "At dusk.\nBehind the hall.".into(),
            log_lines: 2,
            attachments: vec![Attachment {
                kind: PartKind::Log,
                bytes: 82,
                sha256: "ab".repeat(32),
            }],
        }
    }

    #[test]
    fn the_details_are_valid_json_in_the_documented_order() {
        let text = details().to_json();
        let v: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(v["format"], 1);
        assert_eq!(v["title"], "Trees flicker", "the title is trimmed");
        assert_eq!(v["world"]["name"], "Coldeve");
        assert_eq!(v["attachments"][0]["type"], "text/plain; charset=utf-8");
        let keys = [
            "\"format\"",
            "\"client\"",
            "\"system\"",
            "\"dat_set\"",
            "\"settings\"",
            "\"place\"",
            "\"world\"",
            "\"title\"",
        ];
        let at: Vec<usize> = keys.iter().map(|k| text.find(k).expect(k)).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{text}");
        assert!(
            text.find("\"RenderScale\"") < text.find("\"Quality\""),
            "settings keep their order"
        );
    }

    #[test]
    fn the_automation_part_is_announced_like_the_others() {
        let mut d = details();
        d.attachments.push(Attachment {
            kind: PartKind::Automation,
            bytes: 4096,
            sha256: "cd".repeat(32),
        });
        let v: Value = serde_json::from_str(&d.to_json()).expect("valid JSON");
        let a = &v["attachments"][1];
        assert_eq!(a["kind"], "automation");
        assert_eq!(a["type"], "text/plain; charset=utf-8");
        assert_eq!(a["bytes"], 4096);
        assert_eq!(a["sha256"], "cd".repeat(32));
        assert_eq!(a.as_object().map(serde_json::Map::len), Some(4));
        assert_eq!(PartKind::Automation.max_bytes(), 2_097_152);
    }

    #[test]
    fn a_private_worlds_name_is_never_written() {
        let mut d = details();
        d.world = Some(World {
            name: "Bob's Basement".into(),
            kind: WorldKind::Private,
        });
        let text = d.to_json();
        assert!(!text.contains("Bob"), "{text}");
        assert!(text.contains("\"<private world>\""));
    }

    #[test]
    fn the_checks_match_the_services_limits() {
        let mut d = details();
        assert_eq!(d.check(), Ok(()));
        d.title = " ".into();
        assert_eq!(d.check(), Err(Problem::NoTitle));
        d.title = "é".repeat(TITLE_MAX);
        assert_eq!(d.check(), Ok(()), "letters, not bytes");
        d.title.push('x');
        assert_eq!(d.check(), Err(Problem::TitleTooLong));
        d.title = "t".into();
        d.description = "x".repeat(DESCRIPTION_MAX + 1);
        assert_eq!(d.check(), Err(Problem::DescriptionTooLong));
    }
}
