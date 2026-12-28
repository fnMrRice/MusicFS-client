use super::{Actor, PlayerCommand, QueueOrder, Track};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

fn distinct(tracks: Vec<Track>) -> Result<Vec<Track>, String> {
    let mut seen = HashSet::new();
    let mut unique = Vec::with_capacity(tracks.len());
    for track in tracks {
        if track.id.is_empty() {
            return Err("Missing track identifier.".into());
        }
        let (id, version, cue) = track.queue_key();
        if cue.is_some_and(|range| {
            !range.is_valid() || !track.source_only || version.is_none_or(str::is_empty)
        }) {
            return Err("Invalid CUE queue entry.".into());
        }
        if seen.insert((id.to_owned(), version.map(str::to_owned), cue)) {
            unique.push(track);
        }
    }
    Ok(unique)
}

impl Actor {
    pub(super) fn play_track(&mut self, track: Track) -> Result<(), String> {
        if let Some(index) = self
            .state
            .queue
            .iter()
            .position(|it| it.queue_key() == track.queue_key())
        {
            if track.playback_origin.is_some() {
                Arc::make_mut(&mut self.state.queue)[index] = track;
            }
            return self.select(index);
        }
        let index = self.state.queue.len();
        // 紧接着会切换到新曲，避免为旧曲再打开一次包含新曲的连续流。
        self.insert_tracks(vec![track], false)?;
        self.select(index)
    }

    pub(super) fn replace_queue(&mut self, tracks: Vec<Track>, start: usize) -> Result<(), String> {
        if tracks.is_empty() {
            return self.command(PlayerCommand::Clear);
        }
        let target = tracks.get(start).ok_or("Queue index is out of range.")?;
        let (id, version, cue) = target.queue_key();
        let selected = (id.to_owned(), version.map(str::to_owned));
        let queue = distinct(tracks)?;
        let start = queue
            .iter()
            .position(|t| t.queue_key() == (&selected.0, selected.1.as_deref(), cue))
            .unwrap();
        self.state.queue = Arc::new(queue);
        self.state.index = Some(start);
        self.order = QueueOrder::default();
        self.order.reset_shuffle(&self.state);
        self.start(start, false)
    }

    pub(super) fn enqueue(&mut self, tracks: Vec<Track>, next: bool) -> Result<(), String> {
        self.insert_tracks(tracks, next)?;
        self.reconcile_sequence()
    }

    fn insert_tracks(&mut self, tracks: Vec<Track>, next: bool) -> Result<(), String> {
        let mut tracks = distinct(tracks)?;
        if tracks.is_empty() {
            return Ok(());
        }
        if next && self.state.index.is_some() {
            self.insert_next(tracks);
        } else {
            let seen: HashSet<_> = self.state.queue.iter().map(Track::queue_key).collect();
            tracks.retain(|t| !seen.contains(&t.queue_key()));
            if tracks.is_empty() {
                return Ok(());
            }
            self.order.append(tracks.len(), next, &self.state);
            Arc::make_mut(&mut self.state.queue).extend(tracks);
            if self.state.index.is_none() {
                self.order.select(0, &self.state);
                self.state.index = Some(0);
                self.state.duration_ms = self.state.queue[0].duration_ms;
            }
        }
        Ok(())
    }

    pub(super) fn remove_track(&mut self, index: usize) -> Result<(), String> {
        if index >= self.state.queue.len() {
            return Err("Queue index is out of range.".into());
        }
        if self.state.queue.len() == 1 {
            return self.command(PlayerCommand::Clear);
        }
        let current = self.state.index;
        let playing = matches!(
            self.state.status,
            crate::Status::Playing | crate::Status::Loading
        );
        Arc::make_mut(&mut self.state.queue).remove(index);
        let replacement = (current == Some(index)).then(|| index.min(self.state.queue.len() - 1));
        self.order.remove(index, replacement);
        if let Some(next) = replacement {
            if playing {
                self.start(next, false)?;
            } else {
                self.command(PlayerCommand::Stop)?;
                self.state.index = Some(next);
                self.state.duration_ms = self.state.queue[next].duration_ms;
            }
        } else if current.is_some_and(|i| i > index) {
            self.state.index = current.map(|i| i - 1);
        }
        self.reconcile_sequence()
    }

    fn insert_next(&mut self, mut tracks: Vec<Track>) {
        let current = self.state.index.unwrap();
        if let Some(item) = tracks.iter().find(|t| {
            t.queue_key() == self.state.queue[current].queue_key() && t.playback_origin.is_some()
        }) {
            Arc::make_mut(&mut self.state.queue)[current] = item.clone();
        }
        let old = &self.state.queue;
        tracks.retain(|t| t.queue_key() != old[current].queue_key());
        if tracks.is_empty() {
            return;
        }
        let moving: HashSet<_> = tracks.iter().map(Track::queue_key).collect();
        let kept = |t: &&Track| !moving.contains(&t.queue_key());
        let mut queue: Vec<_> = old[..=current].iter().filter(kept).cloned().collect();
        let at = queue.len();
        let tail: Vec<_> = old[current + 1..].iter().filter(kept).cloned().collect();
        let count = tracks.len();
        queue.extend(tracks);
        queue.extend(tail);

        // 插队只改变队列位置；当前解码、随机播放历史和已有优先项保持对同一条目的引用。
        let positions: HashMap<_, _> = queue
            .iter()
            .enumerate()
            .map(|(i, t)| (t.queue_key(), i))
            .collect();
        let positions: Vec<_> = old.iter().map(|t| positions[&t.queue_key()]).collect();
        self.order.move_next(&positions, at..at + count);
        self.state.index = Some(positions[current]);
        self.state.queue = Arc::new(queue);
    }
}
