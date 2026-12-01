//! Criterion port of the `SpeedTest` performance driver of testbed/testcms2.c (unit `bench-speed`).
//!
//! Each of the 27 rows of the C driver is one benchmark. The transform is built once outside the timed loop, and
//! the timed loop is the in-place transform of the whole buffer (C: `cmsDoTransform(x, In, In, n)`). Throughput
//! is reported in elements (pixels) per second, the C `MPixel/sec` figure.
//!
//! Run with `cargo bench -p lcms-std --bench speed`. Quick check that every row runs once:
//! `cargo bench -p lcms-std --bench speed -- --test`.
//!
//! Rows that need black-point detection are skipped while `workloads::BPC_DETECT_AVAILABLE` is false
//! (`STUB(bp-detect)`).
#[path = "support/workloads.rs"]
mod workloads;

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
use lcms_core::context::Context;
use std::hint::black_box;
use std::time::Duration;

fn speed_tests(c: &mut Criterion) {
    let ctx = Context::new();
    let mut group = c.benchmark_group("speedtest");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(5));
    group.warm_up_time(Duration::from_millis(500));

    for sc in workloads::scenarios() {
        let in_bytes = workloads::profile_bytes(&ctx, sc.input).expect("input profile");
        let out_bytes = workloads::profile_bytes(&ctx, sc.output).expect("output profile");
        if !workloads::BPC_DETECT_AVAILABLE && workloads::bpc_forced(sc.intent, &in_bytes, &out_bytes) {
            eprintln!("skipped \"{}\": needs black-point detection (STUB(bp-detect))", sc.title);
            continue;
        }
        let xform = workloads::build_transform(&ctx, &sc, &in_bytes, &out_bytes).expect("transform");
        let step = workloads::bench_step(sc.depth);
        let mut buf = workloads::fill_input(sc.depth, step);
        let pixels = workloads::pixel_count(step);

        group.throughput(Throughput::Elements(pixels as u64));
        group.bench_function(sc.title, |b| {
            b.iter(|| {
                xform.apply_in_place(&mut buf, pixels);
                black_box(&buf);
            })
        });
    }
    group.finish();
}

criterion_group!(benches, speed_tests);
criterion_main!(benches);
