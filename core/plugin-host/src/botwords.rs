//! The bots' command words the player types: VTank's `/vt`, RynthAi's `/ra`, Mag-Tools' `/mt` and
//! UtilityBelt's `/ub`, read into what the client's own automation does for them. A plugin that
//! claims one of the verbs answers it instead.

use pyreal_plugin_api::BotFeature;

/// The verbs, as [`crate::calls::BOT_VERBS`] names them.
pub use crate::calls::BOT_VERBS;

/// What a command word asks of the automation.
#[derive(Debug, Clone, PartialEq)]
pub enum Word {
    /// Carry on after a stop or a pause.
    Start,
    /// Stop until started again; what is switched on stays on.
    Stop,
    /// Pause for this many seconds.
    Pause(u32),
    /// Everything off and peace.
    Panic,
    /// A VTank option set: the feature it switches and how.
    Set(BotFeature, bool),
    /// A VTank option read.
    Get(BotFeature),
    /// `/vt meta load <name>`: choose the meta from the metas folder and turn it on.
    MetaLoad(String),
    /// `/vt setmetastate <state>`.
    MetaState(String),
}

/// RynthAi's pause with no time, and its limits.
pub const PAUSE_SECS: u32 = 60;
pub const PAUSE_MAX_SECS: u32 = 3600;

/// The command `verb` (one of [`BOT_VERBS`], lower case) with `words` after it: what it asks, or
/// what to tell the player when it isn't one the client answers.
///
/// # Errors
/// The sentence for the player: the word isn't answered here, or its option is unknown.
pub fn read(verb: &str, words: &[String]) -> Result<Word, String> {
    let w = |i: usize| {
        words
            .get(i)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let first = w(0);
    match (verb, first.as_str()) {
        ("vt" | "ra", "start" | "resume") => Ok(Word::Start),
        ("vt" | "ra", "stop") => Ok(Word::Stop),
        ("vt" | "ra", "pause") => {
            let secs = match words.get(1) {
                None => PAUSE_SECS,
                Some(s) => s
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .map(|x| {
                        u32::try_from(pyreal_primitives::num::to_i64_f64(
                            x.round().clamp(1.0, 3600.0),
                        ))
                        .unwrap_or(PAUSE_SECS)
                    })
                    .ok_or_else(|| format!("/{verb} pause takes a number of seconds."))?,
            };
            Ok(Word::Pause(secs.clamp(1, PAUSE_MAX_SECS)))
        }
        ("ra", "panic") => Ok(Word::Panic),
        ("vt", "meta") if w(1) == "load" => {
            let name = words.get(2..).map(|w| w.join(" ")).unwrap_or_default();
            if name.trim().is_empty() {
                return Err("/vt meta load takes the name of a meta in your metas folder.".into());
            }
            Ok(Word::MetaLoad(name))
        }
        ("vt", "setmetastate") => {
            let state = words.get(1..).map(|w| w.join(" ")).unwrap_or_default();
            if state.trim().is_empty() {
                return Err("/vt setmetastate takes the name of a state.".into());
            }
            Ok(Word::MetaState(state))
        }
        ("vt" | "mt", "opt") => {
            let name = words.get(2).map(String::as_str).unwrap_or_default();
            let f = crate::calls::vtank_option(name).ok_or_else(|| {
                if name.is_empty() {
                    format!("/{verb} opt set <option> <value>, or /{verb} opt get <option>.")
                } else {
                    format!("{name} is not an option this client's automation has.")
                }
            })?;
            match w(1).as_str() {
                "get" => Ok(Word::Get(f)),
                "set" => {
                    let v = w(3);
                    let on = match v.as_str() {
                        "true" | "on" | "yes" => true,
                        "false" | "off" | "no" => false,
                        n => n
                            .parse::<f64>()
                            .map(|x| x != 0.0)
                            .map_err(|_| format!("{name} is set to true or false."))?,
                    };
                    Ok(Word::Set(f, on))
                }
                _ => Err(format!(
                    "/{verb} opt set <option> <value>, or /{verb} opt get <option>."
                )),
            }
        }
        _ => Err(format!(
            "The client's automation doesn't answer /{verb} {}. It answers /vt and /ra start, \
             stop and pause, /ra panic, /vt opt set and get, /vt meta load and /vt setmetastate.",
            words.join(" ")
        )
        .replace(" . It", ". It")),
    }
}

#[cfg(test)]
mod tests {
    use super::{read, Word};
    use pyreal_plugin_api::BotFeature;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn the_common_command_words_read_as_the_automation_asks() {
        assert_eq!(read("vt", &words("start")), Ok(Word::Start));
        assert_eq!(read("ra", &words("Resume")), Ok(Word::Start));
        assert_eq!(read("ra", &words("stop")), Ok(Word::Stop));
        assert_eq!(read("ra", &words("pause")), Ok(Word::Pause(60)));
        assert_eq!(read("ra", &words("pause 5000")), Ok(Word::Pause(3600)));
        assert_eq!(read("ra", &words("pause 0")), Ok(Word::Pause(1)));
        assert_eq!(read("ra", &words("panic")), Ok(Word::Panic));
        assert_eq!(
            read("vt", &words("opt set EnableCombat false")),
            Ok(Word::Set(BotFeature::Combat, false))
        );
        assert_eq!(
            read("mt", &words("opt set enablelooting 1")),
            Ok(Word::Set(BotFeature::Loot, true))
        );
        assert_eq!(
            read("vt", &words("opt get EnableBuffing")),
            Ok(Word::Get(BotFeature::SelfBuff))
        );
        assert_eq!(
            read("vt", &words("meta load Colier Mines Hunt")),
            Ok(Word::MetaLoad("Colier Mines Hunt".into()))
        );
        assert_eq!(
            read("vt", &words("setmetastate Sell")),
            Ok(Word::MetaState("Sell".into()))
        );
        assert!(read("vt", &words("meta load")).is_err());
    }

    #[test]
    fn a_word_the_client_does_not_answer_says_what_it_does_answer() {
        let e = read("ub", &words("mexec 1+1")).expect_err("not answered");
        assert!(
            e.starts_with("The client's automation doesn't answer /ub mexec 1+1."),
            "{e}"
        );
        let e = read("ra", &words("")).expect_err("no word");
        assert!(
            e.starts_with("The client's automation doesn't answer /ra. It"),
            "{e}"
        );
        let e = read("vt", &words("opt set EnableFlying true")).expect_err("unknown");
        assert_eq!(
            e,
            "EnableFlying is not an option this client's automation has."
        );
        assert!(read("vt", &words("opt set EnableCombat maybe")).is_err());
        assert!(read("ra", &words("pause soon")).is_err());
    }
}
