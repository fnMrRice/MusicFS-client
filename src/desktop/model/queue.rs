use musicfs_player_core::{Player, Track};
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};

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
                    serde_json::to_writer(file.as_file_mut(), &Snapshot { tracks, index })?;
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
