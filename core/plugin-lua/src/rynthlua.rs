//! RynthLua scripts: written for RynthSuite's RynthLua plugin, run in a VM of their own that
//! pauses them rather than stopping them.
//!
//! Every piece of a script's code (its file, each handler of an event, each `spawn`) is a thread,
//! run from [`TICK`] a turn at a time. The interrupt pauses the thread once the turn's time is
//! spent, and the next turn goes on from there, so a long loop makes the script slower and the game
//! no slower. The scheduler is `rynthlua/init.lua`; the script's globals are `rynthlua/api.lua` and
//! what it loads, over the plugin interface.
//!
//! RynthLua is part of RynthSuite, MIT, Copyright (c) 2025 tombohar.

use std::rc::Rc;
use std::time::Duration;

use mlua::{Lua, Table};
use pyreal_plugin_api::{Limits, ScriptError, ScriptErrorKind, ScriptInstance, VmClock};

use crate::{Budget, LuauInstance, Runs};

mod paint;
mod source;
#[cfg(test)]
mod tests;

pub use source::translate;

/// Start the script: `{ name, file, source, folder }`.
pub const START: &str = "rynth.start";
/// A turn of the script's threads: `{ ms, macro }`, `ms` the longest it may take.
pub const TICK: &str = "rynth.tick";
/// Run more code in the script's globals: `{ code }`.
pub const EXEC: &str = "rynth.exec";
/// The script is being stopped: its `OnScriptEnd` runs, now.
pub const STOP: &str = "rynth.stop";

/// What a script is told when code that cannot be paused ran past the stop.
pub const STUCK: &str = "this ran too long without a pause (a function given to string.gsub \
                         and a metatable's function cannot be paused)";

/// A VM for one RynthLua script.
///
/// # Errors
/// The VM could not be made.
pub fn instance(limits: Limits) -> Result<Box<dyn ScriptInstance>, ScriptError> {
    boxed(LuauInstance::new(limits, Runs::Rynth))
}

/// [`instance`], its turns timed by `clock`.
///
/// # Errors
/// The VM could not be made.
pub fn instance_with_clock(
    limits: Limits,
    clock: Rc<dyn VmClock>,
) -> Result<Box<dyn ScriptInstance>, ScriptError> {
    boxed(LuauInstance::with_clock_for(Runs::Rynth, limits, clock))
}

fn boxed(vm: mlua::Result<LuauInstance>) -> Result<Box<dyn ScriptInstance>, ScriptError> {
    match vm {
        Ok(vm) => Ok(Box::new(vm)),
        Err(e) => Err(ScriptError::new(ScriptErrorKind::Runtime, e.to_string())),
    }
}

/// What the scheduler is given besides the bindings': the clock in milliseconds, the source
/// translator, and a `string` library the script may add to, which its strings' methods read.
pub(crate) fn natives(
    lua: &Lua,
    clock: Rc<dyn VmClock>,
    budget: &Rc<Budget>,
) -> mlua::Result<Table> {
    let rynth = lua.create_table()?;
    rynth.set(
        "clock",
        lua.create_function(move |_, ()| Ok(ms(clock.now())))?,
    )?;
    rynth.set(
        "translate",
        lua.create_function(|_, (name, text): (String, mlua::LuaString)| {
            let text = text.to_string_lossy();
            translate(&text)
                .map(std::borrow::Cow::into_owned)
                .map_err(|(line, why)| mlua::Error::runtime(format!("{name}:{line}: {why}")))
        })?,
    )?;
    let b = Rc::clone(budget);
    rynth.set(
        "stuck",
        lua.create_function(move |_, ()| Ok(b.stuck.get()))?,
    )?;
    let own = lua.create_table()?;
    for pair in lua
        .globals()
        .get::<Table>("string")?
        .pairs::<mlua::Value, mlua::Value>()
    {
        let (k, v) = pair?;
        own.raw_set(k, v)?;
    }
    let meta = lua.create_table()?;
    meta.raw_set("__index", own.clone())?;
    lua.set_type_metatable::<mlua::LuaString>(Some(meta));
    rynth.set("string", own)?;
    rynth.set(
        "number_meta",
        lua.create_function(|lua, meta: Table| {
            lua.set_type_metatable::<mlua::Number>(Some(meta));
            Ok(())
        })?,
    )?;
    rynth.set("paint", paint::natives(lua)?)?;
    Ok(rynth)
}

/// Milliseconds, with a fraction.
fn ms(t: Duration) -> f64 {
    t.as_secs_f64() * 1000.0
}
