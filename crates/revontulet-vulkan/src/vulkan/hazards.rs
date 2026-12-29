//! `Hazards`: finds out which commands have to wait for earlier ones.

use crate::vulkan::descriptor_sets::BoundRange;

/// The memory that commands use which may still overlap.
#[derive(Default)]
pub(crate) struct Hazards {
    written: Vec<BoundRange>,
    read: Vec<BoundRange>,
}

impl Hazards {
    /// Adds a command that writes `target` and reads `sources`. True if it has
    /// to wait for all commands before it.
    pub(crate) fn add(&mut self, target: BoundRange, sources: &[BoundRange]) -> bool {
        let has_to_wait = sources.iter().any(|source| overlaps(source, &self.written))
            || overlaps(&target, &self.written)
            || overlaps(&target, &self.read);
        if has_to_wait {
            self.written.clear();
            self.read.clear();
        }
        self.written.push(target);
        self.read.extend_from_slice(sources);
        has_to_wait
    }
}

fn overlaps(range: &BoundRange, others: &[BoundRange]) -> bool {
    others.iter().any(|other| {
        range.buffer == other.buffer
            && range.offset < other.offset + other.size
            && other.offset < range.offset + range.size
    })
}

#[cfg(test)]
mod tests {
    use vulkanalia::vk;
    use vulkanalia::vk::Handle;

    use super::*;

    fn range(buffer: u64, offset: usize) -> BoundRange {
        BoundRange {
            buffer: vk::Buffer::from_raw(buffer),
            offset,
            size: 100,
        }
    }

    #[test]
    fn only_commands_that_share_memory_wait() {
        let mut hazards = Hazards::default();
        assert!(!hazards.add(range(1, 0), &[range(2, 0)]), "the first");
        assert!(!hazards.add(range(1, 100), &[range(2, 0)]), "next to it");
        assert!(hazards.add(range(3, 0), &[range(1, 50)]), "reads results");
        assert!(!hazards.add(range(4, 0), &[range(1, 0)]), "waited already");
        assert!(hazards.add(range(1, 0), &[]), "overwrites what is read");
        assert!(hazards.add(range(1, 99), &[]), "overwrites results");
    }
}
