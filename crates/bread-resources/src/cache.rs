//! Resource cache: avoids re-decoding parsed resources on repeated loads.
//!
//! Resources (block tables, atlases, texture sets, flipbooks, lighting) are
//! parsed from JSON/text at load time. Without a cache, every load re-reads
//! and re-parses the source files. The cache stores parsed results keyed by
//! source path so that subsequent loads return the cached value.
//!
//! The cache is `Send + Sync` so it can be shared across threads. Interior
//! mutability is via `RwLock`.

use std::any::Any;
use std::collections::HashMap;
use std::sync::RwLock;

/// Cache of parsed resource data, keyed by source path.
#[derive(Default)]
pub struct ResourceCache {
    store: RwLock<HashMap<String, Box<dyn Any + Send + Sync>>>,
}

impl ResourceCache {
    /// Create an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Get a cached value by key and type.
    ///
    /// Returns `None` if the key is absent or the stored value is not of type
    /// `T`.
    pub fn get<T: Any + Clone + Send + Sync>(&self, key: &str) -> Option<T> {
        self.store
            .read()
            .unwrap()
            .get(key)
            .and_then(|v| v.downcast_ref::<T>())
            .cloned()
    }

    /// Insert a value into the cache, replacing any existing value for the key.
    pub fn insert<T: Any + Clone + Send + Sync>(&self, key: &str, value: T) {
        self.store
            .write()
            .unwrap()
            .insert(key.to_string(), Box::new(value));
    }

    /// Get a cached value, or compute and insert it if absent.
    ///
    /// `f` is only called when the key is absent. The computed value is
    /// cloned for storage (so `T: Clone`) and returned.
    pub fn get_or_insert<T: Any + Clone + Send + Sync, F: FnOnce() -> T>(
        &self,
        key: &str,
        f: F,
    ) -> T {
        if let Some(v) = self.get::<T>(key) {
            return v;
        }
        let v = f();
        self.insert(key, v.clone());
        v
    }

    /// Remove a key from the cache.
    pub fn remove(&self, key: &str) {
        self.store.write().unwrap().remove(key);
    }

    /// Clear the entire cache.
    pub fn clear(&self) {
        self.store.write().unwrap().clear();
    }

    /// Number of cached entries.
    pub fn len(&self) -> usize {
        self.store.read().unwrap().len()
    }

    /// Whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.store.read().unwrap().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct FakeResource {
        id: u32,
        name: String,
    }

    #[test]
    fn cache_get_and_insert() {
        let cache = ResourceCache::new();
        assert!(cache.is_empty());
        assert_eq!(cache.len(), 0);

        cache.insert(
            "a",
            FakeResource {
                id: 1,
                name: "one".into(),
            },
        );
        assert_eq!(cache.len(), 1);
        assert!(!cache.is_empty());

        let got = cache.get::<FakeResource>("a").unwrap();
        assert_eq!(
            got,
            FakeResource {
                id: 1,
                name: "one".into()
            }
        );

        // Wrong type returns None
        assert_eq!(cache.get::<String>("a"), None);

        // Missing key returns None
        assert_eq!(cache.get::<FakeResource>("b"), None);
    }

    #[test]
    fn cache_get_or_insert_computes_once() {
        let cache = ResourceCache::new();
        let calls = std::cell::Cell::new(0u32);

        let v1 = cache.get_or_insert("compute", || {
            calls.set(calls.get() + 1);
            FakeResource {
                id: 42,
                name: "computed".into(),
            }
        });
        let v2 = cache.get_or_insert("compute", || {
            calls.set(calls.get() + 1);
            FakeResource {
                id: 99,
                name: "should-not-appear".into(),
            }
        });

        assert_eq!(calls.get(), 1, "factory should only be called once");
        assert_eq!(v1, v2);
        assert_eq!(v1.id, 42);
    }

    #[test]
    fn cache_remove_and_clear() {
        let cache = ResourceCache::new();
        cache.insert("a", 1u32);
        cache.insert("b", 2u32);
        assert_eq!(cache.len(), 2);

        cache.remove("a");
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get::<u32>("a"), None);
        assert_eq!(cache.get::<u32>("b"), Some(2));

        cache.clear();
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.get::<u32>("b"), None);
    }
}
