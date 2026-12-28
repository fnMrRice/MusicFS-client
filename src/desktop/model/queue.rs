use musicfs_player_core::{Player, Track};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufWriter, ErrorKind, Write};
use std::path::Path;

#[derive(Default, Serialize, Deserialize)]
struct SavedQueue {
    tracks: Vec<Track>,
    index: Option<usize>,
}

pub(super) fn attach(player: &Player, instance: &str, dir: &Path) -> Result<(), String> {
    if instance.is_empty()
        || instance.len() > 128
        || !instance
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err("Invalid server identity for the playback queue.".into());
    }
    let dir = dir.join("queues");
    let path = dir.join(format!("{instance}.json"));
    let state: SavedQueue = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            log::warn!("Could not restore playback queue: {e}");
            SavedQueue::default()
        }),
        Err(e) if e.kind() == ErrorKind::NotFound => SavedQueue::default(),
        Err(e) => return Err(format!("Could not read playback queue: {e}")),
    };
    player
        .restore_queue(
            state.tracks,
            state.index,
            Box::new(move |tracks, index| {
                let save = || -> std::io::Result<()> {
                    #[derive(Serialize)]
                    struct Snapshot<'a> {
                        tracks: &'a [Track],
                        index: Option<usize>,
                    }
                    fs::create_dir_all(&dir)?;
                    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
                    // 合并序列化产生的零碎写入，确认缓冲区写入成功后再替换旧快照。
                    {
                        let mut writer = BufWriter::new(file.as_file_mut());
                        serde_json::to_writer(&mut writer, &Snapshot { tracks, index })?;
                        writer.flush()?;
                    }
                    file.persist(&path)?;
                    Ok(())
                };
                if let Err(e) = save() {
                    log::warn!("Could not save playback queue: {e}");
                }
            }),
        )
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use musicfs_player_core::{OriginKind, PlaybackOrigin, Status};

    #[test]
    #[ignore = "large queue persistence benchmark, run in release mode"]
    fn benchmark_queue_persistence() {
        use std::time::{Duration, Instant};

        let dir = tempfile::tempdir().unwrap();
        for len in [1_000, 10_000] {
            let tracks: Vec<Track> = (0..len)
                .map(|i| {
                    serde_json::from_value(serde_json::json!({
                        "id": i.to_string(), "title": format!("Song {i}"), "artists": ["Band"]
                    }))
                    .unwrap()
                })
                .collect();
            let mut samples = [Duration::ZERO; 5];
            for (sample, elapsed) in samples.iter_mut().enumerate() {
                let instance = format!("test-{len}-{sample}");
                let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
                attach(&player, &instance, dir.path()).unwrap();
                let batch = tracks.clone();
                let start = Instant::now();
                player.enqueue_many(batch).unwrap();
                *elapsed = start.elapsed();
                let path = dir.path().join("queues").join(format!("{instance}.json"));
                let saved: SavedQueue = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                assert_eq!(saved.index, Some(0));
                assert!(saved
                    .tracks
                    .iter()
                    .map(|t| &t.id)
                    .eq(tracks.iter().map(|t| &t.id)));
            }
            samples.sort_unstable();
            println!(
                "enqueue_and_save tracks={len} samples={} median_us={} min_us={} max_us={}",
                samples.len(),
                samples[samples.len() / 2].as_micros(),
                samples[0].as_micros(),
                samples[samples.len() - 1].as_micros()
            );
        }
    }

    #[test]
    fn cue_tracks_and_selected_index_survive_disk_restore_alongside_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            let player = Player::new(|_| Err("No device in test".into())).unwrap();
            attach(&player, "cue", dir.path()).unwrap();
            player
        };
        let file: Track = serde_json::from_value(serde_json::json!({
            "id":"audio","sourceOnly":true,"sourceTrackId":"src","title":"File","artists":[]
        }))
        .unwrap();
        let mut first = file.clone();
        first.cue = Some(musicfs_player_core::CueRange {
            start_frames: 0,
            end_frames: Some(225),
        });
        let mut last = file.clone();
        last.cue = Some(musicfs_player_core::CueRange {
            start_frames: 225,
            end_frames: None,
        });
        let player = open();
        player
            .set_queue(vec![file, first.clone(), last.clone(), last.clone()], 3)
            .unwrap();
        drop(player);
        let restored = open().snapshot().unwrap();
        assert_eq!(restored.status, Status::Idle);
        assert_eq!(restored.index, Some(2));
        assert_eq!(restored.queue.len(), 3);
        assert_eq!(restored.queue[0].cue, None);
        assert_eq!(restored.queue[1].cue, first.cue);
        assert_eq!(restored.queue[2].cue, last.cue);
    }

    #[test]
    fn queue_and_origins_are_restored_from_disk_without_playing_or_sharing_between_servers() {
        let dir = tempfile::tempdir().unwrap();
        let open = |server| {
            let player =
                Player::new(|_| panic!("Restored queue started without user input")).unwrap();
            attach(&player, server, dir.path()).unwrap();
            player
        };
        let player = open("first-server");
        let origin = PlaybackOrigin::named(OriginKind::Artist, "credit-id", "Artist");
        let track: Track =
            serde_json::from_value(serde_json::json!({"id":"song","title":"Song","artists":[]}))
                .unwrap();
        player.enqueue(track.clone().from_origin(&origin)).unwrap();
        let mut version = track.clone();
        version.forced_source_track_id = Some("alternate".into());
        player.play_next(version).unwrap();
        drop(player);
        let restored = open("first-server").snapshot().unwrap();
        assert_eq!(restored.status, Status::Idle);
        assert_eq!(restored.queue.len(), 2);
        assert_eq!(restored.queue[0].playback_origin.as_ref(), Some(&origin));
        assert!(restored.queue[1].playback_origin.is_none());
        assert_eq!(
            restored.queue[1].forced_source_track_id.as_deref(),
            Some("alternate")
        );
        assert!(open("other-server").snapshot().unwrap().queue.is_empty());
    }
}
