//! Measure the heap retained while an older snapshot pins a batch of private deletes.

mod private_gc_fixture;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use ermya_graph::Graph;
use private_gc_fixture::{ROUNDS, seed};

const KEY_COUNT: u64 = 100_000;
const DELETES: u64 = 25_000;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

struct CountingSystem;

// SAFETY: every allocation operation delegates to the same System allocator,
// forwarding its arguments and result unchanged. Accounting cannot unwind.
unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller supplies the layout required by GlobalAlloc.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Relaxed);
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller supplies the layout required by GlobalAlloc.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller supplies a live allocation and its original layout.
        unsafe { System.dealloc(ptr, layout) };
        LIVE_BYTES.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller supplies a valid allocation, layout, and new size.
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            if new_size >= layout.size() {
                LIVE_BYTES.fetch_add(new_size - layout.size(), Relaxed);
            } else {
                LIVE_BYTES.fetch_sub(layout.size() - new_size, Relaxed);
            }
        }
        new_ptr
    }
}

#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;

fn main() {
    let mut retained_heap = [0; ROUNDS];
    let mut deletion_commits = [Duration::ZERO; ROUNDS];
    let mut release_commits = [Duration::ZERO; ROUNDS];
    for round in 0..ROUNDS {
        (
            retained_heap[round],
            deletion_commits[round],
            release_commits[round],
        ) = measure_round();
    }
    println!(
        "{KEY_COUNT} keys, {DELETES} deletes, {ROUNDS} rounds: retained heap delta={} B; delete commit p50={:.2} us; snapshot release commit p50={:.2} us",
        median(&mut retained_heap),
        median(&mut deletion_commits).as_secs_f64() * 1_000_000.0,
        median(&mut release_commits).as_secs_f64() * 1_000_000.0
    );
}

fn measure_round() -> (i64, Duration, Duration) {
    let mut graph = Graph::new();
    let owner = seed(&mut graph, KEY_COUNT);
    let reader = graph.begin_txn().unwrap();
    let before = i64::try_from(LIVE_BYTES.load(Relaxed)).unwrap();
    let writer = graph.begin_txn().unwrap();
    for index in 0..DELETES {
        let key = (index * KEY_COUNT / DELETES).to_be_bytes();
        graph.private_delete_in_txn(writer, &owner, &key).unwrap();
    }

    let start = Instant::now();
    graph.commit_txn(writer).unwrap();
    let deletion_commit = start.elapsed();
    let retained_heap = i64::try_from(LIVE_BYTES.load(Relaxed)).unwrap() - before;
    let first_key = 0_u64.to_be_bytes();
    assert_eq!(
        graph
            .private_get_in_txn(reader, &owner, &first_key)
            .unwrap(),
        Some(b"value".to_vec())
    );
    assert_eq!(graph.private_get(&owner, &first_key).unwrap(), None);

    let start = Instant::now();
    graph.commit_txn(reader).unwrap();
    let release_commit = start.elapsed();
    assert_eq!(graph.private_get(&owner, &first_key).unwrap(), None);
    (retained_heap, deletion_commit, release_commit)
}

fn median<T: Copy + Ord>(samples: &mut [T; ROUNDS]) -> T {
    samples.sort_unstable();
    samples[ROUNDS / 2]
}
