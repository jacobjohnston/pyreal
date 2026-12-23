//! Pyreal: a texture picked by an index that varies from pixel to pixel stays marked as such once
//! it is joined to its sampler.
//!
//! naga 31 decorates the image it loads from a binding array `NonUniform`, and not the
//! `OpSampledImage` made of it, which is the operand Vulkan reads the mark from
//! (VUID-RuntimeSpirv-NonUniform-06274). Without it a driver may read one pixel's texture for
//! every pixel shaded beside it.

use std::collections::HashSet;
use std::vec::Vec;

const HEADER: usize = 5;
const OP_DECORATE: u32 = 71;
const OP_SAMPLED_IMAGE: u32 = 86;
const NON_UNIFORM: u32 = 5300;

/// Marks the sampled images in a SPIR-V module that are made of a marked image or sampler;
/// returns how many.
pub fn mark_sampled_images(words: &mut Vec<u32>) -> usize {
    let mut marked = HashSet::new();
    let mut after = 0;
    let mut bare = Vec::new();
    let mut at = HEADER;
    while at < words.len() {
        let len = (words[at] >> 16) as usize;
        if len == 0 || at + len > words.len() {
            return 0;
        }
        let parts = &words[at + 1..at + len];
        match (words[at] & 0xFFFF, parts) {
            (OP_DECORATE, &[target, NON_UNIFORM]) => {
                marked.insert(target);
                after = at + len;
            }
            // Its type, itself, the image and the sampler.
            (OP_SAMPLED_IMAGE, &[_, made, image, sampler])
                if !marked.contains(&made)
                    && (marked.contains(&image) || marked.contains(&sampler)) =>
            {
                bare.push(made);
            }
            _ => {}
        }
        at += len;
    }
    let marks: Vec<u32> = bare
        .iter()
        .flat_map(|&made| [(3 << 16) | OP_DECORATE, made, NON_UNIFORM])
        .collect();
    words.splice(after..after, marks);
    bare.len()
}
