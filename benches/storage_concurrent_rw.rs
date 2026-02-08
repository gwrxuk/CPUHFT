use criterion::{criterion_group, criterion_main, Criterion};
use cpu_hft::HighConcurrencyStore;
use bytes::Bytes;

fn bench_storage_concurrent_rw(c: &mut Criterion) {
    let store = HighConcurrencyStore::new();
    c.bench_function("write_then_read", |b| {
        b.iter(|| {
            store.write("key", Bytes::from("value"));
            let _ = store.read("key");
        })
    });
}

criterion_group!(benches, bench_storage_concurrent_rw);
criterion_main!(benches);
