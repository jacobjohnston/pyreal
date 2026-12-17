//! Live diagnostics: the trace targets. **Instruments, not client features.**
//!
//! Each is a `tracing` target at `debug` level, off unless the log filter asks for it (the
//! client's `--log`, or `[Log] Level=`), and free when it is off: a site checks
//! `tracing::enabled!` before it builds anything. `--log info,pyreal::trace=debug` turns them all
//! on; one of them alone is `--log info,pyreal::trace::camera=debug`.
//!
//! - [`RAISE`](crate::trace::RAISE), `pyreal::trace::raise` -- the `+10` enable inputs on the
//!   **live** login path, which headless tests cannot see: every `Int64` quality as it arrives
//!   (`0x0013`'s table, the `0x02CF` / `0x02D0` updates), every stat-panel row select, and a watch
//!   on `0x100005EB` (the stat panel's `+10` footer button) that prints whenever its state, its
//!   attribute `0x0D`, the costs or the available experience change -- so a later refresh that
//!   overwrites the enable is visible as a second line, not as silence.
//! - [`NOTICE`](crate::trace::NOTICE), `pyreal::trace::notice` -- every inbound text-bearing
//!   notice (`0x02EB`, `0x028A`, `0x028B`, `0xF7E0`), every `0x01C7 UseDone` code and every
//!   `0xF750 Sound`, and which receivers took each chat line: the spew box at arrival, and the
//!   chat windows -- with their filters -- at render.
//! - [`CAMERA`](crate::trace::CAMERA), `pyreal::trace::camera` -- the body's position, the camera
//!   fields that decide the eye and the render frame, every 30th frame
//!   (`camera::trace_live_camera`).
//! - [`NET`](crate::trace::NET), `pyreal::trace::net` -- every received datagram's header.
//! - [`ITEMS`](crate::trace::ITEMS), `pyreal::trace::items` -- every stack count the server sends
//!   (`0x0197` and the stack-size quality), every create of a stack and every contain, move and
//!   remove, with the stack before and whether it was applied or refused and why, and every
//!   blob the session dropped.
//! - [`INTERACTION`](crate::trace::INTERACTION), `pyreal::trace::interaction` -- using things in
//!   the world: every request sent or held, every pick made for a gesture, every local refusal and
//!   ground-object notice, the server's move-tos for the player, the object and inventory events
//!   and public quality updates, and the player's control, move-to and open-container state
//!   whenever it changes (`app::movement`), with positions.
//!
//! The targets are not module paths because the UI crate emits `raise` and `notice` lines too, and
//! one filter has to reach both halves.

/// The `+10` raise trace's target.
pub const RAISE: &str = "pyreal::trace::raise";
/// The notice trace's target.
pub const NOTICE: &str = "pyreal::trace::notice";
/// The live camera trace's target.
pub const CAMERA: &str = "pyreal::trace::camera";
/// The received-datagram trace's target.
pub const NET: &str = "pyreal::trace::net";
/// The item and stack-count trace's target.
pub const ITEMS: &str = "pyreal::trace::items";
/// The interaction trace's target.
pub const INTERACTION: &str = "pyreal::trace::interaction";

/// Whether the log filter has [`RAISE`] on.
#[must_use]
pub fn raise() -> bool {
    tracing::enabled!(target: "pyreal::trace::raise", tracing::Level::DEBUG)
}

/// Whether the log filter has [`NOTICE`] on.
#[must_use]
pub fn notice() -> bool {
    tracing::enabled!(target: "pyreal::trace::notice", tracing::Level::DEBUG)
}

/// Whether the log filter has [`CAMERA`] on.
#[must_use]
pub fn camera() -> bool {
    tracing::enabled!(target: "pyreal::trace::camera", tracing::Level::DEBUG)
}

/// Whether the log filter has [`NET`] on.
#[must_use]
pub fn net() -> bool {
    tracing::enabled!(target: "pyreal::trace::net", tracing::Level::DEBUG)
}

/// Whether the log filter has [`ITEMS`] on.
#[must_use]
pub fn items() -> bool {
    tracing::enabled!(target: "pyreal::trace::items", tracing::Level::DEBUG)
}

/// Whether the log filter has [`INTERACTION`] on.
#[must_use]
pub fn interaction() -> bool {
    tracing::enabled!(target: "pyreal::trace::interaction", tracing::Level::DEBUG)
}

/// An object as the interaction trace names it: its name, id, type, container, wielder and the
/// description bits that decide a use (`OPENABLE` 0x1, `STUCK` 0x4).
#[must_use]
pub fn thing(world: &pyreal_client_model::World, id: pyreal_primitives::ObjectId) -> String {
    let Some(w) = world.weenie(id) else {
        return format!("{:#010x} (unknown)", id.0);
    };
    format!(
        "{:?} {:#010x} type={:#x} bits={:#x} openable={} in={:#010x} wielder={:#010x} useability={:#x}",
        w.pwd.name,
        id.0,
        w.pwd.obj_type,
        w.pwd.bitfield,
        w.pwd.bitfield & pyreal_rules::weenie::bitfield::OPENABLE != 0,
        w.pwd.container_id.unwrap_or_default().0,
        w.pwd.wielder_id.unwrap_or_default().0,
        w.pwd.useability.unwrap_or(0),
    )
}

/// The thing the interaction trace measures the player's distance to: the last one a use was
/// sent for.
static FOCUS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The last state line the interaction trace wrote, and when.
static LAST_STATE: std::sync::Mutex<Option<(String, f64)>> = std::sync::Mutex::new(None);

/// Sets the thing the interaction trace measures distance to.
pub fn set_focus(id: pyreal_primitives::ObjectId) {
    FOCUS.store(id.0, std::sync::atomic::Ordering::Relaxed);
}

/// The thing the interaction trace measures distance to, if any.
#[must_use]
pub fn focus() -> Option<pyreal_primitives::ObjectId> {
    let id = FOCUS.load(std::sync::atomic::Ordering::Relaxed);
    (id != 0).then_some(pyreal_primitives::ObjectId(id))
}

/// Whether a state line is due: its flags changed, or it is moving and half a second has passed.
pub fn state_due(flags: &str, moving: bool, now: f64) -> bool {
    let Ok(mut last) = LAST_STATE.lock() else {
        return false;
    };
    let due = match last.as_ref() {
        None => true,
        Some((f, t)) => f != flags || (moving && now - t >= 0.5),
    };
    if due {
        *last = Some((flags.to_owned(), now));
    }
    due
}

/// A position as the interaction trace writes it: cell and origin to the centimetre.
#[must_use]
pub fn position(p: &pyreal_primitives::Position) -> String {
    let o = p.frame.origin;
    format!("{:#010x} [{:.2} {:.2} {:.2}]", p.cell.0, o.x, o.y, o.z)
}

/// An object as the item trace names it: its name, id, stack, largest stack, container and the
/// stamp it holds for the stack-size key.
#[must_use]
pub fn item(world: &pyreal_client_model::World, id: pyreal_primitives::ObjectId) -> String {
    let Some(w) = world.weenie(id) else {
        return format!("{:#010x} (unknown)", id.0);
    };
    let stamp = w
        .stamper
        .as_ref()
        .and_then(|s| s.stamp(pyreal_protocol::items::ItemUpdateStackSize::STAMPER_KEY));
    format!(
        "{:?} {:#010x} stack={:?} max={:?} in={:#010x} stamp={stamp:?}",
        w.pwd.name,
        id.0,
        w.pwd.stack_size,
        w.pwd.max_stack_size,
        w.pwd.container_id.unwrap_or_default().0,
    )
}

/// The first `max` bytes as lower-case hex, with a `..` when truncated.
#[must_use]
pub fn hex(bytes: &[u8], max: usize) -> String {
    let mut s: String = bytes.iter().take(max).map(|b| format!("{b:02x}")).collect();
    if bytes.len() > max {
        s.push_str("..");
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_targets_share_the_prefix_one_filter_turns_on() {
        for t in [
            super::RAISE,
            super::NOTICE,
            super::CAMERA,
            super::NET,
            super::ITEMS,
            super::INTERACTION,
        ] {
            assert!(t.starts_with("pyreal::trace::"), "{t}");
        }
    }

    #[test]
    fn a_state_line_is_due_on_a_change_or_every_half_second_of_a_move_to() {
        assert!(super::state_due("a", false, 10.0));
        assert!(
            !super::state_due("a", false, 20.0),
            "standing still, unchanged"
        );
        assert!(super::state_due("b", false, 20.1), "changed");
        assert!(
            !super::state_due("b", true, 20.4),
            "moving, under half a second"
        );
        assert!(
            super::state_due("b", true, 20.6),
            "moving, half a second on"
        );
    }
}
