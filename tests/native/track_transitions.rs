use super::*;
use crate::pcm::Clock;
use rodio::{queue::SourcesQueueOutput, Sink};

// 用真实 Sink 接入解码结果。由测试线程拉取样本，不打开声卡。
fn attach(actor: &mut Actor) -> (SourcesQueueOutput, Clock) {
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
            source,
            clock,
            revision,
            duration_ms,
            seekable,
        } = event
        {
            assert_eq!(revision, actor.revision);
            decoded(&clock);
            actor.prepare_output(&clock, duration_ms, seekable).unwrap();
            let (render, control) =
                RenderSource::new(*source, 1, &Default::default(), actor.paused);
            let (sink, out) = Sink::new();
            actor
                .output
                .connect_sink(Box::new(render), control, clock.clone(), sink, actor.paused);
            return (out, clock);
        }
        actor.handle(event).unwrap();
    }
}

fn active() -> (Actor, Receiver<Call>, SourcesQueueOutput, Clock) {
    let (mut actor, calls) = fixture();
    actor.fades = FadeSettings::default();
    let mut queue = three();
    queue.extend([segment("b", 100, 103), segment("c", 200, 203)]);
    actor.replace_queue(queue, 0).unwrap();
    let (mut first, clock) = attach(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![76, 77], 0));
    assert_eq!(first.next(), Some(0.125));
    for _ in 1..80 {
        first.next().unwrap();
    }
    actor.poll();
    check(&actor, 0, 10, 14);
    (actor, calls, first, clock)
}

#[test]
fn selecting_a_file_or_another_cue_fades_out_before_starting_the_new_sink() {
    for target in [1, 3] {
        let (mut actor, calls, mut old, old_clock) = active();
        actor
            .command(PlayerCommand::Select { index: target })
            .unwrap();
        let (mut new, clock) = attach(&mut actor);
        assert_eq!(calls.try_recv().unwrap(), Call::Close);
        assert_eq!(
            calls.try_recv().unwrap(),
            if target == 1 {
                Call::Open(76, vec![77], 0)
            } else {
                Call::Open(100, vec![], 0)
            }
        );
        assert_eq!(actor.output.status(false), Status::Loading);
        assert!(!clock.started());
        let mut last = 0.125;
        // 预读了另外两首，当前曲还剩 26 帧。淡出结束后旧流不得越界。
        for _ in 80..106 {
            let sample = old.next().unwrap();
            assert!(sample < last);
            last = sample;
        }
        assert_eq!(last, 0.0);
        assert_eq!(old.next(), Some(0.0));
        assert_eq!(old_clock.position_ms(), 13);
        actor.poll();
        assert_eq!(actor.output.status(false), Status::Playing);
        assert_eq!(new.next(), Some(0.0));
        let length = if target == 1 { 53 } else { 160 };
        for frame in 1..length {
            assert_eq!(new.next(), Some(0.125 * frame as f32 / (length - 1) as f32));
        }
        assert!(clock.started());
        assert_eq!(actor.state.index, Some(target));
    }
}

#[test]
fn disabling_fades_during_a_second_skip_releases_only_the_latest_track() {
    for (enabled, track_ms) in [(true, 0), (false, 400)] {
        let (mut actor, _calls, mut old, old_clock) = active();
        actor.select(3).unwrap();
        let (mut skipped, skipped_clock) = attach(&mut actor);
        actor.select(4).unwrap();
        let (mut latest, _) = attach(&mut actor);
        assert_eq!(actor.output.status(false), Status::Loading);
        actor
            .command(PlayerCommand::SetFades {
                settings: FadeSettings {
                    enabled,
                    track_ms,
                    ..Default::default()
                },
            })
            .unwrap();
        assert_eq!(actor.output.status(false), Status::Playing);
        assert_eq!(latest.next(), Some(0.125));
        assert_eq!(actor.presentation().source_id.as_deref(), Some("c"));
        assert!(old.next().is_none_or(|s| s == 0.0));
        assert!(skipped.next().is_none_or(|s| s == 0.0));
        assert!(!skipped_clock.started());
        assert_eq!(old_clock.position_ms(), 10);
    }
}

#[test]
fn pause_holds_internal_fade_and_resumes_at_the_same_pcm_frame() {
    let (mut actor, _calls, mut output, clock) = active();
    actor.fades.pause_ms = 0;
    actor.pause();
    for _ in 0..80 {
        assert_eq!(output.next(), Some(0.0));
    }
    actor.poll();
    assert_eq!(clock.position_ms(), 10);
    assert_eq!(actor.state.status, Status::Paused);
    actor.play().unwrap();
    for frame in 80..106 {
        assert_eq!(output.next(), Some(0.125 * (105 - frame) as f32 / 52.0));
    }
    for frame in 0..53 {
        assert_eq!(output.next(), Some(0.125 * frame as f32 / 52.0));
    }
    actor.poll();
    check(&actor, 1, 5, 13);
}

#[test]
fn deleting_a_pending_cue_discards_the_old_envelope_and_prebuffered_track() {
    let (mut actor, calls, mut old, old_clock) = active();
    actor.remove_track(1).unwrap();
    let (mut new, _) = attach(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), Call::Close);
    assert_eq!(calls.try_recv().unwrap(), Call::Open(75, vec![], 10));
    assert!(old.next().is_none_or(|s| s == 0.0));
    assert_eq!(old_clock.position_ms(), 10);
    assert_eq!(actor.state.position_ms, 10);
    // 重排后只剩当前分段末尾的 4 毫秒。没有从头开始淡入。
    assert_eq!(new.next(), Some(0.125));
    for _ in 1..31 {
        new.next().unwrap();
    }
    assert_eq!(new.next(), Some(0.0));
    assert_eq!(actor.state.queue[1].cue.unwrap().start_frames, 77);
}

#[test]
fn ordinary_files_change_only_after_the_preceding_sink_finishes() {
    use crate::tests::test_audio;
    let (opened, calls) = channel();
    let decoder = Worker::new(move |request| {
        assert!(request.cue_next.is_empty());
        opened.send(request.track.id.clone()).unwrap();
        let mut media = test_audio(|| {});
        media.source_track_id = request.track.id.clone();
        Ok(media)
    })
    .unwrap();
    let mut actor = Actor::new(decoder);
    actor.fades.track_ms = 20;
    actor
        .replace_queue(vec![track("left"), track("right")], 0)
        .unwrap();
    let (mut left, _) = attach(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), "left");
    for frame in 0..800 {
        assert_eq!(
            left.next(),
            Some(0.125 * (799 - frame).min(159) as f32 / 159.0)
        );
    }
    assert!(calls.try_recv().is_err());
    assert_eq!(left.next(), Some(0.0));
    actor.poll();
    assert_eq!(actor.state.index, Some(1));
    let (mut right, _) = attach(&mut actor);
    assert_eq!(calls.try_recv().unwrap(), "right");
    for frame in 0..800 {
        assert_eq!(right.next(), Some(0.125 * frame.min(159) as f32 / 159.0));
    }
    assert_eq!(right.next(), Some(0.0));
    actor.poll();
    assert_eq!(actor.state.status, Status::Ended);
    assert!(calls.try_recv().is_err());
}
