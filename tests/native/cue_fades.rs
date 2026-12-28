use super::*;

// 三首各一帧的 CUE 在 8 kHz 下共 320 个采样帧，分界位于第 106、213 帧。
// 不能用界面显示的 14 和 27 毫秒反算分界，也不能让轮询控制包络。
fn expected(frame: usize, limit: usize) -> f32 {
    let (start, end) = match frame {
        0..106 => (0, 106),
        106..213 => (106, 213),
        _ => (213, 320),
    };
    let length = ((end - start) / 2).min(limit);
    if length < 2 {
        return 0.125;
    }
    let mut distance = length - 1;
    if start != 0 {
        distance = distance.min(frame - start);
    }
    if end != 320 {
        distance = distance.min(end - frame - 1);
    }
    0.125 * distance as f32 / (length - 1) as f32
}

fn take(stream: &mut RenderSource, frames: std::ops::Range<usize>, limit: usize) {
    for frame in frames {
        assert_eq!(stream.next(), Some(expected(frame, limit)), "Frame {frame}");
    }
}

#[test]
fn internal_boundaries_fade_on_the_output_clock_without_reopening_or_losing_samples() {
    for (enabled, track_ms, limit) in [
        (true, 300, 2400),
        (true, 3, 24),
        (true, 0, 0),
        (false, 300, 0),
    ] {
        let (mut actor, calls) = fixture();
        actor
            .command(PlayerCommand::SetFades {
                settings: FadeSettings {
                    enabled,
                    track_ms,
                    ..Default::default()
                },
            })
            .unwrap();
        actor.replace_queue(three(), 0).unwrap();
        let mut stream = ready(&mut actor);
        let generation = actor.generation;
        assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![76, 77], 0));
        take(&mut stream, 0..320, limit);
        assert_eq!(stream.next(), None);
        actor.poll();
        check(&actor, 2, 13, 13);
        assert_eq!(actor.generation, generation);
        assert!(calls.try_recv().is_err());
    }
}

#[test]
fn seeking_inside_a_cue_reuses_absolute_sample_boundaries() {
    let (mut actor, calls) = fixture();
    actor.fades = FadeSettings {
        seek_ms: 0,
        ..Default::default()
    };
    actor.replace_queue(three(), 0).unwrap();
    let mut stream = ready(&mut actor);
    calls.try_recv().unwrap();
    take(&mut stream, 0..164, 2400);
    actor.poll();
    check(&actor, 1, 6, 13);
    actor.seek(2).unwrap();
    let mut stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Seek(16));
    take(&mut stream, 128..320, 2400);
    assert_eq!(stream.next(), None);
    actor.poll();
    check(&actor, 2, 13, 13);
}

#[test]
fn changing_duration_or_disabling_a_fade_affects_the_next_output_frame() {
    let (mut actor, _calls) = fixture();
    actor.fades = FadeSettings::default();
    actor.replace_queue(three(), 0).unwrap();
    let mut stream = ready(&mut actor);
    take(&mut stream, 0..80, 2400);
    let mut set = |enabled, track_ms| {
        actor
            .command(PlayerCommand::SetFades {
                settings: FadeSettings {
                    enabled,
                    track_ms,
                    ..Default::default()
                },
            })
            .unwrap()
    };
    set(false, 300);
    take(&mut stream, 80..120, 0);
    set(true, 4);
    take(&mut stream, 120..209, 32);
    set(true, 0);
    take(&mut stream, 209..320, 0);
    assert_eq!(stream.next(), None);
}

#[test]
fn cue_group_with_a_different_file_after_it_fades_only_at_the_outer_edges_and_boundaries() {
    let (mut actor, calls) = fixture();
    actor.fades = FadeSettings::default();
    let mut queue = three();
    queue.push(segment("other", 450, 453));
    actor.replace_queue(queue, 0).unwrap();
    let mut stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![76, 77], 0));
    take(&mut stream, 0..267, 2400);
    for frame in 267..320 {
        assert_eq!(stream.next(), Some(0.125 * (319 - frame) as f32 / 52.0));
    }
    assert_eq!(stream.next(), None);
    actor.poll();
    check(&actor, 2, 13, 13);
    assert!(calls.try_recv().is_err());
    actor.advance(true).unwrap();
    let mut stream = ready(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(450, vec![], 0));
    for frame in 0..320 {
        assert_eq!(stream.next(), Some(0.125 * frame.min(159) as f32 / 159.0));
    }
    assert_eq!(stream.next(), None);
    actor.poll();
    check(&actor, 3, 40, 40);
    assert_eq!(actor.presentation().source_id.as_deref(), Some("other"));
}
