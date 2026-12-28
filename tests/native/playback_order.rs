use super::*;
use crate::tests::track;
use std::collections::HashSet;
use std::time::{Duration, Instant};

#[path = "queue_performance.rs"]
mod queue_performance;

fn queue(ids: &[&str], start: usize, mode: PlaybackMode) -> Actor {
    let mut actor = Actor::new(Worker::new(|_| Err("Unused test loader".into())).unwrap());
    actor
        .apply(Operation::Queue(
            ids.iter().map(|id| track(id)).collect(),
            start,
        ))
        .unwrap();
    actor
        .command(PlayerCommand::SetPlaybackMode { mode })
        .unwrap();
    actor
}

#[test]
fn natural_end_and_manual_skips_follow_the_selected_mode() {
    for mode in [
        PlaybackMode::Sequence,
        PlaybackMode::RepeatOne,
        PlaybackMode::RepeatAll,
    ] {
        let mut actor = queue(&["a", "b"], 0, mode);
        assert_eq!(
            actor.snapshot().can_previous,
            mode == PlaybackMode::RepeatAll
        );
        assert!(actor.snapshot().can_next);
        actor.advance(true).unwrap();
        if mode == PlaybackMode::RepeatOne {
            assert_eq!(actor.state.index, Some(0));
            actor.command(PlayerCommand::Next).unwrap();
        }
        assert_eq!(actor.state.index, Some(1));
        let wraps = mode == PlaybackMode::RepeatAll;
        assert_eq!(actor.snapshot().can_next, wraps);
        assert_eq!(actor.presentation().has_next, wraps);
        assert_eq!(actor.track_tail_ms() > 0, mode != PlaybackMode::Sequence);
        actor.advance(true).unwrap();
        assert_eq!(actor.state.index, Some(if wraps { 0 } else { 1 }));
        assert_eq!(
            actor.state.status == Status::Ended,
            mode == PlaybackMode::Sequence
        );
        actor.command(PlayerCommand::Previous).unwrap();
        assert_eq!(actor.state.index, Some(if wraps { 1 } else { 0 }));
    }
}

#[test]
fn shuffle_visits_every_queue_entry_and_retraces_history_after_an_insertion() {
    let mut actor = queue(&["a", "b", "e", "c", "d"], 2, PlaybackMode::Shuffle);
    let initial = 2;
    assert!(!actor.presentation().has_previous);
    let mut visited = HashSet::from([initial]);
    for _ in 1..5 {
        actor.advance(true).unwrap();
        assert!(visited.insert(actor.state.index.unwrap()));
    }
    let last = actor.state.index.unwrap();
    actor.advance(true).unwrap();
    let first = actor.state.index.unwrap();
    assert_ne!(first, last);
    visited = HashSet::from([first]);
    for _ in 1..5 {
        actor.command(PlayerCommand::Next).unwrap();
        assert!(visited.insert(actor.state.index.unwrap()));
    }

    let latest = actor.state.index.unwrap();
    actor.command(PlayerCommand::Previous).unwrap();
    let previous = actor.state.index.unwrap();
    actor
        .apply(Operation::Enqueue {
            tracks: vec![track("priority")],
            next: true,
        })
        .unwrap();
    actor.advance(true).unwrap();
    assert_eq!(actor.state.queue[actor.state.index.unwrap()].id, "priority");
    actor.command(PlayerCommand::Next).unwrap();
    assert_eq!(
        actor.state.index,
        Some(latest + usize::from(latest > previous))
    );
    assert_eq!(
        actor.presentation().has_previous,
        actor.snapshot().can_previous
    );
}

#[test]
fn removing_current_consumes_its_replacement_once() {
    for mode in [PlaybackMode::Sequence, PlaybackMode::Shuffle] {
        for playing in [false, true] {
            let mut actor = queue(&["a", "b", "c"], 0, mode);
            actor.enqueue(vec![track("b")], true).unwrap();
            if !playing {
                actor.command(PlayerCommand::Stop).unwrap();
            }
            actor.command(PlayerCommand::Remove { index: 0 }).unwrap();
            assert_eq!(actor.state.index, Some(0));
            assert_eq!(actor.state.queue[0].id, "b");
            actor.command(PlayerCommand::Next).unwrap();
            assert_eq!(actor.state.index, Some(1));
        }
    }
}

#[test]
fn shuffle_does_not_replay_a_priority_track_from_forward_history() {
    let mut actor = queue(&["a", "b", "c"], 0, PlaybackMode::Shuffle);
    actor.advance(true).unwrap();
    let next = actor.state.queue[actor.state.index.unwrap()].clone();
    actor.command(PlayerCommand::Previous).unwrap();
    actor.enqueue(vec![next], true).unwrap();
    actor.advance(true).unwrap();
    assert_eq!(actor.state.index, Some(1));
    actor.advance(true).unwrap();
    assert_eq!(actor.state.index, Some(2));
}

#[test]
fn restoring_shuffle_keeps_the_first_track_available() {
    for seed in 0..8 {
        fastrand::seed(seed);
        let mut actor = queue(&["temporary"], 0, PlaybackMode::Shuffle);
        actor.command(PlayerCommand::Clear).unwrap();
        actor
            .apply(Operation::Restore(
                vec![track("a"), track("b"), track("c")],
                Some(1),
                Box::new(|_, _| {}),
            ))
            .unwrap();
        let mut visited = HashSet::from([1]);
        for _ in 0..2 {
            actor.advance(true).unwrap();
            assert!(visited.insert(actor.state.index.unwrap()));
        }
    }
}

#[test]
fn play_next_wins_over_repetition_and_clear_keeps_the_preference() {
    let mut actor = queue(&["a"], 0, PlaybackMode::RepeatOne);
    actor
        .apply(Operation::Enqueue {
            tracks: vec![track("b"), track("c")],
            next: true,
        })
        .unwrap();
    for expected in [1, 2, 2] {
        actor.advance(true).unwrap();
        assert_eq!(actor.state.index, Some(expected));
    }
    let playing = actor.generation;
    actor
        .command(PlayerCommand::SetPlaybackMode {
            mode: PlaybackMode::Shuffle,
        })
        .unwrap();
    assert_eq!(actor.state.index, Some(2));
    assert_eq!(actor.generation, playing);
    assert!(!actor.snapshot().can_previous);
    actor.command(PlayerCommand::Clear).unwrap();
    assert_eq!(actor.snapshot().playback_mode, PlaybackMode::Shuffle);
    assert!(!actor.snapshot().can_next);
    actor
        .apply(Operation::Enqueue {
            tracks: vec![track("only")],
            next: false,
        })
        .unwrap();
    actor.advance(true).unwrap();
    assert_eq!(actor.state.index, Some(0));
    assert_eq!(actor.state.status, Status::Loading);
    assert!(!actor.presentation().has_next);
    actor
        .apply(Operation::Queue(
            vec![track("replacement"), track("last")],
            1,
        ))
        .unwrap();
    assert!(!actor.snapshot().can_previous);
    actor.command(PlayerCommand::Next).unwrap();
    assert_eq!(actor.state.index, Some(0));
}

#[test]
fn queue_identity_and_next_preserve_distinct_versions_and_current_playback() {
    let mut actor = queue(&["song", "current", "last"], 1, PlaybackMode::Sequence);
    let version = |id: &str, source: &str| {
        let mut t = track(id);
        t.forced_source_track_id = Some(source.into());
        t
    };
    let live = version("song", "live");
    let other = version("second", "live");
    actor
        .enqueue(vec![live.clone(), live.clone(), other.clone()], false)
        .unwrap();
    assert_eq!(actor.state.queue.len(), 5);
    let playing = actor.generation;
    actor
        .enqueue(vec![track("song"), live.clone(), track("current")], true)
        .unwrap();
    assert_eq!(actor.state.index, Some(0));
    assert_eq!(actor.generation, playing);
    let keys: Vec<_> = actor.state.queue.iter().map(Track::queue_key).collect();
    assert_eq!(
        keys,
        [
            ("current", None, None),
            ("song", None, None),
            ("song", Some("live"), None),
            ("last", None, None),
            ("second", Some("live"), None)
        ]
    );
    actor.advance(true).unwrap();
    assert_eq!(actor.state.index, Some(1));
    actor.advance(true).unwrap();
    assert_eq!(actor.state.index, Some(2));
    actor.play_track(live.clone()).unwrap();
    assert_eq!(actor.state.queue.len(), 5);
    assert_eq!(actor.state.index, Some(2));
    actor.play_track(version("song", "studio")).unwrap();
    assert_eq!(actor.state.queue.len(), 6);
    actor
        .replace_queue(vec![live.clone(), track("song"), other, live], 3)
        .unwrap();
    assert_eq!(actor.state.queue.len(), 3);
    assert_eq!(actor.state.index, Some(0));
}

#[test]
#[ignore = "requires a system default audio output device"]
fn silent_wav_ends_on_the_default_output_in_each_mode() {
    use crate::{tests::test_audio, Player};
    for mode in [
        PlaybackMode::Sequence,
        PlaybackMode::RepeatOne,
        PlaybackMode::RepeatAll,
        PlaybackMode::Shuffle,
    ] {
        let (audible, events) = std::sync::mpsc::channel();
        let player = Player::new(move |request| {
            let event = audible.clone();
            let id = request.track.id.clone();
            let mut media = test_audio(|| {});
            media.on_started = Box::new(move || {
                let _ = event.send(id);
            });
            Ok(media)
        })
        .unwrap();
        player
            .command(PlayerCommand::Volume { volume: 0. })
            .unwrap();
        player
            .command(PlayerCommand::SetFades {
                settings: FadeSettings {
                    enabled: false,
                    ..Default::default()
                },
            })
            .unwrap();
        player
            .command(PlayerCommand::SetPlaybackMode { mode })
            .unwrap();
        let start = if mode == PlaybackMode::RepeatAll {
            2
        } else {
            0
        };
        player
            .set_queue(["a", "b", "c"].iter().map(|id| track(id)).collect(), start)
            .unwrap();
        let mut played = Vec::new();
        let count = match mode {
            PlaybackMode::Sequence | PlaybackMode::RepeatOne => 3,
            PlaybackMode::RepeatAll => 4,
            PlaybackMode::Shuffle => 6,
        };
        let deadline = Instant::now() + Duration::from_secs(12);
        while played.len() < count {
            if let Ok(id) = events.recv_timeout(Duration::from_millis(50)) {
                played.push(id);
            }
            let snapshot = player.snapshot().unwrap();
            assert_ne!(
                snapshot.status,
                Status::Error,
                "{mode:?}: {:?}",
                snapshot.error
            );
            assert!(
                Instant::now() < deadline,
                "{mode:?} timed out after {played:?}"
            );
        }
        match mode {
            PlaybackMode::Sequence => {
                assert_eq!(played, ["a", "b", "c"]);
                while player.snapshot().unwrap().status != Status::Ended {
                    assert!(Instant::now() < deadline, "Sequence did not stop");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            PlaybackMode::RepeatOne => assert_eq!(played, ["a", "a", "a"]),
            PlaybackMode::RepeatAll => assert_eq!(played, ["c", "a", "b", "c"]),
            PlaybackMode::Shuffle => {
                assert_eq!(played[..3].iter().collect::<HashSet<_>>().len(), 3);
                assert_eq!(played[3..].iter().collect::<HashSet<_>>().len(), 3);
                assert_ne!(played[2], played[3]);
            }
        }
        player.command(PlayerCommand::Stop).unwrap();
        eprintln!("{mode:?} on the default audio output: {played:?}");
    }
}

#[test]
fn queue_restore_replay_priority_and_removal_keep_the_original_page() {
    use crate::{OriginKind, PlaybackOrigin};
    let from_search = PlaybackOrigin {
        query: "First search".into(),
        ..PlaybackOrigin::new(OriginKind::Search)
    };
    let from_playlist = PlaybackOrigin::named(OriginKind::Playlist, "list", "Saved songs");
    let a = track("a").from_origin(&from_search);
    let b = track("b").from_origin(&from_playlist);
    let mut explicit = a.clone();
    explicit.forced_source_track_id = Some("recording".into());
    let mut actor = Actor::new(Worker::new(|_| Err("Unused test loader".into())).unwrap());
    let (save, saved) = std::sync::mpsc::channel();
    actor
        .apply(Operation::Restore(
            vec![a.clone(), b, explicit],
            Some(1),
            Box::new(move |q, i| {
                save.send((q.to_vec(), i)).unwrap();
            }),
        ))
        .unwrap();
    assert_eq!(actor.snapshot().status, Status::Idle);
    assert_eq!(actor.snapshot().index, Some(1));
    assert_eq!(
        actor.snapshot().queue[1].playback_origin.as_ref(),
        Some(&from_playlist)
    );
    actor.command(PlayerCommand::Select { index: 0 }).unwrap();
    assert_eq!(
        actor.snapshot().queue[0].playback_origin.as_ref(),
        Some(&from_search)
    );
    actor
        .apply(Operation::PlayTrack(a.clone().from_origin(&from_playlist)))
        .unwrap();
    assert_eq!(
        actor.snapshot().queue[0].playback_origin.as_ref(),
        Some(&from_playlist)
    );
    actor
        .apply(Operation::Enqueue {
            tracks: vec![a],
            next: true,
        })
        .unwrap();
    assert_eq!(
        actor.snapshot().queue[0].playback_origin.as_ref(),
        Some(&from_search)
    );
    actor.command(PlayerCommand::Remove { index: 1 }).unwrap();
    actor.advance(false).unwrap();
    let mut identity = (Default::default(), None);
    actor.save_queue(&mut identity);
    let (items, selected) = saved.recv().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(selected, Some(1));
    assert_eq!(
        items[1].forced_source_track_id.as_deref(),
        Some("recording")
    );
    assert_eq!(items[1].playback_origin.as_ref(), Some(&from_search));
    actor.save_queue(&mut identity);
    assert!(saved.try_recv().is_err());
}
