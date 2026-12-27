//! The Augmentations window, opened from the Character window's Profile tab: the luminance auras
//! with their ranks, and the augmentations with how many the character holds.
//!
//! Every number is an integer quality the server already sends. Ranks past the fifth of Valor,
//! Protection, Glory and Temperance are a Seer's, as retail's Character Information tells them.
//! Names, limits, effects, prices and places are End of Retail's, which DreamWeave keeps but for
//! who hands out Nalicana's tokens. The skill credit auras and Asheron's Lesser Benediction are
//! kept as quest stamps, which the server does not send, so they are left out.

use super::dreamweave::on_dreamweave;
use super::dreamweave::server::NALICANA_S_TOKENS;
use super::enlighten::{AURAS, AURA_RANKS};
use super::{WindowId, Windows};
use crate::art::Family;
use crate::draw::{with_alpha, Rect};
use crate::ui::game::GameState;
use crate::ui::hud::grouped;
use crate::ui::kit::{self, Ctx};
use crate::ui::paint::{Align, Painter, TextStyle};

/// The window's tabs.
pub const TABS: [&str; 2] = ["Luminance Auras", "Augmentations"];

/// The ranks a Seer teaches of an aura, and those Nalicana teaches of each but World.
const RANKS: i32 = 5;

/// The height of a row, in layout units.
const ROW: f32 = 21.0;

const GREEN: u32 = 0xFF9F_E08A;
const GOLD: u32 = 0xFFDC_A83F;

/// An aura: the quality its ranks are kept in, its most ranks, what it raises, and by how much
/// each rank does.
struct Aura {
    name: &'static str,
    quality: u32,
    most: i32,
    raises: &'static str,
    each: i32,
}

const fn aura(name: &'static str, quality: u32, raises: &'static str, each: i32) -> Aura {
    Aura {
        name,
        quality,
        most: RANKS,
        raises,
        each,
    }
}

/// Nalicana's auras, in the order shown.
const NALICANA: [Aura; 10] = [
    aura("Valor", 333, "damage rating", 1),
    aura("Protection", 334, "damage reduction rating", 1),
    aura("Glory", 335, "critical damage rating", 1),
    aura("Temperance", 336, "critical damage reduction rating", 1),
    aura("Aetheric Vision", 338, "aetheria surge rating", 1),
    aura("Mana Flow", 339, "item mana reduction rating", 5),
    aura("Mana Infusion", 340, "Mana Stone rating", 5),
    aura("Purity", 342, "healing rating", 1),
    aura("Craftsman", 343, "crafting and tinkering skills", 1),
    Aura {
        most: 10,
        ..aura("World", 365, "skills", 1)
    },
];

/// The quality of Specialization, the one Seer's aura with a quality of its own.
const SPECIALIZATION: u32 = 344;

/// The Seers' auras. The first four are the ranks past Nalicana's five.
const SEERS_AURAS: [Aura; 5] = [
    aura("Destruction", 333, "damage rating", 1),
    aura("Invulnerability", 334, "damage reduction rating", 1),
    aura("Retribution", 335, "critical damage rating", 1),
    aura("Hardening", 336, "critical damage reduction rating", 1),
    aura("Specialization", SPECIALIZATION, "specialized skills", 2),
];

/// A Seer: the two of [`SEERS_AURAS`] they teach, and where they stand.
struct Seer {
    name: &'static str,
    teaches: [usize; 2],
    place: &'static str,
}

const SEERS: [Seer; 4] = [
    Seer {
        name: "Liam of Gelid",
        teaches: [0, 2],
        place: "in the Mountain Cavern, by the portal in Crater Lake Village",
    },
    Seer {
        name: "Ka'hiri",
        teaches: [0, 4],
        place: "west of Sawato at 27.1S, 48.6E",
    },
    Seer {
        name: "Shade of Lady Adja",
        teaches: [1, 4],
        place: "in the Ithaenc Cathedral",
    },
    Seer {
        name: "Lord Tyragar",
        teaches: [1, 3],
        place: "in Silyun",
    },
];

/// What limits an augmentation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Limit {
    /// So many of it.
    Of(i32),
    /// Ten among the innate attributes' six.
    Attributes,
    /// Two among the resistances' seven.
    Resistances,
    /// No longer given: shown only while it is held.
    Retired,
}

/// The most augmentations of the innate attributes and of the resistances.
const ATTRIBUTES: i32 = 10;
const RESISTANCES: i32 = 2;

/// An augmentation: its gem, its quality, its limit, its effect, whose `{}` is its amount for each
/// one held, and who trades a Blank Augmentation Gem for it and where.
struct Augmentation(&'static str, u32, Limit, &'static str, i32, &'static str);

const AUGMENTATIONS: [Augmentation; 43] = {
    use Augmentation as A;
    use Limit::{Attributes, Of, Resistances, Retired};
    [
        A(
            "Reinforcement of the Lugians",
            218,
            Attributes,
            "+{} innate Strength",
            5,
            "Fiun Luunere at the Fiun Outpost",
        ),
        A(
            "Bleeargh's Fortitude",
            219,
            Attributes,
            "+{} innate Endurance",
            5,
            "Fiun Ruun at the Fiun Outpost",
        ),
        A(
            "Oswald's Enhancement",
            220,
            Attributes,
            "+{} innate Coordination",
            5,
            "Fiun Bayaas at the Fiun Outpost",
        ),
        A(
            "Siraluun's Blessing",
            221,
            Attributes,
            "+{} innate Quickness",
            5,
            "Fiun Riish at the Fiun Outpost",
        ),
        A(
            "Enduring Calm",
            222,
            Attributes,
            "+{} innate Focus",
            5,
            "Fiun Vasherr at the Fiun Outpost",
        ),
        A(
            "Steadfast Will",
            223,
            Attributes,
            "+{} innate Self",
            5,
            "Fiun Noress at the Fiun Outpost",
        ),
        A(
            "Enhancement of the Blade Turner",
            240,
            Resistances,
            "+{}% slashing resistance",
            10,
            "Ilin Wis in Hebian-To",
        ),
        A(
            "Enhancement of the Arrow Turner",
            241,
            Resistances,
            "+{}% piercing resistance",
            10,
            "Kyujo Rujen in Hebian-To",
        ),
        A(
            "Enhancement of the Mace Turner",
            242,
            Resistances,
            "+{}% bludgeoning resistance",
            10,
            "Nawamara Dia in Hebian-To",
        ),
        A(
            "Caustic Enhancement",
            243,
            Resistances,
            "+{}% acid resistance",
            10,
            "Shujio Milao in Hebian-To",
        ),
        A(
            "Fiery Enhancement",
            244,
            Resistances,
            "+{}% fire resistance",
            10,
            "Rikshen Ri in Hebian-To",
        ),
        A(
            "Icy Enhancement",
            245,
            Resistances,
            "+{}% cold resistance",
            10,
            "Lu Bao in Hebian-To",
        ),
        A(
            "Storm's Enhancement",
            246,
            Resistances,
            "+{}% electric resistance",
            10,
            "Enli Yuo in Hebian-To",
        ),
        A(
            "Archmage's Endurance",
            238,
            Of(5),
            "+{}% spell duration",
            20,
            "Nawamara Ujio in Mayoi",
        ),
        A(
            "Celdiseth's Essence",
            227,
            Of(1),
            "Magic Item Tinkering specialized",
            0,
            "Burrell Sammrun in Cragstone",
        ),
        A(
            "Charmed Smith",
            236,
            Of(1),
            "+{}% chance to imbue",
            5,
            "Lug in Oolutanga's Refuge",
        ),
        A(
            "Ciandra's Essence",
            224,
            Of(1),
            "Salvaging specialized",
            0,
            "Robert Crow in Cragstone",
        ),
        A(
            "Ciandra's Fortune",
            235,
            Of(4),
            "+{}% salvage",
            25,
            "Kris Cennis in Cragstone",
        ),
        A(
            "Clutch of the Miser",
            231,
            Of(3),
            "{} fewer items lost on death",
            5,
            "Rohula bint Ludun in Ayan Baqur",
        ),
        A(
            "Critical Protection",
            233,
            Of(1),
            "Some critical hits do normal damage",
            0,
            "Piersanti Linante in Sanamar",
        ),
        A(
            "Enduring Enchantment",
            232,
            Of(1),
            "Spells stay after death",
            0,
            "Erik Festus in Ayan Baqur",
        ),
        A(
            "Eye of the Remorseless",
            298,
            Of(1),
            "+{}% critical hit chance",
            1,
            "Anfram Mellow in Ayan Baqur",
        ),
        A(
            "Frenzy of the Slayer",
            309,
            Of(1),
            "+{} damage rating",
            3,
            "Neela Nashua in Bandit Castle",
        ),
        A(
            "Hand of the Remorseless",
            299,
            Of(1),
            "+{} critical damage rating",
            3,
            "Alishia bint Aldan in Ayan Baqur",
        ),
        A(
            "Infused Creature Magic",
            294,
            Of(1),
            "Creature Magic without a focus",
            0,
            "Gustuv Lansdown in Cragstone",
        ),
        A(
            "Infused Item Magic",
            295,
            Of(1),
            "Item Magic without a focus",
            0,
            "Gan Fo in Hebian-To",
        ),
        A(
            "Infused Life Magic",
            296,
            Of(1),
            "Life Magic without a focus",
            0,
            "Akemi Fei in Hebian-To",
        ),
        A(
            "Infused Void Magic",
            328,
            Of(1),
            "Void Magic without a focus",
            0,
            "Morathe in Candeth Keep",
        ),
        A(
            "Infused War Magic",
            297,
            Of(1),
            "War Magic without a focus",
            0,
            "Raphel Detante in Silyun",
        ),
        A(
            "Innate Renewal",
            237,
            Of(2),
            "+{}% regeneration lying down",
            100,
            "Alison Dulane in Bandit Castle",
        ),
        A(
            "Iron Skin of the Invincible",
            310,
            Of(1),
            "+{} damage reduction rating",
            3,
            "Emily Yarow in Cragstone",
        ),
        A(
            "Jack of All Trades",
            326,
            Of(1),
            "+{} to all skills",
            5,
            "Arianna the Adept in Bandit Castle",
        ),
        A(
            "Jibril's Essence",
            226,
            Of(1),
            "Armor Tinkering specialized",
            0,
            "Joshun Felden in Cragstone",
        ),
        A(
            "Koga's Essence",
            228,
            Of(1),
            "Weapon Tinkering specialized",
            0,
            "Lenor Turk in Cragstone",
        ),
        A(
            "Master of the Five Fold Path",
            302,
            Of(1),
            "+{} to magic skills",
            10,
            "Rahina bint Zalanis in Zaikhal",
        ),
        A(
            "Master of the Focused Eye",
            301,
            Of(1),
            "+{} to missile skills",
            10,
            "Kilaf in Zaikhal",
        ),
        A(
            "Master of the Steel Circle",
            300,
            Of(1),
            "+{} to melee skills",
            10,
            "Carlito Gallo in Silyun",
        ),
        A(
            "Might of the Seventh Mule",
            230,
            Of(5),
            "+{}% carrying capacity",
            20,
            "Husoon in Zaikhal",
        ),
        A(
            "Quick Learner",
            234,
            Of(1),
            "+{}% experience from kills",
            5,
            "Rickard Dumalia in Silyun",
        ),
        A(
            "Shadow of the Seventh Mule",
            229,
            Of(1),
            "An eighth pack slot",
            0,
            "Dumida bint Ruminre in Zaikhal",
        ),
        A(
            "Yoshi's Essence",
            225,
            Of(1),
            "Item Tinkering specialized",
            0,
            "Brienne Carlus in Cragstone",
        ),
        A(
            "Tristra's Essence",
            293,
            Retired,
            "Gearcraft specialized",
            0,
            "",
        ),
        A(
            "Nether Resistance",
            327,
            Retired,
            "+{}% nether resistance",
            10,
            "",
        ),
    ]
};

/// A line of a tab's list.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Gap,
    Heading {
        text: &'static str,
        beside: String,
    },
    Note(&'static str),
    Row {
        name: &'static str,
        held: i32,
        /// The most there can be, where the row has a limit of its own.
        most: Option<i32>,
        /// Whether its ranks are drawn as squares.
        ranked: bool,
        effect: String,
        tip: (String, Vec<String>),
    },
}

/// The number the character holds in `quality`.
fn held(state: &GameState, quality: u32) -> i32 {
    state
        .character_info
        .as_ref()
        .and_then(|c| c.aug_ints.get(&quality))
        .copied()
        .unwrap_or(0)
        .max(0)
}

/// The luminance aura ranks held, the skill credit auras aside.
#[must_use]
pub fn aura_ranks(state: &GameState) -> i32 {
    AURAS.iter().map(|q| held(state, *q)).sum()
}

/// The augmentations held, each one of a kind counted.
#[must_use]
pub fn augmentations(state: &GameState) -> i32 {
    AUGMENTATIONS.iter().map(|a| held(state, a.1)).sum()
}

/// `3 of 5`, or the number alone past the most this table knows.
fn of(n: i32, most: i32) -> String {
    if n > most {
        n.to_string()
    } else {
        format!("{n} of {most}")
    }
}

/// `text` with a capital first letter.
fn capital(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

impl Aura {
    /// The ranks the character has: those up to Nalicana's five, or with `seer` those past them.
    fn ranks(&self, state: &GameState, seer: bool) -> i32 {
        let n = held(state, self.quality);
        match (self.quality, seer) {
            (333..=336, false) => n.min(RANKS),
            (333..=336, true) => (n - RANKS).max(0),
            _ => n,
        }
    }

    /// What `n` ranks give, or what the aura raises while there are none.
    fn effect(&self, n: i32) -> String {
        let to = match self.quality {
            343 | SPECIALIZATION => "to ",
            365 => "to all ",
            _ => "",
        };
        if n == 0 {
            capital(if self.quality == 365 {
                "all skills"
            } else {
                self.raises
            })
        } else {
            format!("+{} {to}{}", n * self.each, self.raises)
        }
    }

    /// The luminance rank `n`, counted from one, costs.
    fn price(&self, n: i32, seer: bool) -> i32 {
        match (seer, self.quality) {
            (true, _) => 350_000 + 50_000 * (n - 1),
            (_, 365) => 100_000 * n,
            _ => 100_000 + 50_000 * (n - 1),
        }
    }

    /// Where a Seer's aura is had: from the character's Seer, or from each who teaches it while
    /// the auras leave more than one.
    fn teachers(&self, state: &GameState) -> Vec<String> {
        let theirs = seer(state);
        SEERS
            .iter()
            .filter(|s| theirs.is_none_or(|t| t.name == s.name))
            .filter(|s| s.teaches.iter().any(|i| SEERS_AURAS[*i].name == self.name))
            .map(|s| format!("{} teaches it {}.", s.name, s.place))
            .collect()
    }

    fn line(&self, state: &GameState, seer: bool) -> Line {
        let n = self.ranks(state, seer);
        let what = match self.quality {
            338 => "Each rank slightly raises your chance of an aetheria surge when you hit with a weapon or spell.".to_owned(),
            339 => "Each rank makes your items use less mana, by a rating of 5.".to_owned(),
            340 => "Each rank makes Mana Stones give your items more mana, by a rating of 5.".to_owned(),
            365 => "Each rank adds 1 to all your skills.".to_owned(),
            _ => format!("Each rank adds {} to your {}.", self.each, self.raises),
        };
        let mut lines = vec![what];
        if n < self.most {
            lines.push(format!(
                "Rank {} costs {} luminance.",
                n + 1,
                grouped(u64::try_from(self.price(n + 1, seer)).unwrap_or(0)),
            ));
        } else {
            lines.push("You have all its ranks.".to_owned());
        }
        if seer {
            lines.extend(self.teachers(state));
        } else {
            lines.push("Give its token to Nalicana in Asheron's Castle.".to_owned());
            lines.push(if on_dreamweave(state) {
                NALICANA_S_TOKENS.to_owned()
            } else {
                "The tokens are on the tables beside her.".to_owned()
            });
        }
        let the = if matches!(self.quality, 343 | 365) {
            "the "
        } else {
            ""
        };
        Line::Row {
            name: self.name,
            held: n,
            most: Some(self.most),
            ranked: true,
            effect: self.effect(n),
            tip: (format!("Aura of {the}{}", self.name), lines),
        }
    }
}

/// The Seer the character's auras name, when only one teaches them all.
fn seer(state: &GameState) -> Option<&'static Seer> {
    let has: Vec<usize> = (0..SEERS_AURAS.len())
        .filter(|i| SEERS_AURAS[*i].ranks(state, true) > 0)
        .collect();
    let mut may = SEERS
        .iter()
        .filter(|s| has.iter().all(|i| s.teaches.contains(i)));
    match (has.is_empty(), may.next(), may.next()) {
        (false, Some(s), None) => Some(s),
        _ => None,
    }
}

/// The Luminance Auras tab's list.
fn aura_lines(state: &GameState) -> Vec<Line> {
    let mut lines = vec![Line::Heading {
        text: "NALICANA'S AURAS",
        beside: String::new(),
    }];
    lines.extend(NALICANA.iter().map(|a| a.line(state, false)));
    let of_seer = seer(state);
    lines.push(Line::Gap);
    lines.push(Line::Heading {
        text: "SEER'S AURAS",
        beside: of_seer.map_or_else(String::new, |s| s.name.to_owned()),
    });
    let before = lines.len();
    lines.extend(
        SEERS_AURAS
            .iter()
            .enumerate()
            .filter(|(i, a)| {
                a.ranks(state, true) > 0 || of_seer.is_some_and(|s| s.teaches.contains(i))
            })
            .map(|(_, a)| a.line(state, true)),
    );
    if lines.len() == before {
        lines.push(Line::Note("You have no Seer's auras."));
        lines.push(Line::Note(
            "Each Seer teaches two, and you can follow one Seer at a time.",
        ));
        lines.extend(SEERS.iter().map(|s| {
            let [a, b] = s.teaches.map(|i| SEERS_AURAS[i].name);
            Line::Row {
                name: s.name,
                held: 0,
                most: None,
                ranked: false,
                effect: format!("{a} and {b}"),
                tip: (
                    s.name.to_owned(),
                    vec![
                        format!("Teaches {a} and {b}."),
                        format!("You can find this Seer {}.", s.place),
                    ],
                ),
            }
        }));
    }
    lines
}

impl Augmentation {
    fn line(&self, state: &GameState) -> Line {
        let Self(name, quality, limit, effect, each, giver) = self;
        let n = held(state, *quality);
        let give = |n: i32| effect.replace("{}", &(n * each).to_string());
        let once = match *quality {
            231 => "You lose 5 fewer items when you die. Deaths to other players are not changed."
                .to_owned(),
            232 => "The spells on you stay after you die.".to_owned(),
            233 => "25% of critical hits from creatures and 5% from players do normal damage."
                .to_owned(),
            294..=297 | 328 => format!(
                "You cast {} spells without a focus. You still need scarabs and tapers.",
                name.trim_start_matches("Infused ")
            ),
            237 => "You regenerate faster while lying down, by 100% for each one.".to_owned(),
            _ => format!("{}.", give(1)),
        };
        let allowed = match limit {
            Limit::Of(1) => "You can have one.".to_owned(),
            Limit::Of(most) => format!("Each one adds the same again. You can have {most}."),
            Limit::Attributes => format!(
                "You can have {ATTRIBUTES} among the six attributes. An innate attribute stops at 100."
            ),
            Limit::Resistances => format!("You can have {RESISTANCES} among the resistances."),
            Limit::Retired => "This augmentation is no longer given.".to_owned(),
        };
        let mut lines = vec![once, allowed];
        if !giver.is_empty() {
            lines.push(format!("Give a Blank Augmentation Gem to {giver}."));
        }
        Line::Row {
            name,
            held: n,
            most: match limit {
                Limit::Of(most) => Some(*most),
                _ => None,
            },
            ranked: false,
            effect: give(n.max(1)),
            tip: ((*name).to_owned(), lines),
        }
    }
}

/// The Augmentations tab's list: the innate attributes and resistances held, then the others,
/// those held first.
fn augmentation_lines(state: &GameState) -> Vec<Line> {
    let mut lines = Vec::new();
    for (text, limit, most, place) in [
        (
            "INNATE ATTRIBUTES",
            Limit::Attributes,
            ATTRIBUTES,
            "The Fiun at the Fiun Outpost trade Blank Augmentation Gems for these.",
        ),
        (
            "INNATE RESISTANCES",
            Limit::Resistances,
            RESISTANCES,
            "Trainers in Hebian-To trade Blank Augmentation Gems for these.",
        ),
    ] {
        let has: Vec<&Augmentation> = AUGMENTATIONS
            .iter()
            .filter(|a| a.2 == limit && held(state, a.1) > 0)
            .collect();
        let n: i32 = has.iter().map(|a| held(state, a.1)).sum();
        lines.push(Line::Heading {
            text,
            beside: of(n, most),
        });
        lines.extend(has.iter().map(|a| a.line(state)));
        if n < most {
            lines.push(Line::Note(place));
        }
        lines.push(Line::Gap);
    }
    lines.push(Line::Heading {
        text: "OTHER AUGMENTATIONS",
        beside: String::new(),
    });
    let others = |has: bool| {
        AUGMENTATIONS.iter().filter(move |a| {
            (held(state, a.1) > 0) == has
                && match a.2 {
                    Limit::Of(_) => true,
                    Limit::Retired => has,
                    _ => false,
                }
        })
    };
    lines.extend(others(true).chain(others(false)).map(|a| a.line(state)));
    lines
}

impl Windows {
    /// Whether the world has luminance, and so the auras.
    fn auras_shown(&self) -> bool {
        self.world.features.is_none_or(|f| f.luminance)
    }

    /// The Profile tab's count of augmentations and aura ranks and the button that opens the
    /// window, from `y`; where the next section starts.
    pub(super) fn augmentations_section(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        area: Rect,
        y: f32,
    ) -> f32 {
        if !self.offers(WindowId::Augmentations) {
            return y;
        }
        let k = p.scale;
        let section =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        p.text(&section, area.x + 14.0 * k, y, "AUGMENTATIONS");
        let y = y + 26.0 * k;
        let mut line = match augmentations(state) {
            0 => "No augmentations yet.".to_owned(),
            1 => "1 augmentation.".to_owned(),
            n => format!("{n} augmentations."),
        };
        if self.auras_shown() {
            line = format!("{line} {} aura ranks.", of(aura_ranks(state), AURA_RANKS));
        }
        let caption = "View";
        let bw = kit::button_label_width(p, caption) + 24.0 * k;
        let button = Rect::new(area.right() - 20.0 * k - bw, y - 3.0 * k, bw, 24.0 * k);
        p.text_in(
            &label,
            Rect::new(
                area.x + 20.0 * k,
                button.y,
                button.x - area.x - 28.0 * k,
                button.h,
            ),
            Align::Left,
            &line,
        );
        if kit::button(p, ctx, button, caption, true) {
            self.open(WindowId::Augmentations, ctx.time);
        }
        y + 32.0 * k
    }

    /// The Augmentations window.
    pub(super) fn augmentations_window(
        &mut self,
        p: &mut Painter<'_>,
        ctx: &mut Ctx<'_>,
        state: &GameState,
        body: Rect,
    ) {
        let k = p.scale;
        let auras = self.auras_shown();
        let mut top = body.y;
        if auras {
            let strip = Rect::new(body.x, body.y, body.w, 26.0 * k);
            let page = kit::window_page(p, body);
            if kit::tabs_on(p, ctx, strip, page, &TABS, &mut self.augments_tab) {
                self.augments_scroll = 0.0;
            }
            top = strip.bottom();
        }
        let on_auras = auras && self.augments_tab == 0;
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let value = TextStyle::new(Family::Body, 13.0, ctx.colours.text()).edge(ctx.colours.edge());
        let head = Rect::new(
            body.x + 12.0 * k,
            top + 12.0 * k,
            body.w - 24.0 * k,
            20.0 * k,
        );
        let lines = if on_auras {
            let ranks = aura_ranks(state);
            let (have, most) = state.luminance;
            if most > 0 {
                p.text_in(&label, head, Align::Left, "Luminance");
                let x = head.x + p.measure(&label, "Luminance") + 10.0 * k;
                let grouped = |n: i64| grouped(u64::try_from(n).unwrap_or(0));
                p.text_in(
                    &value,
                    Rect::new(x, head.y, head.right() - x, head.h),
                    Align::Left,
                    &format!("{} / {}", grouped(have), grouped(most)),
                );
            } else if ranks == 0 {
                p.text_in(
                    &label,
                    head,
                    Align::Left,
                    "You can earn luminance from level 200, after Nalicana's Test.",
                );
            }
            p.text_in(
                &value,
                head,
                Align::Right,
                &format!("{} ranks", of(ranks, AURA_RANKS)),
            );
            aura_lines(state)
        } else {
            let words = match augmentations(state) {
                0 => "No augmentations yet".to_owned(),
                1 => "1 augmentation".to_owned(),
                n => format!("{n} augmentations"),
            };
            p.text_in(&value, head, Align::Left, &words);
            augmentation_lines(state)
        };
        let y = head.bottom() + 8.0 * k;
        let list = Rect::new(
            body.x + 6.0 * k,
            y,
            body.w - 12.0 * k,
            body.bottom() - y - 4.0 * k,
        );
        self.augment_list(p, ctx, list, &lines);
    }

    /// `lines` in `list`, scrolled when they are taller than it.
    fn augment_list(&mut self, p: &mut Painter<'_>, ctx: &mut Ctx<'_>, list: Rect, lines: &[Line]) {
        let k = p.scale;
        let section =
            TextStyle::new(Family::Heading, 18.4, ctx.colours.heading()).edge(ctx.colours.edge());
        let label = TextStyle::new(Family::Body, 12.0, ctx.colours.dim()).edge(ctx.colours.edge());
        let faint = with_alpha(ctx.colours.dim(), 0.65);
        let value = |c| TextStyle::new(Family::Body, 13.0, c).edge(ctx.colours.edge());
        let (text, colours) = (value(ctx.colours.text()), [value(faint), value(GREEN)]);
        let dim = TextStyle::new(Family::Body, 12.0, faint).edge(ctx.colours.edge());
        let row_h = ROW * k;
        let rows =
            kit::ScrollList::begin(p, ctx, list, lines.len(), row_h, &mut self.augments_scroll);
        {
            let input = &mut *ctx.input;
            input.nav.list_of_rows(list, &input.occluders);
        }
        for (i, line) in lines.iter().enumerate() {
            let Some(r) = rows.row(i, row_h) else {
                continue;
            };
            let inside = Rect::new(r.x + 6.0 * k, r.y, r.w - 12.0 * k, r.h);
            match line {
                Line::Gap => {}
                Line::Heading { text, beside } => {
                    p.text_in(&section, inside, Align::Left, text);
                    p.text_in(&label, inside, Align::Right, beside);
                }
                Line::Note(words) => {
                    let at = Rect::new(inside.x + 6.0 * k, r.y, inside.w - 6.0 * k, r.h);
                    p.text_in(&label, at, Align::Left, &p.fit(&label, words, at.w));
                }
                Line::Row {
                    name,
                    held,
                    most,
                    ranked,
                    effect,
                    tip,
                } => {
                    if ctx.over(&r) {
                        self.tip = Some(tip.clone());
                    }
                    let style = if *held > 0 { &text } else { &colours[0] };
                    let x = inside.x + 6.0 * k;
                    let count_right = inside.x + 282.0 * k;
                    p.text_in(style, Rect::new(x, r.y, 0.0, r.h), Align::Left, name);
                    let ranks = most.filter(|m| *ranked && *held <= *m).unwrap_or(0);
                    for n in 0..ranks {
                        #[allow(clippy::cast_precision_loss)]
                        let at = inside.x + (126.0 + 10.0 * n as f32) * k;
                        let square = Rect::new(at, r.y + (r.h - 8.0 * k) / 2.0, 8.0 * k, 8.0 * k);
                        p.fill(square, 0xFF0C_1012);
                        let inner = square.inset(1.0_f32.max(k.floor()));
                        p.fill(inner, if n < *held { GOLD } else { 0xFF3A_3F42 });
                    }
                    let count = match most {
                        Some(m) => of(*held, *m),
                        None if *held > 0 => held.to_string(),
                        None => String::new(),
                    };
                    let done = most.is_some_and(|m| *held >= m);
                    p.text_in(
                        if done { &colours[1] } else { style },
                        Rect::new(x, r.y, count_right - x, r.h),
                        Align::Right,
                        &count,
                    );
                    let at = count_right + 16.0 * k;
                    let words = if *held > 0 { &label } else { &dim };
                    p.text_in(
                        words,
                        Rect::new(at, r.y, 0.0, r.h),
                        Align::Left,
                        &p.fit(words, effect, r.right() - at - 4.0 * k),
                    );
                }
            }
        }
        rows.end(p, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyreal_client_contract::view::CharacterInfo;

    fn with(ints: &[(u32, i32)]) -> GameState {
        GameState {
            character_info: Some(CharacterInfo {
                aug_ints: ints.iter().copied().collect(),
                ..CharacterInfo::default()
            }),
            ..GameState::default()
        }
    }

    fn row<'l>(lines: &'l [Line], of: &str) -> Option<(i32, &'l str, &'l [String])> {
        lines.iter().find_map(|l| match l {
            Line::Row {
                name,
                held,
                effect,
                tip,
                ..
            } if *name == of => Some((*held, effect.as_str(), tip.1.as_slice())),
            _ => None,
        })
    }

    fn beside<'l>(lines: &'l [Line], heading: &str) -> &'l str {
        lines
            .iter()
            .find_map(|l| match l {
                Line::Heading { text, beside } if *text == heading => Some(beside.as_str()),
                _ => None,
            })
            .expect("the heading")
    }

    #[test]
    fn the_tables_hold_the_qualities_the_client_reads_and_no_others() {
        let mut ours: Vec<u32> = AUGMENTATIONS.iter().map(|a| a.1).collect();
        let mut read: Vec<u32> = pyreal_presentation::character::AUGMENTATIONS
            .iter()
            .map(|a| a.0)
            .collect();
        ours.sort_unstable();
        read.sort_unstable();
        assert_eq!(ours, read);
        let mut auras: Vec<u32> = NALICANA.iter().map(|a| a.quality).collect();
        auras.push(SPECIALIZATION);
        auras.sort_unstable();
        assert_eq!(auras, AURAS);
        // Nalicana's ranks and a Seer's two auras make the ranks counted.
        let most: i32 = NALICANA.iter().map(|a| a.most).sum();
        assert_eq!(most + 2 * RANKS, AURA_RANKS);
    }

    #[test]
    fn the_prices_add_up_to_the_wiki_s_total() {
        let sum = |a: &Aura, seer| (1..=a.most).map(|n| a.price(n, seer)).sum::<i32>();
        let nalicana: i32 = NALICANA.iter().map(|a| sum(a, false)).sum();
        assert_eq!(nalicana + 2 * sum(&SEERS_AURAS[0], true), 19_000_000);
    }

    #[test]
    fn ranks_past_the_fifth_are_the_seer_s() {
        let state = with(&[(333, 10), (335, 7), (336, 3), (365, 8)]);
        let lines = aura_lines(&state);
        assert_eq!(row(&lines, "Valor").map(|r| r.0), Some(5));
        assert_eq!(row(&lines, "Destruction").map(|r| r.0), Some(5));
        let (held, effect, _) = row(&lines, "Retribution").expect("the Seer's aura");
        assert_eq!((held, effect), (2, "+2 critical damage rating"));
        assert_eq!(beside(&lines, "SEER'S AURAS"), "Liam of Gelid");
        assert_eq!(row(&lines, "World").map(|r| r.1), Some("+8 to all skills"));
        assert_eq!(aura_ranks(&state), 28);
        let (_, _, tip) = row(&lines, "Temperance").expect("Temperance");
        assert!(
            tip[1..]
                == [
                    "Rank 4 costs 250,000 luminance.",
                    "Give its token to Nalicana in Asheron's Castle.",
                    "The tokens are on the tables beside her.",
                ],
            "{tip:?}"
        );
    }

    #[test]
    fn a_seer_is_named_only_when_the_auras_leave_one() {
        // Liam and Ka'hiri both teach Destruction.
        let lines = aura_lines(&with(&[(333, 6)]));
        assert_eq!(beside(&lines, "SEER'S AURAS"), "");
        assert!(row(&lines, "Destruction").is_some());
        // Only Lord Tyragar teaches Hardening, so his other aura shows with no ranks.
        let lines = aura_lines(&with(&[(336, 6)]));
        assert_eq!(beside(&lines, "SEER'S AURAS"), "Lord Tyragar");
        assert_eq!(row(&lines, "Invulnerability").map(|r| r.0), Some(0));
        let lines = aura_lines(&with(&[]));
        assert!(lines.contains(&Line::Note("You have no Seer's auras.")));
    }

    #[test]
    fn augmentations_are_counted_across_their_kinds_and_held_ones_come_first() {
        let state = with(&[(218, 3), (238, 2), (230, 1), (333, 5)]);
        assert_eq!(augmentations(&state), 6);
        let lines = augmentation_lines(&state);
        assert_eq!(beside(&lines, "INNATE ATTRIBUTES"), "3 of 10");
        assert_eq!(beside(&lines, "INNATE RESISTANCES"), "0 of 2");
        assert_eq!(
            row(&lines, "Reinforcement of the Lugians").map(|r| r.1),
            Some("+15 innate Strength")
        );
        assert_eq!(
            row(&lines, "Archmage's Endurance").map(|r| r.1),
            Some("+40% spell duration")
        );
        let others: Vec<i32> = lines
            .iter()
            .skip_while(
                |l| !matches!(l, Line::Heading { text, .. } if *text == "OTHER AUGMENTATIONS"),
            )
            .filter_map(|l| match l {
                Line::Row { held, .. } => Some(*held),
                _ => None,
            })
            .collect();
        assert_eq!(others[..3], [2, 1, 0]);
        // One no longer given shows only while it is held.
        assert!(row(&lines, "Tristra's Essence").is_none());
        assert!(row(&augmentation_lines(&with(&[(293, 1)])), "Tristra's Essence").is_some());
    }

    #[test]
    fn tooltips_tell_who_gives_each_and_where() {
        // Two Seers teach Destruction until another aura leaves one.
        let last = |ints: &[(u32, i32)]| {
            let lines = aura_lines(&with(ints));
            row(&lines, "Destruction").expect("it").2[2..].to_vec()
        };
        assert_eq!(last(&[(333, 6)]).len(), 2);
        assert_eq!(
            last(&[(333, 6), (344, 1)]),
            ["Ka'hiri teaches it west of Sawato at 27.1S, 48.6E."]
        );
        let lines = augmentation_lines(&with(&[(218, 10)]));
        let tip = |of| row(&lines, of).expect("the gem").2.last().cloned();
        assert_eq!(
            tip("Might of the Seventh Mule").as_deref(),
            Some("Give a Blank Augmentation Gem to Husoon in Zaikhal.")
        );
        // Only a gem no longer given has nobody to ask.
        for a in &AUGMENTATIONS {
            assert_eq!(a.5.is_empty(), a.2 == Limit::Retired, "{}", a.0);
        }
        // The attributes' trainers are named only while more can be had.
        let notes = |ints: &[(u32, i32)]| {
            augmentation_lines(&with(ints))
                .iter()
                .filter(|l| matches!(l, Line::Note(_)))
                .count()
        };
        assert_eq!((notes(&[]), notes(&[(218, 10)])), (2, 1));
    }

    #[test]
    fn dreamweave_s_vendor_of_nalicana_s_tokens_is_named_only_there() {
        let mut state = with(&[]);
        let last = |state: &GameState| {
            let lines = aura_lines(state);
            row(&lines, "Valor").expect("Valor").2.last().cloned()
        };
        assert_eq!(
            last(&state).as_deref(),
            Some("The tokens are on the tables beside her.")
        );
        state.server_id = Some(super::super::dreamweave::ID.into());
        assert_eq!(last(&state).as_deref(), Some(NALICANA_S_TOKENS));
    }

    #[test]
    fn a_number_past_the_most_stands_alone() {
        assert_eq!(of(5, 5), "5 of 5");
        assert_eq!(of(7, 5), "7");
    }
}
