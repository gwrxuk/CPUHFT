use criterion::{criterion_group, criterion_main, Criterion};
use cpu_hft::{LightningOrderEngine, OrderRequest, OrderType, Side};

fn bench_order_throughput(c: &mut Criterion) {
    let engine = LightningOrderEngine::new(10);
    let req = OrderRequest {
        client_id: "bench".into(),
        symbol: "BTCUSDT".into(),
        side: Side::Buy,
        order_type: OrderType::Market,
        quantity: 1.0,
        max_slippage_bps: Some(10),
    };
    c.bench_function("lightning_place", |b| {
        b.iter(|| {
            let _ = engine.place(req.clone(), 100.0, 100.01);
        })
    });
}

criterion_group!(benches, bench_order_throughput);
criterion_main!(benches);
