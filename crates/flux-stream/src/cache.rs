use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use bytes::Bytes;

/// 256 KiB fixed memory chunk size (zero disk writes).
pub const CHUNK_SIZE: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    session_id: String,
    chunk_index: u64,
}

pub struct ChunkCache {
    max_chunks: usize,
    inner: Mutex<CacheInner>,
}

struct CacheInner {
    map: HashMap<CacheKey, Bytes>,
    order: VecDeque<CacheKey>,
}

impl ChunkCache {
    pub fn new(max_chunks: usize) -> Self {
        Self {
            max_chunks: max_chunks.max(1),
            inner: Mutex::new(CacheInner {
                map: HashMap::new(),
                order: VecDeque::new(),
            }),
        }
    }

    pub fn get(&self, session_id: &str, chunk_index: u64) -> Option<Bytes> {
        let key = CacheKey {
            session_id: session_id.to_string(),
            chunk_index,
        };
        let guard = self.inner.lock().ok()?;
        guard.map.get(&key).cloned()
    }

    pub fn put(&self, session_id: &str, chunk_index: u64, data: Bytes) {
        let key = CacheKey {
            session_id: session_id.to_string(),
            chunk_index,
        };
        if let Ok(mut guard) = self.inner.lock() {
            if guard.map.contains_key(&key) {
                guard.map.insert(key, data);
                return;
            }
            while guard.order.len() >= self.max_chunks {
                if let Some(evicted) = guard.order.pop_front() {
                    guard.map.remove(&evicted);
                }
            }
            guard.order.push_back(key.clone());
            guard.map.insert(key, data);
        }
    }

    pub fn evict_session(&self, session_id: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.order.retain(|k| k.session_id != session_id);
            guard.map.retain(|k, _| k.session_id != session_id);
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|g| g.map.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_evicts_oldest_chunks_when_full() {
        let cache = ChunkCache::new(2);
        cache.put("s1", 0, Bytes::from_static(b"aaa"));
        cache.put("s1", 1, Bytes::from_static(b"bbb"));
        cache.put("s1", 2, Bytes::from_static(b"ccc"));

        assert!(cache.get("s1", 0).is_none());
        assert_eq!(cache.get("s1", 1), Some(Bytes::from_static(b"bbb")));
        assert_eq!(cache.get("s1", 2), Some(Bytes::from_static(b"ccc")));
    }
}
