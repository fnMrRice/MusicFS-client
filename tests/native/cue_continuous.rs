use super::*;
use crate::processing::RenderSource;
use crate::tests::{test_audio_frames, track};
use crate::CueRange;
use std::sync::mpsc::{channel, Receiver};

#[path = "cue_fades.rs"]
mod cue_fades;

#[path = "track_transitions.rs"]
mod track_transitions;

fn segment(id: &str, start: u32, end: u32) -> Track {
    let mut item = track(id);
    item.title = format!("Track {start}");
    item.source_only = true;
    let cue = CueRange {
        start_frames: start,
        end_frames: Some(end),
    };
    item.cue = Some(cue);
    item.duration_ms = cue.duration_ms(None);
    item
}

fn three() -> Vec<Track> {
    (75..78).map(|i| segment("album", i, i + 1)).collect()
}

#[derive(Debug, PartialEq)]
enum Call {
    Open(u32, Vec<u32>, u64),
    Seek(u64),
    Close,
}

fn fixture() -> (Actor, Receiver<Call>) {
    let (send, events) = channel();
    let worker = Worker::new(move |request| {
        let first = request.track.cue.unwrap();
        let total = first
            .joined(&request.cue_next)
            .unwrap()
            .duration_ms(None)
            .unwrap();
        let origin = request.position_ms;
        send.send(Call::Open(
            first.start_frames,
            request.cue_next.iter().map(|c| c.start_frames).collect(),
            origin,
        ))
        .unwrap();
        let close = send.clone();
        let mut media = test_audio_frames(((total - origin) * 8) as u32, move || {
            let _ = close.send(Call::Close);
        });
        media.source_track_id = request.track.id.clone();
        media.seek_range_ms = Some((0, total));
        media.seekable = false;
        media.byte_length = None;
        let seek = send.clone();
        media.restart = Some(Box::new(move |position| {
            seek.send(Call::Seek(position)).unwrap();
            Ok(test_audio_frames(((total - position) * 8) as u32, || {}).reader)
        }));
        Ok(media)
    })
    .unwrap();
    let mut actor = Actor::new(worker);
    // 逐样本检查连续解码和切歌时钟，另行验证有淡变时的增益。
    actor.fades.track_ms = 0;
    (actor, events)
}

// 这些短音频都能一次装入 PCM 队列。等生产者发布准确的样本总数，再用测试线程高速拉取。
fn decoded(clock: &crate::pcm::Clock) {
    let until = std::time::Instant::now() + Duration::from_secs(3);
    while !clock.fades.finished.load(Ordering::Acquire) {
        assert!(
            std::time::Instant::now() < until,
            "Timed out decoding the synthetic clip"
        );
        std::thread::yield_now();
    }
}

// 保留真实解码器、PCM、淡变和时钟，测试线程替代音频设备消费输出帧。
fn ready(actor: &mut Actor) -> RenderSource {
    loop {
        let (generation, event) = actor
            .decoder
            .events
            .recv_timeout(Duration::from_secs(3))
            .unwrap();
        if generation != actor.generation {
            continue;
        }
        if let Event::Ready {
            revision,
            source,
            clock,
            duration_ms,
            seekable,
        } = event
        {
            assert_eq!(revision, actor.revision);
            decoded(&clock);
            actor.prepare_output(&clock, duration_ms, seekable).unwrap();
            actor.output.clock = Some(clock);
            return RenderSource::new(*source, 1, &Default::default(), false).0;
        }
        actor.handle(event).unwrap();
    }
}

fn render(actor: &mut Actor, stream: &mut RenderSource, ms: u64) {
    for _ in 0..ms * 8 {
        assert_eq!(stream.next(), Some(0.125), "Unexpected gap or fade");
    }
    actor.poll();
}

fn check(actor: &Actor, index: usize, position: u64, duration: u64) {
    let state = actor.snapshot();
    assert_eq!(state.index, Some(index));
    assert_eq!(state.position_ms, position);
    assert_eq!(state.duration_ms, Some(duration));
    assert_eq!(state.seek_range_ms, Some((0, duration)));
    assert_eq!(actor.presentation().cue, state.queue[index].cue);
    assert_eq!(
        actor.presentation().title.as_deref(),
        Some(state.queue[index].title.as_str())
    );
}

#[test]
fn three_cues_share_every_output_sample_and_save_each_logical_track() {
    let (mut actor, calls) = fixture();
    let (tx, saved) = channel();
    actor
        .apply(Operation::Restore(
            three(),
            Some(0),
            Box::new(move |_, index| {
                tx.send(index.unwrap()).unwrap();
            }),
        ))
        .unwrap();
    let mut previous = (std::sync::Weak::new(), None);
    actor.play().unwrap();
    let mut stream = ready(&mut actor);
    let generation = actor.generation;
    let mut logical = actor.presentation().generation;
    assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![76, 77], 0));
    // 三个 1 帧片段累计 40 毫秒，不能分别取整得到 42 毫秒。
    for (index, duration) in [(0, 14), (1, 13), (2, 13)] {
        check(&actor, index, 0, duration);
        assert_eq!(actor.generation, generation);
        assert_eq!(actor.presentation().generation, logical);
        logical += 1;
        actor.save_queue(&mut previous);
        assert_eq!(saved.try_recv().unwrap(), index);
        render(&mut actor, &mut stream, duration - 1);
        check(&actor, index, duration - 1, duration);
        render(&mut actor, &mut stream, 1);
    }
    check(&actor, 2, 13, 13);
    assert!(calls.try_recv().is_err());
    actor.advance(true).unwrap();
    assert_eq!(actor.state.status, Status::Ended);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
}

#[test]
fn seeking_within_second_cue_uses_the_group_offset_and_continues_to_the_third() {
    let (mut actor, calls) = fixture();
    actor.replace_queue(three(), 0).unwrap();
    let mut stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![76, 77], 0));
    render(&mut actor, &mut stream, 19);
    check(&actor, 1, 5, 13);
    actor.fades.enabled = false;
    actor.seek(8).unwrap();
    let mut stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Seek(22));
    check(&actor, 1, 8, 13);
    render(&mut actor, &mut stream, 5);
    check(&actor, 2, 0, 13);
    actor.seek(13).unwrap();
    let _stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Seek(39));
    check(&actor, 2, 12, 13);
}

#[test]
fn changing_sequence_retains_current_position_and_discards_removed_audio() {
    let (mut actor, calls) = fixture();
    actor.replace_queue(three(), 0).unwrap();
    let mut stream = ready(&mut actor);
    calls.try_recv().unwrap();
    render(&mut actor, &mut stream, 19);
    actor.remove_track(0).unwrap();
    check(&actor, 0, 5, 13);
    assert!(calls.try_recv().is_err());
    actor.pause();
    actor.remove_track(1).unwrap();
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
    let _stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(76, vec![], 5));
    assert!(actor.paused);
    check(&actor, 0, 5, 14);
    actor.enqueue(vec![segment("album", 77, 78)], true).unwrap();
    let _stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(76, vec![77], 5));
    actor
        .command(PlayerCommand::SetPlaybackMode {
            mode: PlaybackMode::RepeatOne,
        })
        .unwrap();
    let _stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(76, vec![], 5));
    check(&actor, 0, 5, 14);
    assert!(actor.paused);
}

#[test]
fn queued_priority_advances_once_even_when_the_clock_passes_two_boundaries() {
    let (mut actor, calls) = fixture();
    let mut queue = three();
    let rest = queue.split_off(1);
    actor.enqueue(queue, false).unwrap();
    actor.enqueue(rest, true).unwrap();
    actor.play().unwrap();
    let mut stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![76, 77], 0));
    render(&mut actor, &mut stream, 30);
    check(&actor, 2, 3, 13);
    assert!(!actor.snapshot().can_next);
    actor.advance(true).unwrap();
    assert_eq!(actor.state.status, Status::Ended);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
}

#[test]
fn moving_a_later_cue_to_play_next_breaks_the_old_run_at_the_current_position() {
    let (mut actor, calls) = fixture();
    actor.replace_queue(three(), 0).unwrap();
    let mut stream = ready(&mut actor);
    calls.try_recv().unwrap();
    render(&mut actor, &mut stream, 6);
    actor.enqueue(vec![segment("album", 77, 78)], true).unwrap();
    let _stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![], 6));
    check(&actor, 0, 6, 14);
    actor.command(PlayerCommand::Next).unwrap();
    let _stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(77, vec![], 0));
    check(&actor, 1, 0, 14);
}

#[test]
fn grouping_honors_order_source_modes_and_manual_navigation() {
    for mode in [
        PlaybackMode::RepeatAll,
        PlaybackMode::Sequence,
        PlaybackMode::Shuffle,
        PlaybackMode::RepeatOne,
    ] {
        let (mut actor, calls) = fixture();
        actor
            .command(PlayerCommand::SetPlaybackMode { mode })
            .unwrap();
        let mut queue = three();
        queue.push(segment("different", 78, 79));
        actor.replace_queue(queue, 0).unwrap();
        let _stream = ready(&mut actor);
        let ordered = matches!(mode, PlaybackMode::Sequence | PlaybackMode::RepeatAll);
        assert_eq!(
            calls.try_recv().unwrap(),
            Call::Open(75, if ordered { vec![76, 77] } else { vec![] }, 0)
        );
        actor.command(PlayerCommand::Select { index: 2 }).unwrap();
        let _stream = ready(&mut actor);
        assert_eq!(calls.try_recv().unwrap(), Call::Close);
        assert_eq!(calls.try_recv().unwrap(), Call::Open(77, vec![], 0));
    }
    let (mut actor, calls) = fixture();
    actor
        .command(PlayerCommand::SetPlaybackMode {
            mode: PlaybackMode::RepeatAll,
        })
        .unwrap();
    actor
        .replace_queue(
            vec![
                segment("album", 77, 78),
                segment("album", 75, 76),
                segment("album", 76, 77),
            ],
            1,
        )
        .unwrap();
    let _stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![76], 0));
    actor.command(PlayerCommand::Previous).unwrap();
    let _stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(77, vec![], 0));
}
