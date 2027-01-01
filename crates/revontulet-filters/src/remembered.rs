//! `Remembered`: what a filter worked out for its last frame.

use std::sync::Arc;
use std::sync::Mutex;

use revontulet_api::Result;

/// Something that depends on what frames state, which is mostly the same for all frames of a clip.
pub(crate) struct Remembered<K, V> {
    last: Mutex<Option<(K, Arc<V>)>>,
}

impl<K, V> Default for Remembered<K, V> {
    fn default() -> Self {
        Self {
            last: Mutex::default(),
        }
    }
}

impl<K: PartialEq, V> Remembered<K, V> {
    /// What `make` returns, or returned for the last frame if `key` is the same. Two threads may
    /// both make it, which does no harm.
    pub(crate) fn get(&self, key: K, make: impl FnOnce() -> Result<V>) -> Result<Arc<V>> {
        let lock = || self.last.lock().expect("nothing panics while it is locked");
        if let Some((last, value)) = &*lock()
            && *last == key
        {
            return Ok(Arc::clone(value));
        }
        let value = Arc::new(make()?);
        *lock() = Some((key, Arc::clone(&value)));
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use revontulet_api::Error;

    use super::*;

    #[test]
    fn makes_again_only_for_another_key() {
        let remembered = Remembered::default();
        let mut made = Vec::new();
        for key in [1, 1, 2, 2, 1] {
            let value = remembered.get(key, || {
                made.push(key);
                Ok(key * 10)
            });
            assert_eq!(*value.expect("it was made"), key * 10, "key {key}");
        }
        assert_eq!(made, [1, 2, 1], "what was made");
    }

    #[test]
    fn errors_are_not_remembered() {
        let remembered = Remembered::default();
        let failed = remembered.get(1, || Err::<i32, _>(Error::invalid_argument("a", "b", "c")));
        assert!(failed.is_err(), "nothing was made");
        let value = remembered.get(1, || Ok(5));
        assert_eq!(*value.expect("it was made"), 5, "made the second time");
    }
}
