//! `MemoryPool`: buffers that are used again, since making one is slow.

use std::collections::VecDeque;
use std::sync::Mutex;

const LOCK: &str = "nothing panics while the pool is locked";

/// Something whose size does not change.
pub(crate) trait HasSize {
    fn size(&self) -> usize;
}

/// Buffers that nobody uses, up to a number of bytes in all.
pub(crate) struct MemoryPool<T> {
    limit: usize,
    /// Those given back longest ago come first.
    free: Mutex<VecDeque<T>>,
}

impl<T: HasSize> MemoryPool<T> {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit,
            free: Mutex::new(VecDeque::new()),
        }
    }

    /// A buffer of at least `size` bytes, but not much more.
    pub(crate) fn take(&self, size: usize) -> Option<T> {
        let mut free = self.free.lock().expect(LOCK);
        let fitting = size..=size.saturating_add(size / 4);
        let place = free
            .iter()
            .position(|buffer| fitting.contains(&buffer.size()))?;
        free.remove(place)
    }

    /// Keeps a buffer that nobody uses, not even the GPU.
    pub(crate) fn give_back(&self, buffer: T) {
        let mut dropped = Vec::new();
        let mut free = self.free.lock().expect(LOCK);
        free.push_back(buffer);
        let mut total: usize = free.iter().map(T::size).sum();
        while total > self.limit
            && let Some(oldest) = free.pop_front()
        {
            total -= oldest.size();
            dropped.push(oldest);
        }
        // Freeing memory is slow, so others do not wait for it.
        drop(free);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    struct Block(usize);

    impl HasSize for Block {
        fn size(&self) -> usize {
            self.0
        }
    }

    #[test]
    fn buffers_come_back_if_they_fit() {
        let pool = MemoryPool::new(1000);
        pool.give_back(Block(100));
        assert_eq!(pool.take(101), None, "too small");
        assert_eq!(pool.take(50), None, "much too large");
        assert_eq!(pool.take(90), Some(Block(100)));
        assert_eq!(pool.take(90), None, "it is taken");
    }

    #[test]
    fn the_oldest_go_when_there_are_too_many() {
        let pool = MemoryPool::new(250);
        for size in [100, 101, 102] {
            pool.give_back(Block(size));
        }
        assert_eq!(pool.take(100), Some(Block(101)), "100 is gone");
        pool.give_back(Block(999));
        assert_eq!(pool.take(999), None, "it alone is over the limit");
    }
}
