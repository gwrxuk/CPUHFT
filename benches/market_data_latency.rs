use criterion::{criterion_group, criterion_main, Criterion};
use cpu_hft::{MarketDataPipeline, Tick};

fn bench_market_data_latency(c: &mut Criterion) {
    let pipeline = MarketDataPipeline::new(256);
    let tick = Tick {
        symbol: "BTCUSDT".into(),
        bid: 100.0,
        ask: 100.1,
        last: 100.05,
        ts_ns: 0,
    };
    c.bench_function("ingest_tick", |b| {
        b.iter(|| {
            let _ = pipeline.ingest(tick.clone());
        })
    });
}

criterion_group!(benches, bench_market_data_latency);
criterion_main!(benches);
