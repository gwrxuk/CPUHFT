//! High-concurrency random read/write storage (NVMe-style) for AI and quantitative research.

use bytes::Bytes;
use dashmap::DashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::RwLock;

#[derive(Error, Debug)]
pub enum StorageError {
    #[error("key not found: {0}")]
    NotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// High-concurrency key-value store: optimized for random read/write (like NVMe block I/O).
#[derive(Clone)]
pub struct HighConcurrencyStore {
    data: Arc<DashMap<String, Bytes>>,
    write_count: Arc<AtomicU64>,
    read_count: Arc<AtomicU64>,
}

impl HighConcurrencyStore {
    pub fn new() -> Self {
        Self {
            data: Arc::new(DashMap::new()),
            write_count: Arc::new(AtomicU64::new(0)),
            read_count: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Random write (concurrent, low latency).
    #[inline]
    pub fn write(&self, key: &str, value: Bytes) {
        self.data.insert(key.to_string(), value);
        self.write_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Random read (lock-free for hot path).
    #[inline]
    pub fn read(&self, key: &str) -> Option<Bytes> {
        let out = self.data.get(key).map(|v| v.clone());
        if out.is_some() {
            self.read_count.fetch_add(1, Ordering::Relaxed);
        }
        out
    }

    pub fn write_count(&self) -> u64 {
        self.write_count.load(Ordering::Relaxed)
    }

    pub fn read_count(&self) -> u64 {
        self.read_count.load(Ordering::Relaxed)
    }
}

impl Default for HighConcurrencyStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Batch writer for high-throughput sequential-like writes (batching to reduce syscalls).
pub struct BatchWriter {
    buffer: Arc<RwLock<Vec<(String, Bytes)>>>,
    flush_threshold: usize,
    store: HighConcurrencyStore,
}

impl BatchWriter {
    pub fn new(store: HighConcurrencyStore, flush_threshold: usize) -> Self {
        Self {
            buffer: Arc::new(RwLock::new(Vec::new())),
            flush_threshold,
            store,
        }
    }

    pub async fn write(&self, key: String, value: Bytes) {
        let mut buf = self.buffer.write().await;
        buf.push((key, value));
        if buf.len() >= self.flush_threshold {
            self.flush_locked(&mut buf).await;
        }
    }

    async fn flush_locked(&self, buf: &mut Vec<(String, Bytes)>) {
        for (k, v) in buf.drain(..) {
            self.store.write(&k, v);
        }
    }

    pub async fn flush(&self) {
        let mut buf = self.buffer.write().await;
        self.flush_locked(&mut buf).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_write_read() {
        let store = HighConcurrencyStore::new();
        store.write("k1", Bytes::from("v1"));
        assert_eq!(store.read("k1").unwrap().as_ref(), b"v1");
        assert!(store.read("missing").is_none());
        assert_eq!(store.write_count(), 1);
        assert_eq!(store.read_count(), 1);
    }

    #[tokio::test]
    async fn test_batch_writer_flush() {
        let store = HighConcurrencyStore::new();
        let batch = BatchWriter::new(store.clone(), 2);
        batch.write("a".into(), Bytes::from("1")).await;
        batch.write("b".into(), Bytes::from("2")).await;
        batch.flush().await;
        assert_eq!(store.read("a").unwrap().as_ref(), b"1");
        assert_eq!(store.read("b").unwrap().as_ref(), b"2");
        assert_eq!(store.write_count(), 2);
    }
}
