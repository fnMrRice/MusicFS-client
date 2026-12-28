use super::{track, PlaybackMode, PlayerSnapshot, QueueOrder};
use crate::Player;
use std::collections::HashSet;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

// 模拟把队列前半段设为「下一首播放」，随后完成本轮随机播放。
// 只测顺序计算，排除解码线程、文件系统和媒体设备的影响。
fn run_round(state: &mut PlayerSnapshot, switch_mode: bool) -> Duration {
    let len = state.queue.len();
    let priority = 1..len / 2;
    let positions: Vec<_> = (0..len).collect();
    let mut played = Vec::with_capacity(len - 1);
    let mut order = QueueOrder::default();
    state.index = Some(0);
    let start = Instant::now();
    if !switch_mode {
        order.reset_shuffle(state);
    }
    order.move_next(&positions, priority.clone());
    if switch_mode {
        order.reset_shuffle(state);
    }
    for _ in 1..len {
        let index = order.next(state, true).unwrap();
        state.index = Some(index);
        played.push(index);
    }
    let elapsed = start.elapsed();
    assert!(played.iter().copied().take(priority.len()).eq(priority));
    played.sort_unstable();
    assert!(played.into_iter().eq(1..len));
    elapsed
}

fn state(len: usize) -> PlayerSnapshot {
    PlayerSnapshot {
        queue: Arc::new((0..len).map(|i| track(&i.to_string())).collect()),
        playback_mode: PlaybackMode::Shuffle,
        ..Default::default()
    }
}

#[test]
fn priority_survives_switching_to_shuffle_without_replaying() {
    let mut queue = state(128);
    run_round(&mut queue, true);
    run_round(&mut queue, false);
}

#[test]
#[ignore = "large shuffle benchmark, run in release mode"]
fn benchmark_shuffle_priority() {
    for len in [1_000, 5_000, 10_000, 20_000] {
        let mut queue = state(len);
        run_round(&mut queue, false);
        let mut times = [Duration::ZERO; 7];
        for time in &mut times {
            *time = run_round(&mut queue, false);
        }
        times.sort_unstable();
        println!(
            "shuffle tracks={len} samples={} median_us={} min_us={} max_us={}",
            times.len(),
            times[times.len() / 2].as_micros(),
            times[0].as_micros(),
            times[times.len() - 1].as_micros()
        );
    }
}

#[test]
#[ignore = "concurrent queue stress test"]
fn stress_concurrent_enqueue() {
    const WRITERS: usize = 8;
    const BATCHES: usize = 16;
    const SIZE: usize = 100;
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let initial = player.enqueue(track("initial")).unwrap();
    let barrier = Barrier::new(WRITERS);
    let start = Instant::now();
    std::thread::scope(|scope| {
        for writer in 0..WRITERS {
            let player = &player;
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                let mut previous = 1;
                for batch in 0..BATCHES {
                    // 各线程提交相同的共享项和互不重叠的独有项。
                    let tracks = (0..SIZE).flat_map(|i| {
                        [
                            track(&format!("{writer}-{batch}-{i}")),
                            track(&format!("shared-{batch}-{i}")),
                        ]
                    });
                    let snapshot = player.enqueue_many(tracks.collect()).unwrap();
                    assert_eq!(snapshot.index, Some(0));
                    assert!(snapshot.queue.len() >= previous + SIZE);
                    previous = snapshot.queue.len();
                }
            });
        }
    });
    let elapsed = start.elapsed();
    assert_eq!(initial.queue.len(), 1);
    let snapshot = player.snapshot().unwrap();
    let ids: HashSet<_> = snapshot.queue.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids.len(), 1 + (WRITERS + 1) * BATCHES * SIZE);
    assert_eq!(snapshot.queue.len(), ids.len());
    assert_eq!(snapshot.queue[0].id, "initial");
    println!(
        "concurrent_enqueue writers={WRITERS} commands={} unique_tracks={} elapsed_ms={}",
        WRITERS * BATCHES,
        ids.len(),
        elapsed.as_millis()
    );
}
