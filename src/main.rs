//! CPU-HFT binary: runs market data pipeline, order engine, risk, AWS node selection,
//! cross-exchange routing, and storage with tracing.

use cpu_hft::{
    AwsNodeSelector, CrossExchangeRouter, HighConcurrencyStore, LightningOrderEngine,
    MarketDataPipeline, OrderRequest, OrderType, RiskLimits, RiskManager, TcpTuning, Tick,
};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("cpu_hft=info".parse()?))
        .init();

    // 1) TCP tuning demo (no server in this example; just show config)
    let tuning = TcpTuning::default();
    tracing::info!(nodelay = tuning.nodelay, "TCP tuning configured");

    // 2) Market data pipeline + ingest + subscribe
    let pipeline = MarketDataPipeline::new(256);
    let mut sub = pipeline.subscribe();
    pipeline.ingest(Tick {
        symbol: "BTCUSDT".into(),
        bid: 97_000.0,
        ask: 97_001.0,
        last: 97_000.5,
        ts_ns: 0,
    })?;
    let _tick_bytes = sub.recv().await?;
    tracing::info!("Market data pipeline OK");

    // 3) Lightning order engine + risk manager
    let risk = RiskManager::new(RiskLimits::default(), 64);
    let engine = LightningOrderEngine::new(10);
    risk.check_order("BTCUSDT", cpu_hft::order::Side::Buy, 1.0, 97_000.0)?;
    let fill = engine.place(
        OrderRequest {
            client_id: "demo".into(),
            symbol: "BTCUSDT".into(),
            side: cpu_hft::order::Side::Buy,
            order_type: OrderType::Market,
            quantity: 1.0,
            max_slippage_bps: Some(10),
        },
        97_000.0,
        97_000.2,
    )?;
    tracing::info!(order_id = fill.order_id, "Order filled");

    // 4) AWS node selection (lowest latency)
    let selector = AwsNodeSelector::default_hft_regions();
    let best = selector.select_lowest_latency_region().await?;
    tracing::info!(region = %best.region, latency_us = best.latency_us, "AWS best region");

    // 5) Cross-exchange router (Tokyo / Hong Kong)
    let router = CrossExchangeRouter::new(1000, 30.0);
    let decision = router.select_hub("BTCUSDT").await;
    tracing::info!(
        hub = ?decision.hub,
        improvement = decision.improvement_vs_baseline,
        "Cross-exchange routing"
    );
    router.record_fill(decision.hub, 650, 1.5).await;
    let improvement_pct = router.current_improvement_pct().await;
    tracing::info!(improvement_pct, "Cross-exchange improvement");

    // 6) High-concurrency storage (NVMe-style)
    let store = HighConcurrencyStore::new();
    store.write("tick:BTCUSDT:0", bytes::Bytes::from("97_000.5"));
    let _ = store.read("tick:BTCUSDT:0");
    tracing::info!(
        reads = store.read_count(),
        writes = store.write_count(),
        "Storage OK"
    );

    println!("CPU-HFT: TCP tuning, market data, orders, risk, AWS selection, cross-exchange, storage — OK");
    Ok(())
}
