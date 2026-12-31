//! Pyreal: a whole record read from a buffer, read member by member.
//!
//! Qualcomm's own Vulkan driver forgets where a structure's members lie when the structure is loaded
//! whole from a buffer and passed to a function: it reads what follows a `vec3` four bytes too far
//! on, as though each `vec3` filled 16 (<https://github.com/gfx-rs/wgpu/issues/10621>). A lamp's
//! reach and place came back garbage, so the clusters missed nearly every lamp, and a count so
//! misread can run a loop until the device is lost. Each member loaded by itself comes back right, so an
//! `OpLoad` of a structure becomes a load of each of its members and an `OpCompositeConstruct`.

use std::{collections::BTreeMap, vec::Vec};

const HEADER: usize = 5;
const BOUND: usize = 3;
const OP_TYPE_INT: u32 = 21;
const OP_TYPE_ARRAY: u32 = 28;
const OP_TYPE_STRUCT: u32 = 30;
const OP_TYPE_POINTER: u32 = 32;
const OP_CONSTANT: u32 = 43;
const OP_FUNCTION: u32 = 54;
const OP_VARIABLE: u32 = 59;
const OP_LOAD: u32 = 61;
const OP_ACCESS_CHAIN: u32 = 65;
const OP_IN_BOUNDS_ACCESS_CHAIN: u32 = 66;
const OP_COMPOSITE_CONSTRUCT: u32 = 80;
const STORAGE_UNIFORM: u32 = 2;
const STORAGE_BUFFER: u32 = 12;
/// The longest array in a record read an element at a time; a longer one is loaded whole.
const ARRAY_MOST: u32 = 16;

/// The GPUs seen to misread a record under Qualcomm's own driver, as their names have them: the 650
/// and X1-85 (gfx-rs/wgpu issue 10621), the 750 (Pyreal's pull request 28) and the 830 (Dawn's pull
/// request 114). The 740 was tried and reads them right. One is added here only once seen.
const MISREAD: [&str; 4] = ["650", "750", "830", "X1-85"];

/// Whether the GPU `name` misreads records under Qualcomm's own driver.
pub fn misread(name: &str) -> bool {
    name.split_whitespace().any(|word| MISREAD.contains(&word))
}

fn op(code: u32, operands: &[u32]) -> Vec<u32> {
    #[allow(clippy::cast_possible_truncation)]
    let mut words = std::vec![((operands.len() as u32 + 1) << 16) | code];
    words.extend_from_slice(operands);
    words
}

/// What a module declares, and what is declared for the loads.
#[derive(Default)]
struct Module {
    next: u32,
    u32_type: Option<u32>,
    structs: BTreeMap<u32, Vec<u32>>,
    /// An array type's element type and length.
    arrays: BTreeMap<u32, (u32, u32)>,
    /// A pointer type's storage class and what it points to, and the other way round.
    pointers: BTreeMap<u32, (u32, u32)>,
    pointer_to: BTreeMap<(u32, u32), u32>,
    constants: BTreeMap<u32, (u32, u32)>,
    index: BTreeMap<u32, u32>,
    /// The type of each pointer value.
    values: BTreeMap<u32, u32>,
    /// Declarations to add before the first function.
    added: Vec<u32>,
}

impl Module {
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    fn index(&mut self, k: u32) -> u32 {
        if let Some(&id) = self.index.get(&k) {
            return id;
        }
        let ty = self.u32_type.unwrap_or_else(|| {
            let ty = self.id();
            self.added.extend(op(OP_TYPE_INT, &[ty, 32, 0]));
            self.u32_type = Some(ty);
            ty
        });
        let id = self.id();
        self.added.extend(op(OP_CONSTANT, &[ty, id, k]));
        self.index.insert(k, id);
        id
    }

    fn pointer(&mut self, class: u32, ty: u32) -> u32 {
        if let Some(&id) = self.pointer_to.get(&(class, ty)) {
            return id;
        }
        let id = self.id();
        self.added.extend(op(OP_TYPE_POINTER, &[id, class, ty]));
        self.pointer_to.insert((class, ty), id);
        id
    }

    /// The types of `ty`'s parts, where it is read in parts.
    fn parts(&self, ty: u32) -> Option<Vec<u32>> {
        if let Some(members) = self.structs.get(&ty) {
            return Some(members.clone());
        }
        let &(element, len) = self.arrays.get(&ty)?;
        (len <= ARRAY_MOST).then(|| std::vec![element; len as usize])
    }

    /// Loads the `ty` that lies `path` into `base` as `result`, in parts where it has them.
    fn load(
        &mut self,
        out: &mut Vec<u32>,
        (ty, result): (u32, u32),
        (class, base): (u32, u32),
        path: &mut Vec<u32>,
        access: &[u32],
    ) {
        let Some(parts) = self.parts(ty) else {
            let (pointer_type, pointer) = (self.pointer(class, ty), self.id());
            let mut chain = std::vec![pointer_type, pointer, base];
            chain.extend_from_slice(path);
            out.extend(op(OP_ACCESS_CHAIN, &chain));
            let mut load = std::vec![ty, result, pointer];
            load.extend_from_slice(access);
            out.extend(op(OP_LOAD, &load));
            return;
        };
        let mut made = std::vec![ty, result];
        for (k, part) in (0..).zip(parts) {
            let (index, value) = (self.index(k), self.id());
            path.push(index);
            self.load(out, (part, value), (class, base), path, access);
            path.pop();
            made.push(value);
        }
        out.extend(op(OP_COMPOSITE_CONSTRUCT, &made));
    }
}

/// Splits each load of a structure from a storage or uniform buffer into loads of its members;
/// returns how many it split.
pub fn split_record_loads(words: &mut Vec<u32>) -> usize {
    let mut m = Module {
        next: words[BOUND],
        ..Default::default()
    };
    let mut out = words[..HEADER].to_vec();
    let (mut at, mut functions_at, mut split) = (HEADER, None, 0);
    while let Some(&word) = words.get(at) {
        let (len, code) = ((word >> 16) as usize, word & 0xFFFF);
        if len == 0 || at + len > words.len() {
            return 0;
        }
        let w = &words[at..at + len];
        at += len;
        match code {
            OP_TYPE_INT if w[2] == 32 && w[3] == 0 => m.u32_type = Some(w[1]),
            OP_TYPE_STRUCT => {
                m.structs.insert(w[1], w[2..].to_vec());
            }
            OP_TYPE_ARRAY => {
                if let Some(&(_, count)) = m.constants.get(&w[3]) {
                    m.arrays.insert(w[1], (w[2], count));
                }
            }
            OP_TYPE_POINTER => {
                m.pointers.insert(w[1], (w[2], w[3]));
                m.pointer_to.insert((w[2], w[3]), w[1]);
            }
            OP_CONSTANT if len == 4 => {
                m.constants.insert(w[2], (w[1], w[3]));
                if Some(w[1]) == m.u32_type {
                    m.index.entry(w[3]).or_insert(w[2]);
                }
            }
            OP_FUNCTION => {
                functions_at.get_or_insert(out.len());
            }
            OP_VARIABLE | OP_ACCESS_CHAIN | OP_IN_BOUNDS_ACCESS_CHAIN => {
                m.values.insert(w[2], w[1]);
            }
            OP_LOAD if m.structs.contains_key(&w[1]) => {
                let class = m
                    .values
                    .get(&w[3])
                    .and_then(|ty| m.pointers.get(ty))
                    .map(|p| p.0);
                if let Some(class @ (STORAGE_UNIFORM | STORAGE_BUFFER)) = class {
                    let access = w[4..].to_vec();
                    m.load(
                        &mut out,
                        (w[1], w[2]),
                        (class, w[3]),
                        &mut Vec::new(),
                        &access,
                    );
                    split += 1;
                    continue;
                }
            }
            _ => {}
        }
        out.extend_from_slice(w);
    }
    if let (true, Some(functions_at)) = (split > 0, functions_at) {
        let added = core::mem::take(&mut m.added);
        out.splice(functions_at..functions_at, added);
        out[BOUND] = m.next;
        *words = out;
        return split;
    }
    0
}
