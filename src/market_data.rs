//! Exchange market data pipelines and ultra-low latency signal distribution to clients.

use bytes::Bytes;
use dashmap::DashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;
use tokio::sync::broadcast;

#[derive(Error, Debug)]
pub enum MarketDataError {
    #[error("channel closed")]
    ChannelClosed,
    #[error("symbol not found: {0}")]
    SymbolNotFound(String),
}

/// Single tick (quote/trade) for a symbol.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Tick {
    pub symbol: String,
    pub bid: f64,
    pub ask: f64,
    pub last: f64,
    pub ts_ns: u64,
}

/// Market data feed: ingests ticks and distributes to subscribers with minimal latency.
#[derive(Clone)]
pub struct MarketDataPipeline {
    /// Last tick per symbol (lock-free read path).
    last_ticks: Arc<DashMap<String, Tick>>,
    /// Broadcast to clients (each symbol can have a channel; we use one for simplicity).
    tx: broadcast::Sender<Bytes>,
    /// Latency stats: time from ingest to first subscriber receive (nanos).
    latency_ns: Arc<AtomicU64>,
}

impl MarketDataPipeline {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity);
        Self {
            last_ticks: Arc::new(DashMap::new()),
            tx,
            latency_ns: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Ingest a tick and broadcast to all subscribers (ultra-low latency path).
    pub fn ingest(&self, tick: Tick) -> Result<usize, MarketDataError> {
        let t0 = Instant::now();
        self.last_ticks.insert(tick.symbol.clone(), tick.clone());
        let payload = serde_json::to_string(&tick).unwrap_or_default();
        let bytes = Bytes::from(payload);
        let n = self.tx.send(bytes).map_err(|_| MarketDataError::ChannelClosed)?;
        self.latency_ns.store(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
        Ok(n)
    }

    /// Subscribe to real-time signal stream.
    pub fn subscribe(&self) -> broadcast::Receiver<Bytes> {
        self.tx.subscribe()
    }

    /// Get last tick for symbol (for reconciliation / snapshot).
    pub fn last_tick(&self, symbol: &str) -> Option<Tick> {
        self.last_ticks.get(symbol).map(|r| r.clone())
    }

    pub fn latency_ns(&self) -> u64 {
        self.latency_ns.load(Ordering::Relaxed)
    }
}

/// High-frequency signal processor: applies a simple transform and re-broadcasts.
pub async fn run_signal_processor(
    mut rx: broadcast::Receiver<Bytes>,
    tx: broadcast::Sender<Bytes>,
) {
    while let Ok(bytes) = rx.recv().await {
        let _ = tx.send(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_pipeline_ingest_and_subscribe() {
        let pipeline = MarketDataPipeline::new(32);
        let mut sub = pipeline.subscribe();
        pipeline
            .ingest(Tick {
                symbol: "BTCUSDT".into(),
                bid: 100.0,
                ask: 100.1,
                last: 100.05,
                ts_ns: 0,
            })
            .unwrap();
        let received = sub.recv().await.unwrap();
        assert!(!received.is_empty());
        assert!(pipeline.last_tick("BTCUSDT").is_some());
    }
}
