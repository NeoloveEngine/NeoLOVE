//! A cache that forgets what was not used recently.

use std::collections::HashMap;
use std::hash::Hash;

/// Entries live in two generations. Using an entry moves it to the current
/// one; when that is full the previous one is dropped and they swap. Unlike
/// clearing a full cache, this never drops everything still in use, and it
/// needs no bookkeeping per use.
pub(crate) struct GenerationCache<K, V> {
    current: HashMap<K, (V, usize)>,
    previous: HashMap<K, (V, usize)>,
    cost: usize,
    /// Cost one generation may hold.
    limit: usize,
}

impl<K: Eq + Hash, V: Clone> GenerationCache<K, V> {
    /// `limit` bounds the total cost of the entries, counting both
    /// generations.
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            current: HashMap::new(),
            previous: HashMap::new(),
            cost: 0,
            limit: limit / 2,
        }
    }

    pub(crate) fn get(&mut self, key: &K) -> Option<V> {
        if let Some((value, _)) = self.current.get(key) {
            return Some(value.clone());
        }
        let (key, (value, cost)) = self.previous.remove_entry(key)?;
        self.insert(key, value.clone(), cost);
        Some(value)
    }

    pub(crate) fn insert(&mut self, key: K, value: V, cost: usize) {
        if self.cost + cost > self.limit && !self.current.is_empty() {
            self.previous = std::mem::take(&mut self.current);
            self.cost = 0;
        }
        self.cost += cost;
        if let Some((_, replaced)) = self.current.insert(key, (value, cost)) {
            self.cost -= replaced;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_in_use_survive_while_others_come_and_go() {
        let mut cache = GenerationCache::new(20);
        cache.insert("kept", 7, 1);
        for index in 0..200 {
            assert_eq!(cache.get(&"kept"), Some(7), "after {index}");
            cache.insert(
                Box::leak(format!("other {index}").into_boxed_str()),
                index,
                1,
            );
            assert!(cache.current.len() + cache.previous.len() <= 20);
        }
        assert_eq!(cache.get(&"other 0"), None);
        assert_eq!(cache.get(&"other 199"), Some(199));
    }

    #[test]
    fn an_entry_larger_than_the_cache_is_kept_until_the_next_one() {
        let mut cache = GenerationCache::new(10);
        cache.insert(1, "big", 100);
        assert_eq!(cache.get(&1), Some("big"));
        cache.insert(2, "small", 1);
        cache.insert(3, "large", 100);
        assert_eq!(cache.get(&1), None);
        assert_eq!(cache.get(&3), Some("large"));
    }
}
