//! The producer write path must not allocate. This file is its own test binary so the counting
//! global allocator sees nothing but this test.

use std::alloc::System;

use sietch_sense::audio_ring;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

#[test]
fn producer_write_path_allocates_nothing() {
    let (mut producer, mut consumer, _control) = audio_ring(1_024).unwrap();
    let block = [0.25_f32; 256];
    let mut sink = [0.0_f32; 256];

    let region = Region::new(GLOBAL);
    for _ in 0..64 {
        // Five writes into a 1024-sample ring: both the accepted and the overrun path.
        for _ in 0..5 {
            producer.write(&block);
        }
        assert!(consumer.read_available(&mut sink) > 0);
    }
    let stats = region.change();

    assert_eq!(stats.allocations, 0, "write path allocated");
    assert_eq!(stats.reallocations, 0);
    assert!(producer.counters().overruns > 0);
}
