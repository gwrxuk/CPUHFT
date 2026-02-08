//! CPU-HFT: TCP tuning, order execution, market data, risk, AWS node selection,
//! cross-exchange routing, and high-concurrency storage for HFT infrastructure.

pub mod aws;
pub mod cross_exchange;
pub mod market_data;
pub mod order;
pub mod risk;
pub mod storage;
pub mod tcp;

pub use aws::{AwsNodeSelector, NodeCandidate, NodeSelectionError, RegionLatency};
pub use cross_exchange::{CrossExchangeRouter, Hub, RoutingDecision};
pub use market_data::{MarketDataPipeline, MarketDataError, Tick};
pub use order::{
    Fill, LightningOrderEngine, OrderError, OrderRequest, OrderType, Side, slippage_bps,
};
pub use risk::{RiskAlert, RiskLimits, RiskManager, RiskError};
pub use storage::{BatchWriter, HighConcurrencyStore, StorageError};
pub use tcp::{connect_tuned, tune_stream, TcpTuning};
