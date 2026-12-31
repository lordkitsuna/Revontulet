//! Finished frames that may be needed again.

use std::collections::BTreeMap;
use std::collections::HashMap;

use revontulet_api::CacheMode;
use revontulet_api::Frame;

use crate::scheduler::JobKey;

/// Frames of up to so many bytes are small: such as a few numbers that a filter measured in a
/// large frame. Making one again can take as long as making that large frame.
const SMALL: usize = 1024;
/// How many small frames are kept, whatever the memory budget. Letting go of them would hardly make
/// room. On the GPU each has an allocation of its own, and a driver may stop at 4096 of those for
/// the whole program.
const MOST_SMALL: usize = 512;

/// Finished frames that may be needed again. Only an optimisation: emptying it
/// at any moment changes nothing but speed. The memory budget limits all but the small ones.
#[derive(Debug)]
pub(crate) struct Cache {
    mode: CacheMode,
    entries: HashMap<JobKey, Entry>,
    /// The large ones of these entries, least recently used first.
    large: BTreeMap<u64, JobKey>,
    /// The small ones.
    small: BTreeMap<u64, JobKey>,
    /// Counts uses, to order them.
    clock: u64,
}

#[derive(Debug)]
struct Entry {
    frame: Frame,
    last_use: u64,
    is_small: bool,
}

impl Cache {
    pub(crate) fn new(mode: CacheMode) -> Self {
        Self {
            mode,
            entries: HashMap::new(),
            large: BTreeMap::new(),
            small: BTreeMap::new(),
            clock: 0,
        }
    }

    pub(crate) fn insert(&mut self, key: JobKey, frame: Frame) {
        if self.mode == CacheMode::Off {
            return;
        }
        self.clock += 1;
        let bytes = frame.shape().byte_count();
        let entry = Entry {
            frame,
            last_use: self.clock,
            is_small: bytes.is_some_and(|bytes| bytes <= SMALL),
        };
        let by_use = if entry.is_small {
            &mut self.small
        } else {
            &mut self.large
        };
        // A frame that is made again has the same size.
        if let Some(replaced) = self.entries.insert(key, entry) {
            by_use.remove(&replaced.last_use);
        }
        by_use.insert(self.clock, key);
        if self.small.len() > MOST_SMALL
            && let Some((_, oldest)) = self.small.pop_first()
        {
            self.entries.remove(&oldest);
        }
    }

    pub(crate) fn get(&mut self, key: JobKey) -> Option<Frame> {
        let entry = self.entries.get_mut(&key)?;
        self.clock += 1;
        let by_use = if entry.is_small {
            &mut self.small
        } else {
            &mut self.large
        };
        by_use.remove(&entry.last_use);
        by_use.insert(self.clock, key);
        entry.last_use = self.clock;
        Some(entry.frame.clone())
    }

    /// Lets go of the least recently used large frame. False if there is none.
    pub(crate) fn remove_oldest(&mut self) -> bool {
        let Some((_, key)) = self.large.pop_first() else {
            return false;
        };
        self.entries.remove(&key);
        true
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.large.clear();
        self.small.clear();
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

    fn frame(width: usize) -> Frame {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, width, 1);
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
            cache.insert(key(number), frame(SMALL + 1));
        }
        cache.insert(key(1), frame(SMALL + 1));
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
        cache.insert(key(0), frame(1));
        assert!(cache.get(key(0)).is_none(), "nothing is kept");
    }

    #[test]
    fn small_frames_stay() {
        let mut cache = Cache::new(CacheMode::On);
        cache.insert(key(0), frame(SMALL));
        cache.insert(key(1), frame(SMALL + 1));
        assert!(cache.remove_oldest(), "there is a large frame");
        assert!(cache.get(key(1)).is_none(), "it is large");
        assert!(!cache.remove_oldest(), "there is no other large frame");
        assert!(cache.get(key(0)).is_some(), "it is small");
    }

    #[test]
    fn the_number_of_small_frames_is_limited() {
        let mut cache = Cache::new(CacheMode::On);
        for number in 0..=MOST_SMALL {
            cache.insert(key(number), frame(1));
        }
        assert!(cache.get(key(0)).is_none(), "one too many");
        assert!(cache.get(key(1)).is_some(), "the others stay");
        assert_eq!(cache.entries.len(), MOST_SMALL, "in both lists");
    }
}
