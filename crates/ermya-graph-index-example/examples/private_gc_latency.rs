//! Measure private delete commits. Run in release mode with `memory` or `disk <directory>`.

mod private_gc_fixture;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use ermya_graph::{FsyncCause, Graph, GraphConfig};
use private_gc_fixture::{ROUNDS, seed};

const KEY_COUNTS: [u64; 3] = [1_000, 10_000, 100_000];
const DELETES: u64 = 256;

#[derive(Default)]
struct Measurements {
    commits: Vec<Duration>,
    wal_syncs: Vec<Duration>,
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let disk_dir = match args.as_slice() {
        [mode] if mode == "memory" => None,
        [mode, path] if mode == "disk" => Some(Path::new(path)),
        _ => {
            eprintln!("Usage: private_gc_latency memory | disk <directory>");
            std::process::exit(2);
        }
    };

    let mut measurements: [Measurements; KEY_COUNTS.len()] = Default::default();
    for round in 0..ROUNDS {
        for offset in 0..KEY_COUNTS.len() {
            let index = (round + offset) % KEY_COUNTS.len();
            measure_round(KEY_COUNTS[index], disk_dir, &mut measurements[index]);
        }
    }
    for (count, samples) in KEY_COUNTS.into_iter().zip(&mut measurements) {
        let (p50, p95) = percentiles(&mut samples.commits);
        print!(
            "{count} keys: {} commits, p50={p50:.2} us, p95={p95:.2} us",
            samples.commits.len()
        );
        if !samples.wal_syncs.is_empty() {
            let (sync_p50, sync_p95) = percentiles(&mut samples.wal_syncs);
            print!("; WAL p50={sync_p50:.2} us, p95={sync_p95:.2} us");
        }
        println!();
    }
}

fn measure_round(key_count: u64, disk_dir: Option<&Path>, samples: &mut Measurements) {
    let dir = disk_dir.map(|parent| {
        tempfile::Builder::new()
            .prefix("issue27-")
            .tempdir_in(parent)
            .expect("create a benchmark database under the selected directory")
    });
    let wal_sync_ns = Arc::new(AtomicU64::new(0));
    let mut graph = if let Some(dir) = &dir {
        let sync_ns = Arc::clone(&wal_sync_ns);
        Graph::open_with_wal_observer(
            dir.path(),
            &GraphConfig::default(),
            Box::new(move |cause, elapsed| {
                if cause == FsyncCause::Individual {
                    sync_ns.store(elapsed.as_nanos().try_into().unwrap(), Relaxed);
                }
            }),
        )
        .unwrap()
    } else {
        Graph::new()
    };
    let owner = seed(&mut graph, key_count);
    if dir.is_some() {
        graph.flush().unwrap();
    }
    for index in 0..DELETES {
        let key = (index * key_count / DELETES).to_be_bytes();
        let txn = graph.begin_txn().unwrap();
        graph.private_delete_in_txn(txn, &owner, &key).unwrap();
        if dir.is_some() {
            wal_sync_ns.store(0, Relaxed);
        }

        let start = Instant::now();
        graph.commit_txn(txn).unwrap();
        samples.commits.push(start.elapsed());

        if dir.is_some() {
            let elapsed = wal_sync_ns.load(Relaxed);
            assert_ne!(elapsed, 0, "missing individual WAL sync");
            samples.wal_syncs.push(Duration::from_nanos(elapsed));
        }
        assert_eq!(graph.private_get(&owner, &key).unwrap(), None);
    }
}

fn percentiles(samples: &mut [Duration]) -> (f64, f64) {
    samples.sort_unstable();
    let p50 = samples[(samples.len() - 1) / 2];
    let p95 = samples[(samples.len() * 95).div_ceil(100) - 1];
    (
        p50.as_secs_f64() * 1_000_000.0,
        p95.as_secs_f64() * 1_000_000.0,
    )
}
