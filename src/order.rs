//! Smart order execution, slippage control, and lightning order placement for HFT.

use std::time::Instant;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum OrderError {
    #[error("rejected: {0}")]
    Rejected(String),
    #[error("timeout")]
    Timeout,
    #[error("risk limit exceeded")]
    RiskLimitExceeded,
}

/// Order side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

/// Order type for execution.
#[derive(Clone, Debug)]
pub enum OrderType {
    Market,
    Limit { price: f64 },
}

/// Order request (client → engine).
#[derive(Clone, Debug)]
pub struct OrderRequest {
    pub client_id: String,
    pub symbol: String,
    pub side: Side,
    pub order_type: OrderType,
    pub quantity: f64,
    pub max_slippage_bps: Option<u32>,
}

/// Fill (execution) report.
#[derive(Clone, Debug)]
pub struct Fill {
    pub order_id: u64,
    pub symbol: String,
    pub side: Side,
    pub quantity: f64,
    pub price: f64,
    pub slippage_bps: f64,
    pub ts_ns: u64,
}

/// Slippage calculator: reference price vs execution price in bps.
#[inline(always)]
pub fn slippage_bps(reference_price: f64, execution_price: f64, side: Side) -> f64 {
    let bps = ((execution_price - reference_price) / reference_price) * 10_000.0;
    match side {
        Side::Buy => bps,   // positive = worse (paid more)
        Side::Sell => -bps, // positive = worse (received less)
    }
}

/// Lightning order placement engine: minimal latency from request to fill decision.
pub struct LightningOrderEngine {
    next_id: std::sync::atomic::AtomicU64,
    max_slippage_bps_default: u32,
}

impl LightningOrderEngine {
    pub fn new(max_slippage_bps_default: u32) -> Self {
        Self {
            next_id: std::sync::atomic::AtomicU64::new(0),
            max_slippage_bps_default,
        }
    }

    /// Submit order and return fill (or reject) with minimal latency.
    pub fn place(
        &self,
        req: OrderRequest,
        reference_price: f64,
        execution_price: f64,
    ) -> Result<Fill, OrderError> {
        let order_id = self
            .next_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let max_bps = req.max_slippage_bps.unwrap_or(self.max_slippage_bps_default) as f64;
        let bps = slippage_bps(reference_price, execution_price, req.side).abs();
        if bps > max_bps {
            return Err(OrderError::Rejected(format!(
                "slippage {} bps exceeds max {} bps",
                bps, max_bps
            )));
        }
        let slippage_bps_actual = slippage_bps(reference_price, execution_price, req.side);
        Ok(Fill {
            order_id,
            symbol: req.symbol,
            side: req.side,
            quantity: req.quantity,
            price: execution_price,
            slippage_bps: slippage_bps_actual,
            ts_ns: Instant::now().elapsed().as_nanos() as u64,
        })
    }
}

/// Async order placement with optional timeout (for integration with risk checks).
pub async fn place_order_with_timeout<F, T>(
    place: F,
    timeout_ms: u64,
) -> Result<T, OrderError>
where
    F: std::future::Future<Output = Result<T, OrderError>>,
{
    match tokio::time::timeout(
        std::time::Duration::from_millis(timeout_ms),
        place,
    )
    .await
    {
        Ok(Ok(t)) => Ok(t),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(OrderError::Timeout),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slippage_bps_buy() {
        // 0.5% = 50 bps worse for buy (paid more)
        let bps = slippage_bps(100.0, 100.5, Side::Buy);
        assert!((bps - 50.0).abs() < 0.01);
    }

    #[test]
    fn test_lightning_place_accepts_within_slippage() {
        let engine = LightningOrderEngine::new(10);
        let fill = engine
            .place(
                OrderRequest {
                    client_id: "C1".into(),
                    symbol: "BTCUSDT".into(),
                    side: Side::Buy,
                    order_type: OrderType::Market,
                    quantity: 1.0,
                    max_slippage_bps: Some(10),
                },
                100.0,
                100.05,
            )
            .unwrap();
        assert_eq!(fill.symbol, "BTCUSDT");
        assert!(fill.slippage_bps.abs() <= 10.0);
    }

    #[test]
    fn test_lightning_place_rejects_excess_slippage() {
        let engine = LightningOrderEngine::new(5);
        let err = engine.place(
            OrderRequest {
                client_id: "C1".into(),
                symbol: "BTCUSDT".into(),
                side: Side::Buy,
                order_type: OrderType::Market,
                quantity: 1.0,
                max_slippage_bps: Some(5),
            },
            100.0,
            100.1,
        );
        assert!(matches!(err, Err(OrderError::Rejected(_))));
    }
}
