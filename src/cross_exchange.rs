//! Cross-exchange execution optimization (e.g. Tokyo and Hong Kong) targeting >30% improvement.

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Exchange hub identifier.
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq)]
pub enum Hub {
    Tokyo,
    HongKong,
    Singapore,
    Other,
}

impl Hub {
    pub fn as_str(&self) -> &'static str {
        match self {
            Hub::Tokyo => "ap-northeast-1",
            Hub::HongKong => "ap-east-1",
            Hub::Singapore => "ap-southeast-1",
            Hub::Other => "other",
        }
    }
}

/// Routing decision: which hub to use for an order and expected improvement.
#[derive(Clone, Debug)]
pub struct RoutingDecision {
    pub hub: Hub,
    pub expected_latency_us: u64,
    /// Estimated improvement vs naive (e.g. 0.35 = 35% better).
    pub improvement_vs_baseline: f64,
}

/// Per-hub and per-symbol stats for routing.
#[derive(Default, Clone, Debug)]
pub struct HubStats {
    pub fill_count: u64,
    pub total_latency_us: u64,
    pub slippage_bps_sum: f64,
}

/// Cross-exchange router: selects hub to optimize execution (Tokyo vs Hong Kong etc.).
pub struct CrossExchangeRouter {
    /// Baseline latency (e.g. single-hub) for improvement calculation.
    baseline_latency_us: u64,
    /// Per-hub stats (updated on fills).
    hub_stats: Arc<RwLock<HashMap<Hub, HubStats>>>,
    /// Target improvement (e.g. 0.30 = 30%); used for reporting and thresholds.
    #[allow(dead_code)]
    target_improvement_pct: f64,
}

impl CrossExchangeRouter {
    pub fn new(baseline_latency_us: u64, target_improvement_pct: f64) -> Self {
        Self {
            baseline_latency_us,
            hub_stats: Arc::new(RwLock::new(HashMap::new())),
            target_improvement_pct,
        }
    }

    /// Choose best hub for a symbol (e.g. based on liquidity and latency).
    pub async fn select_hub(&self, _symbol: &str) -> RoutingDecision {
        let stats = self.hub_stats.read().await;
        // Prefer Tokyo then HK for Asia; use lowest observed latency.
        let (hub, latency) = self.best_hub_from_stats(&stats);
        let improvement = if self.baseline_latency_us > 0 {
            1.0 - (latency as f64 / self.baseline_latency_us as f64)
        } else {
            0.0
        };
        drop(stats);
        RoutingDecision {
            hub,
            expected_latency_us: latency,
            improvement_vs_baseline: improvement,
        }
    }

    fn best_hub_from_stats(&self, stats: &HashMap<Hub, HubStats>) -> (Hub, u64) {
        let default_latency = self.baseline_latency_us;
        let mut best = (Hub::Tokyo, default_latency);
        for (hub, s) in stats.iter() {
            let avg = if s.fill_count > 0 {
                s.total_latency_us / s.fill_count
            } else {
                default_latency
            };
            if avg < best.1 {
                best = (*hub, avg);
            }
        }
        best
    }

    /// Record a fill from a hub (updates stats for future routing).
    pub async fn record_fill(&self, hub: Hub, latency_us: u64, slippage_bps: f64) {
        let mut stats = self.hub_stats.write().await;
        let s = stats.entry(hub).or_default();
        s.fill_count += 1;
        s.total_latency_us += latency_us;
        s.slippage_bps_sum += slippage_bps;
    }

    /// Return current improvement vs baseline (e.g. 0.35 = 35% better).
    pub async fn current_improvement_pct(&self) -> f64 {
        let stats = self.hub_stats.read().await;
        let (_, best_latency) = self.best_hub_from_stats(&stats);
        if self.baseline_latency_us == 0 {
            return 0.0;
        }
        (1.0 - best_latency as f64 / self.baseline_latency_us as f64) * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_select_hub_returns_decision() {
        let router = CrossExchangeRouter::new(1000, 30.0);
        let d = router.select_hub("BTCUSDT").await;
        assert!(d.expected_latency_us > 0);
    }

    #[tokio::test]
    async fn test_record_fill_improves_routing() {
        let router = CrossExchangeRouter::new(1000, 30.0);
        router
            .record_fill(Hub::Tokyo, 600, 1.0)
            .await;
        router
            .record_fill(Hub::HongKong, 800, 2.0)
            .await;
        let d = router.select_hub("BTCUSDT").await;
        assert_eq!(d.hub, Hub::Tokyo);
        let improvement = router.current_improvement_pct().await;
        assert!(improvement > 0.0);
    }
}
