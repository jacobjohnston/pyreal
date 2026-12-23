//! Pyreal: a discarded pixel lives on for the pixels beside it, as WGSL has it.
//!
//! naga 31 writes `discard` as `OpKill`, which stops the pixel at once, so a derivative its
//! neighbours take afterwards is undefined. Direct3D and Metal keep such a pixel running with its
//! output thrown away, and so does `OpDemoteToHelperInvocation`, which takes its place here.

use std::vec::Vec;

const HEADER: usize = 5;
const OP_EXTENSION: u32 = 10;
const OP_CAPABILITY: u32 = 17;
const OP_PHI: u32 = 245;
const OP_LOOP_MERGE: u32 = 246;
const OP_SELECTION_MERGE: u32 = 247;
const OP_LABEL: u32 = 248;
const OP_BRANCH: u32 = 249;
const OP_KILL: u32 = 252;
const OP_UNREACHABLE: u32 = 255;
const OP_DEMOTE: u32 = 5380;
const DEMOTE_CAPABILITY: u32 = 5379;
const EXTENSION: &[u8] = b"SPV_EXT_demote_to_helper_invocation\0";

/// Each instruction's place, opcode and length.
fn instructions(words: &[u32]) -> impl Iterator<Item = (usize, u32, usize)> + '_ {
    let mut at = HEADER;
    core::iter::from_fn(move || {
        let word = *words.get(at)?;
        let len = (word >> 16) as usize;
        if len == 0 || at + len > words.len() {
            return None;
        }
        at += len;
        Some((at - len, word & 0xFFFF, len))
    })
}

/// Whether a block that branches to the block labelled `label` may be added: it exists, picks no
/// value by where it was entered from, and is reached.
fn may_enter(words: &[u32], label: u32) -> bool {
    let mut after = instructions(words)
        .skip_while(|&(at, op, _)| op != OP_LABEL || words[at + 1] != label)
        .skip(1);
    after
        .next()
        .is_some_and(|(_, op, _)| op != OP_PHI && op != OP_UNREACHABLE)
}

/// Turns each kill in a SPIR-V module into a demotion that goes on after the `if` it stands in;
/// returns how many it turned, and how many it left, which stand in no `if`.
pub fn demote_kills(words: &mut Vec<u32>) -> (usize, usize) {
    // The merge labels of the constructs open, and whether each is an `if`'s or a `switch`'s.
    let mut open: Vec<(u32, bool)> = Vec::new();
    let mut kills = Vec::new();
    let (mut left, mut extension_at) = (0, None);
    for (at, op, _) in instructions(words) {
        if op != OP_CAPABILITY {
            extension_at = extension_at.or(Some(at));
        }
        match op {
            OP_SELECTION_MERGE => open.push((words[at + 1], true)),
            OP_LOOP_MERGE => open.push((words[at + 1], false)),
            OP_LABEL => {
                while open
                    .last()
                    .is_some_and(|&(merge, _)| merge == words[at + 1])
                {
                    open.pop();
                }
            }
            OP_KILL => match open.last() {
                Some(&(merge, true)) if may_enter(words, merge) => kills.push((at, merge)),
                _ => left += 1,
            },
            _ => {}
        }
    }
    let Some(extension_at) = extension_at.filter(|_| !kills.is_empty()) else {
        return (0, left);
    };
    for &(at, merge) in kills.iter().rev() {
        words.splice(
            at..=at,
            [(1 << 16) | OP_DEMOTE, (2 << 16) | OP_BRANCH, merge],
        );
    }
    let mut head = std::vec![(2 << 16) | OP_CAPABILITY, DEMOTE_CAPABILITY];
    let name = EXTENSION.as_chunks::<4>().0;
    #[allow(clippy::cast_possible_truncation)]
    head.push(((name.len() as u32 + 1) << 16) | OP_EXTENSION);
    head.extend(name.iter().map(|c| u32::from_le_bytes(*c)));
    words.splice(extension_at..extension_at, head);
    (kills.len(), left)
}
