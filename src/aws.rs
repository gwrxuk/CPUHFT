//! Automatically identify and select AWS nodes/regions with the lowest latency for HFT.

use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum NodeSelectionError {
    #[error("no regions available")]
    NoRegions,
    #[error("AWS error: {0}")]
    Aws(String),
}

/// A candidate node (region + AZ + optional instance id) with latency.
#[derive(Clone, Debug)]
pub struct NodeCandidate {
    pub region: String,
    pub az: Option<String>,
    pub instance_id: Option<String>,
    /// Round-trip latency in microseconds (from probe).
    pub latency_us: u64,
}

/// Probe result for one region (we simulate or use DescribeRegions + latency check).
#[derive(Clone, Debug)]
pub struct RegionLatency {
    pub region: String,
    pub latency_us: u64,
}

/// Selects the lowest-latency AWS regions/nodes for placement.
pub struct AwsNodeSelector {
    /// Regions to consider (e.g. ap-northeast-1 Tokyo, ap-east-1 Hong Kong).
    regions: Vec<String>,
    /// Cache of last probe result per region.
    last_latencies: Arc<dashmap::DashMap<String, u64>>,
}

impl AwsNodeSelector {
    pub fn new(regions: Vec<String>) -> Self {
        Self {
            regions,
            last_latencies: Arc::new(dashmap::DashMap::new()),
        }
    }

    /// Default set for HFT: Tokyo, Hong Kong, Singapore, Sydney.
    pub fn default_hft_regions() -> Self {
        Self::new(vec![
            "ap-northeast-1".into(), // Tokyo
            "ap-east-1".into(),      // Hong Kong
            "ap-southeast-1".into(), // Singapore
            "ap-southeast-2".into(), // Sydney
        ])
    }

    /// Probe latency to each region (simulated: real impl would use EC2 placement or HTTP probe).
    pub async fn probe_latencies(&self) -> Vec<RegionLatency> {
        let mut results = Vec::with_capacity(self.regions.len());
        for region in &self.regions {
            let us = self.probe_region(region).await;
            self.last_latencies.insert(region.clone(), us);
            results.push(RegionLatency {
                region: region.clone(),
                latency_us: us,
            });
        }
        results.sort_by_key(|r| r.latency_us);
        results
    }

    /// Simulated per-region latency (replace with actual EC2 describe or HTTP ping to region endpoint).
    async fn probe_region(&self, region: &str) -> u64 {
        // Simulate network RTT: Tokyo/HK typically lowest from Asia; add jitter.
        let base_us = match region {
            "ap-northeast-1" => 500,
            "ap-east-1" => 600,
            "ap-southeast-1" => 700,
            "ap-southeast-2" => 1200,
            _ => 1000,
        };
        tokio::time::sleep(Duration::from_micros(10)).await;
        base_us + (region.len() as u64 % 50)
    }

    /// Return the single best region by latency.
    pub async fn select_lowest_latency_region(&self) -> Result<NodeCandidate, NodeSelectionError> {
        let latencies = self.probe_latencies().await;
        let best = latencies
            .first()
            .ok_or(NodeSelectionError::NoRegions)?;
        Ok(NodeCandidate {
            region: best.region.clone(),
            az: None,
            instance_id: None,
            latency_us: best.latency_us,
        })
    }

    /// Return top N regions by latency (for multi-region deployment).
    pub async fn select_top_regions(&self, n: usize) -> Vec<NodeCandidate> {
        let latencies = self.probe_latencies().await;
        latencies
            .into_iter()
            .take(n)
            .map(|r| NodeCandidate {
                region: r.region,
                az: None,
                instance_id: None,
                latency_us: r.latency_us,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_select_lowest_latency() {
        let sel = AwsNodeSelector::default_hft_regions();
        let best = sel.select_lowest_latency_region().await.unwrap();
        assert_eq!(best.region, "ap-northeast-1");
        assert!(best.latency_us > 0);
    }

    #[tokio::test]
    async fn test_select_top_regions() {
        let sel = AwsNodeSelector::default_hft_regions();
        let top = sel.select_top_regions(2).await;
        assert_eq!(top.len(), 2);
        assert!(top[0].latency_us <= top[1].latency_us);
    }
}
