//! Integration tests: pipeline + order + risk + AWS + cross-exchange + storage.

use cpu_hft::{
    AwsNodeSelector, CrossExchangeRouter, HighConcurrencyStore, LightningOrderEngine,
    MarketDataPipeline, OrderRequest, OrderType, RiskLimits, RiskManager, Side, Tick,
};
use tokio;

#[tokio::test]
async fn integration_market_data_then_order_then_risk() {
    let pipeline = MarketDataPipeline::new(64);
    let _sub = pipeline.subscribe(); // must have at least one receiver for ingest to succeed
    let risk = RiskManager::new(RiskLimits::default(), 32);
    let engine = LightningOrderEngine::new(10);

    pipeline.ingest(Tick {
        symbol: "ETHUSDT".into(),
        bid: 3000.0,
        ask: 3000.1,
        last: 3000.05,
        ts_ns: 0,
    }).unwrap();
    let tick = pipeline.last_tick("ETHUSDT").unwrap();
    assert!((tick.ask - tick.bid).abs() < 1.0);

    risk.check_order("ETHUSDT", Side::Buy, 0.5, tick.last).unwrap();
    let fill = engine.place(
        OrderRequest {
            client_id: "test".into(),
            symbol: "ETHUSDT".into(),
            side: Side::Buy,
            order_type: OrderType::Market,
            quantity: 0.5,
            max_slippage_bps: Some(5),
        },
        tick.last,
        tick.last + 0.05,
    ).unwrap();
    assert_eq!(fill.symbol, "ETHUSDT");
    risk.update_position("ETHUSDT", 0.5);
}

#[tokio::test]
async fn integration_aws_then_cross_exchange_then_storage() {
    let selector = AwsNodeSelector::default_hft_regions();
    let best = selector.select_lowest_latency_region().await.unwrap();
    assert!(!best.region.is_empty());
    assert!(best.latency_us > 0);

    let router = CrossExchangeRouter::new(1500, 30.0);
    let d = router.select_hub("BTCUSDT").await;
    router.record_fill(d.hub, 700, 2.0).await;
    let improvement = router.current_improvement_pct().await;
    assert!(improvement >= 0.0);

    let store = HighConcurrencyStore::new();
    store.write("fill:1", bytes::Bytes::from("700"));
    let v = store.read("fill:1").unwrap();
    assert_eq!(v.as_ref(), b"700");
}
