//! Finished frames that may be needed again.

use std::collections::BTreeMap;
use std::collections::HashMap;

use revontulet_api::CacheMode;
use revontulet_api::Frame;

use crate::scheduler::JobKey;

/// Finished frames that may be needed again. Only an optimisation: emptying it
/// at any moment changes nothing but speed. The memory budget limits it.
#[derive(Debug)]
pub(crate) struct Cache {
    mode: CacheMode,
    entries: HashMap<JobKey, Entry>,
    /// The same entries, least recently used first.
    by_use: BTreeMap<u64, JobKey>,
    /// Counts uses, to order them.
    clock: u64,
}

#[derive(Debug)]
struct Entry {
    frame: Frame,
    last_use: u64,
}

impl Cache {
    pub(crate) fn new(mode: CacheMode) -> Self {
        Self {
            mode,
            entries: HashMap::new(),
            by_use: BTreeMap::new(),
            clock: 0,
        }
    }

    pub(crate) fn insert(&mut self, key: JobKey, frame: Frame) {
        if self.mode == CacheMode::Off {
            return;
        }
        self.clock += 1;
        let entry = Entry {
            frame,
            last_use: self.clock,
        };
        if let Some(replaced) = self.entries.insert(key, entry) {
            self.by_use.remove(&replaced.last_use);
        }
        self.by_use.insert(self.clock, key);
    }

    pub(crate) fn get(&mut self, key: JobKey) -> Option<Frame> {
        let entry = self.entries.get_mut(&key)?;
        self.clock += 1;
        self.by_use.remove(&entry.last_use);
        self.by_use.insert(self.clock, key);
        entry.last_use = self.clock;
        Some(entry.frame.clone())
    }

    /// Lets go of the least recently used frame. False if there is none.
    pub(crate) fn remove_oldest(&mut self) -> bool {
        let Some((_, key)) = self.by_use.pop_first() else {
            return false;
        };
        self.entries.remove(&key);
        true
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.by_use.clear();
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use std::sync::Arc;

    use revontulet_api::ClipInfo;
    use revontulet_api::FrameShape;
    use revontulet_api::PlaneLayout;
    use revontulet_api::SampleFormat;
    use revontulet_api::internals;
    use revontulet_api::internals::MemoryUse;

    use super::*;

    fn key(frame: usize) -> JobKey {
        JobKey { node: 1, frame }
    }

    fn frame() -> Frame {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 1, 1);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let memory = Arc::new(MemoryUse::default());
        internals::new_render_context(&info, &memory, None)
            .new_frame()
            .finish()
    }

    #[test]
    fn the_least_recently_used_frame_goes_first() {
        let mut cache = Cache::new(CacheMode::On);
        for number in 0..3 {
            cache.insert(key(number), frame());
        }
        cache.insert(key(1), frame());
        assert!(cache.get(key(0)).is_some(), "frame 0 is cached");
        assert!(cache.remove_oldest(), "there is a frame to remove");
        assert!(cache.get(key(2)).is_none(), "frame 2 was used longest ago");
        assert!(cache.remove_oldest(), "there is a frame to remove");
        assert!(cache.get(key(1)).is_none(), "frame 1 was next");
        assert!(cache.remove_oldest(), "frame 0 is left");
        assert!(!cache.remove_oldest(), "now the cache is empty");
    }

    #[test]
    fn a_switched_off_cache_keeps_nothing() {
        let mut cache = Cache::new(CacheMode::Off);
        cache.insert(key(0), frame());
        assert!(cache.get(key(0)).is_none(), "nothing is kept");
    }
}
