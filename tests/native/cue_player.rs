use super::*;
use std::io::{self, SeekFrom};

fn segment(start_frames: u32, end_frames: Option<u32>) -> Track {
    let mut entry = track("common");
    entry.source_only = true;
    entry.cue = Some(CueRange {
        start_frames,
        end_frames,
    });
    entry
}

#[test]
fn cue_queue_distinguishes_segments_and_file_during_selection_and_reordering() {
    let player = Player::new(|_| Err("No audio output needed".into())).unwrap();
    let first = segment(0, Some(75));
    let last = segment(75, None);
    let mut whole = first.clone();
    whole.cue = None;
    let queued = player
        .set_queue(
            vec![first.clone(), last.clone(), whole.clone(), last.clone()],
            3,
        )
        .unwrap();
    assert_eq!(queued.queue.len(), 3);
    assert_eq!(queued.index, Some(1));
    let next = player.command(PlayerCommand::Next).unwrap();
    assert_eq!(next.index, Some(2));
    assert_eq!(next.queue[2].cue, None);
    assert_eq!(player.play_track(first.clone()).unwrap().index, Some(0));
    player
        .play_next_many(vec![whole, last.clone(), last.clone()])
        .unwrap();
    let reordered = player.snapshot().unwrap();
    assert_eq!(
        reordered.queue.iter().map(|t| t.cue).collect::<Vec<_>>(),
        [first.cue, None, last.cue]
    );
    assert_eq!(player.play_track(last).unwrap().index, Some(2));
    assert!(player.enqueue(segment(100, Some(100))).is_err());
    let mut invalid = segment(5, Some(6));
    invalid.source_track_id = None;
    assert!(player.enqueue(invalid).is_err());
}

// 模拟服务端的顺序读取器。当前位置以外的 seek 一律失败。
struct Sequential(Box<dyn AudioReader>);

impl Read for Sequential {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        self.0.read(dst)
    }
}

impl Seek for Sequential {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        if pos == SeekFrom::Current(0) {
            self.0.stream_position()
        } else {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

// 48 kHz、128 kbit/s、立体声 MPEG-1 Layer III。每个静音帧含 1152 个采样点，
// 只有帧头和全零的边信息及主数据，模拟转码器无 Xing、无已知字节长度的顺序流。
fn silent_mp3(frames: usize) -> Box<dyn AudioReader> {
    let mut frame = [0u8; 384];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x94, 0x00]);
    Box::new(Sequential(Box::new(Cursor::new(frame.repeat(frames)))))
}

#[test]
fn cue_decodes_sequential_mp3_with_no_content_length_before_and_after_seek() {
    let worker = Worker::new(|_| {
        let mut media = test_audio(|| {});
        media.format = PlaybackFormat {
            codec: Some("mp3".into()),
            sample_rate: Some(48000),
            bitrate_bps: Some(128000),
        };
        media.byte_length = None;
        media.seekable = false;
        media.seek_range_ms = Some((0, 3000));
        media.reader = silent_mp3(125);
        media.restart = Some(Box::new(|position| {
            assert_eq!(position, 1200);
            Ok(silent_mp3(75))
        }));
        Ok(media)
    })
    .unwrap();
    let seek = worker
        .load(worker.cancel(), segment(75, Some(300)).into())
        .unwrap();
    let receive = || {
        worker
            .events
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .1
    };
    let Event::Opened(_lease) = receive() else {
        panic!("Missing MP3 session")
    };
    for (revision, start) in [(0, 0), (1, 1200)] {
        if revision != 0 {
            seek.send((revision, start)).unwrap();
        }
        let Event::Ready {
            source,
            clock,
            duration_ms,
            seekable,
            ..
        } = receive()
        else {
            panic!("Missing decoded MP3")
        };
        assert!(seekable);
        assert_eq!(duration_ms, Some(3000));
        assert_eq!(clock.position_ms(), start);
        let (mut output, _) =
            crate::processing::RenderSource::new(*source, 2, &Default::default(), false);
        // Ready 保证首块可读，仅读取首块内的 10 毫秒，避免测试线程赶上异步解码。
        for _ in 0..960 {
            assert_eq!(output.next(), Some(0.0));
        }
        assert_eq!(clock.position_ms(), start + 10);
    }
}

#[test]
fn cue_uses_server_duration_and_restarts_at_relative_time_without_local_seeking() {
    let (sent, positions) = mpsc::channel();
    let worker = Worker::new(move |_| {
        let sent = sent.clone();
        let mut media = test_audio(|| {});
        media.byte_length = None;
        media.seekable = false;
        media.seek_range_ms = Some((0, 3000));
        media.reader = Box::new(Sequential(media.reader));
        media.restart = Some(Box::new(move |position| {
            sent.send(position).unwrap();
            if position == 888 {
                return Err("Restart refused".into());
            }
            Ok(Box::new(Sequential(test_audio(|| {}).reader)))
        }));
        Ok(media)
    })
    .unwrap();
    let seek = worker
        .load(worker.cancel(), segment(75, Some(300)).into())
        .unwrap();
    let receive = || {
        worker
            .events
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .1
    };
    let Event::Opened(lease) = receive() else {
        panic!("Missing CUE session")
    };
    assert!(lease.time_restart);
    for (revision, target) in [(0, 0), (1, 1250), (2, 0)] {
        if revision != 0 {
            seek.send((revision, target)).unwrap();
            assert_eq!(
                positions.recv_timeout(Duration::from_secs(3)).unwrap(),
                target
            );
        }
        let Event::Ready {
            revision: actual,
            source,
            clock,
            duration_ms,
            seekable,
        } = receive()
        else {
            panic!("Missing CUE audio")
        };
        assert!(seekable);
        assert_eq!(actual, revision);
        assert_eq!(duration_ms, Some(3000));
        assert_eq!(clock.position_ms(), target);
        let (mut output, _) =
            crate::processing::RenderSource::new(*source, 1, &Default::default(), false);
        for _ in 0..400 {
            assert!(output.next().unwrap() > 0.0);
        }
        assert_eq!(clock.position_ms(), target + 50);
    }
    seek.send((3, 888)).unwrap();
    assert!(matches!(receive(), Event::Failed(message) if message == "Restart refused"));
}

#[test]
fn cue_change_track_while_seeking_closes_the_superseded_stream() {
    let (entered, wait_for_seek) = mpsc::channel();
    let (resume, release) = mpsc::channel();
    let release = Arc::new(Mutex::new(release));
    let (closed, wait_for_close) = mpsc::channel();
    let worker = Worker::new(move |request| {
        let cue = request.track.cue.expect("Unexpected whole file playback");
        let closed = closed.clone();
        let mut media = test_audio(move || {
            let _ = closed.send(cue.start_frames);
        });
        let entered = entered.clone();
        let release = release.clone();
        media.restart = Some(Box::new(move |_| {
            entered.send(()).unwrap();
            release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))
                .unwrap();
            Ok(test_audio(|| {}).reader)
        }));
        Ok(media)
    })
    .unwrap();
    let first = worker.cancel();
    let seek = worker.load(first, segment(0, Some(75)).into()).unwrap();
    let receive = || worker.events.recv_timeout(Duration::from_secs(3)).unwrap();
    let (_, Event::Opened(lease)) = receive() else {
        panic!("Missing first lease")
    };
    assert!(matches!(receive(), (_, Event::Ready { revision: 0, .. })));
    seek.send((1, 50)).unwrap();
    wait_for_seek.recv_timeout(Duration::from_secs(3)).unwrap();
    let second = worker.cancel();
    let _active = worker.load(second, segment(75, None).into()).unwrap();
    drop(lease);
    assert_eq!(
        wait_for_close.recv_timeout(Duration::from_secs(3)).unwrap(),
        0
    );
    resume.send(()).unwrap();
    assert!(matches!(receive(), (generation, Event::Opened(_)) if generation == second));
    assert!(
        matches!(receive(), (generation, Event::Ready { revision:0, .. }) if generation == second)
    );
}
