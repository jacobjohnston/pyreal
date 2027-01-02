//! Pyreal: a large texture array's textures, kept resident by one residency set instead of a
//! `useResource` for each in each pass (see PYREAL.md).

use alloc::{sync::Arc, vec::Vec};
use core::{
    ptr::NonNull,
    sync::atomic::{AtomicU64, Ordering},
};
use std::{sync::OnceLock, time::Instant};

use hashbrown::HashMap;
use objc2::{available, rc::Retained, runtime::ProtocolObject};
use objc2_metal::{
    MTLAllocation, MTLDevice, MTLResidencySet, MTLResidencySetDescriptor, MTLResource, MTLTexture,
};

use super::UseResourceInfo;

/// Arrays smaller than this keep a `useResource` for each texture.
const LEAST: u32 = 64;

/// How long after a texture's last write it still gets a `useResource`, which is also what makes
/// Metal hold a pass back until the write is done. A residency set doesn't.
const TRACKED_MS: u64 = 2_000;

/// When a texture was last written, or first read after a write, ms.
#[derive(Debug)]
pub(super) struct LastWrite(AtomicU64);

impl LastWrite {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(now_ms())))
    }

    pub(super) fn note(&self) {
        self.0.store(now_ms(), Ordering::Relaxed);
    }
}

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Whether an array of `count` textures is given a set. `PYREAL_TABLE_SET=0` turns the sets off.
pub(super) fn wanted(count: u32) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    count >= LEAST
        && *ON.get_or_init(|| {
            available!(macos = 15.0, ios = 18.0, tvos = 18.0, visionos = 2.0)
                && std::env::var("PYREAL_TABLE_SET").as_deref() != Ok("0")
        })
}

#[derive(Debug)]
struct Entry {
    texture: NonNull<ProtocolObject<dyn MTLTexture>>,
    info: UseResourceInfo,
    written: Arc<LastWrite>,
}

/// The textures of a bind group's large arrays.
#[derive(Debug, Default)]
pub(super) struct TableSet {
    index: HashMap<NonNull<ProtocolObject<dyn MTLTexture>>, usize>,
    entries: Vec<Entry>,
    set: Option<Retained<ProtocolObject<dyn MTLResidencySet>>>,
}

impl TableSet {
    pub(super) fn add(&mut self, view: &super::TextureView) -> &mut UseResourceInfo {
        let texture = view.as_raw();
        let at = *self.index.entry(texture).or_insert_with(|| {
            self.entries.push(Entry {
                texture,
                info: UseResourceInfo::default(),
                written: Arc::clone(&view.written),
            });
            self.entries.len() - 1
        });
        &mut self.entries[at].info
    }

    /// Makes the set, once every texture is added. Without one, each keeps its `useResource`.
    pub(super) fn finish(&mut self, device: &ProtocolObject<dyn MTLDevice>) {
        self.index = HashMap::new();
        if self.entries.is_empty() {
            return;
        }
        let desc = MTLResidencySetDescriptor::new();
        unsafe { desc.setInitialCapacity(self.entries.len()) };
        let set = match device.newResidencySetWithDescriptor_error(&desc) {
            Ok(set) => set,
            Err(e) => {
                log::warn!("no residency set for {} textures: {e}", self.entries.len());
                return;
            }
        };
        for entry in &self.entries {
            let texture = unsafe { entry.texture.as_ref() };
            // A view's memory is its parent's.
            match texture.parentTexture() {
                Some(parent) => set.addAllocation(as_allocation(&parent)),
                None => set.addAllocation(as_allocation(texture)),
            }
        }
        set.commit();
        self.set = Some(set);
    }

    pub(super) fn set(&self) -> Option<&ProtocolObject<dyn MTLResidencySet>> {
        self.set.as_deref()
    }

    /// Calls `each` with every texture that still needs its `useResource`.
    pub(super) fn tracked(
        &self,
        mut each: impl FnMut(&ProtocolObject<dyn MTLResource>, &UseResourceInfo),
    ) {
        let now = now_ms();
        for entry in &self.entries {
            if self.set.is_none()
                || now.saturating_sub(entry.written.0.load(Ordering::Relaxed)) < TRACKED_MS
            {
                each(
                    ProtocolObject::from_ref(unsafe { entry.texture.as_ref() }),
                    &entry.info,
                );
            }
        }
    }
}

fn as_allocation(texture: &ProtocolObject<dyn MTLTexture>) -> &ProtocolObject<dyn MTLAllocation> {
    ProtocolObject::from_ref(texture)
}
