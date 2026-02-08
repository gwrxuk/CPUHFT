//! Trading risk management and alert systems for institutional trading and tail-risk protection.

use dashmap::DashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;
use tokio::sync::broadcast;
use tracing::warn;

#[derive(Error, Debug)]
pub enum RiskError {
    #[error("position limit exceeded for {0}")]
    PositionLimitExceeded(String),
    #[error("daily loss limit exceeded")]
    DailyLossLimitExceeded,
    #[error("tail risk circuit breaker triggered")]
    TailRiskCircuitBreaker,
    #[error("order size exceeds max")]
    OrderSizeExceeded,
}

/// Risk limits (per symbol or global).
#[derive(Clone, Debug)]
pub struct RiskLimits {
    pub max_position: f64,
    pub max_order_size: f64,
    pub daily_loss_limit: f64,
    pub tail_risk_var_99_pct: Option<f64>,
}

impl Default for RiskLimits {
    fn default() -> Self {
        Self {
            max_position: 1_000_000.0,
            max_order_size: 100_000.0,
            daily_loss_limit: 50_000.0,
            tail_risk_var_99_pct: Some(10_000.0),
        }
    }
}

/// Alert level for risk events.
#[derive(Clone, Copy, Debug)]
pub enum AlertLevel {
    Info,
    Warning,
    Critical,
}

/// Alert event (for audit and tail-risk protection).
#[derive(Clone, Debug)]
pub struct RiskAlert {
    pub level: AlertLevel,
    pub message: String,
    pub symbol: Option<String>,
    pub ts_ns: u64,
}

/// Risk manager: enforces limits and emits alerts.
pub struct RiskManager {
    limits: RiskLimits,
    /// Current position per symbol.
    positions: Arc<DashMap<String, f64>>,
    /// Running PnL (simplified: single counter, currency units).
    daily_pnl: Arc<AtomicI64>,
    /// Circuit breaker: when set, all new orders rejected.
    circuit_breaker: Arc<AtomicBool>,
    /// Alert broadcast.
    alert_tx: broadcast::Sender<RiskAlert>,
}

impl RiskManager {
    pub fn new(limits: RiskLimits, alert_capacity: usize) -> Self {
        let (alert_tx, _) = broadcast::channel(alert_capacity);
        Self {
            limits,
            positions: Arc::new(DashMap::new()),
            daily_pnl: Arc::new(AtomicI64::new(0)),
            circuit_breaker: Arc::new(AtomicBool::new(false)),
            alert_tx,
        }
    }

    pub fn subscribe_alerts(&self) -> broadcast::Receiver<RiskAlert> {
        self.alert_tx.subscribe()
    }

    fn emit_alert(&self, level: AlertLevel, message: String, symbol: Option<String>) {
        let _ = self.alert_tx.send(RiskAlert {
            level,
            message: message.clone(),
            symbol,
            ts_ns: Instant::now().elapsed().as_nanos() as u64,
        });
        match level {
            AlertLevel::Critical => warn!(%message, "risk alert: critical"),
            AlertLevel::Warning => warn!(%message, "risk alert: warning"),
            AlertLevel::Info => {}
        }
    }

    /// Pre-trade check: returns Ok(()) if order is within risk limits.
    pub fn check_order(
        &self,
        symbol: &str,
        side: super::order::Side,
        quantity: f64,
        _price: f64,
    ) -> Result<(), RiskError> {
        if self.circuit_breaker.load(Ordering::Relaxed) {
            self.emit_alert(
                AlertLevel::Critical,
                "tail risk circuit breaker active".into(),
                Some(symbol.into()),
            );
            return Err(RiskError::TailRiskCircuitBreaker);
        }

        if quantity > self.limits.max_order_size {
            self.emit_alert(
                AlertLevel::Warning,
                format!("order size {} exceeds max {}", quantity, self.limits.max_order_size),
                Some(symbol.into()),
            );
            return Err(RiskError::OrderSizeExceeded);
        }

        let current = self.positions.get(symbol).map(|r| *r).unwrap_or(0.0);
        let new_position = match side {
            crate::order::Side::Buy => current + quantity,
            crate::order::Side::Sell => current - quantity,
        };
        if new_position.abs() > self.limits.max_position {
            self.emit_alert(
                AlertLevel::Warning,
                format!("position limit would be exceeded: {}", new_position),
                Some(symbol.into()),
            );
            return Err(RiskError::PositionLimitExceeded(symbol.into()));
        }

        let pnl = self.daily_pnl.load(Ordering::Relaxed);
        if pnl < 0 && (-pnl as f64) >= self.limits.daily_loss_limit {
            self.emit_alert(
                AlertLevel::Critical,
                "daily loss limit exceeded".into(),
                None,
            );
            return Err(RiskError::DailyLossLimitExceeded);
        }

        Ok(())
    }

    /// Update position after fill (call from execution path).
    pub fn update_position(&self, symbol: &str, delta: f64) {
        self.positions
            .entry(symbol.to_string())
            .and_modify(|v| *v += delta)
            .or_insert(delta);
    }

    /// Update daily PnL (signed change in currency units).
    pub fn update_daily_pnl(&self, delta_pnl: i64) {
        self.daily_pnl.fetch_add(delta_pnl, Ordering::Relaxed);
    }

    /// Trigger circuit breaker (tail-risk protection).
    pub fn trigger_circuit_breaker(&self) {
        self.circuit_breaker.store(true, Ordering::Relaxed);
        self.emit_alert(
            AlertLevel::Critical,
            "circuit breaker triggered".into(),
            None,
        );
    }

    pub fn reset_circuit_breaker(&self) {
        self.circuit_breaker.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_check_order_within_limits() {
        let rm = RiskManager::new(RiskLimits::default(), 16);
        rm.check_order("BTC", crate::order::Side::Buy, 100.0, 50_000.0).unwrap();
    }

    #[test]
    fn test_check_order_size_exceeded() {
        let rm = RiskManager::new(RiskLimits::default(), 16);
        let err = rm.check_order("BTC", crate::order::Side::Buy, 200_000.0, 1.0);
        assert!(matches!(err, Err(RiskError::OrderSizeExceeded)));
    }

    #[test]
    fn test_circuit_breaker_rejects_orders() {
        let rm = RiskManager::new(RiskLimits::default(), 16);
        rm.trigger_circuit_breaker();
        let err = rm.check_order("BTC", crate::order::Side::Buy, 1.0, 1.0);
        assert!(matches!(err, Err(RiskError::TailRiskCircuitBreaker)));
    }
}
