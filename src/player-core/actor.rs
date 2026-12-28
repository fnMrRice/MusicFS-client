mod commands;
mod queue;
mod sequence;

use crate::decode::{Event, Lifecycle, Worker};
use crate::output::Output;
use crate::queue_order::QueueOrder;
use crate::{
    FadeSettings, Operation, PlaybackMode, PlayerCommand, PlayerSnapshot, Presentation, Request,
    Status, Track,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

#[cfg(test)]
#[path = "../../tests/native/fades.rs"]
mod fade_tests;

#[cfg(test)]
#[path = "../../tests/native/active_format.rs"]
mod active_format_tests;

#[cfg(test)]
#[path = "../../tests/native/playback_order.rs"]
mod playback_order_tests;

#[cfg(test)]
#[path = "../../tests/native/cue_continuous.rs"]
mod cue_continuous;

pub fn run(receiver: Receiver<Request>, decoder: Worker) {
    let mut player = Actor::new(decoder);
    let mut saved = (
        std::sync::Arc::downgrade(&player.state.queue),
        player.state.index,
    );
    loop {
        let request = receiver.recv_timeout(Duration::from_millis(30));
        // 命令到达前可能已跨越一处或多处 CUE 分界，先按最新输出时钟更新当前曲目。
        player.poll();
        player.save_queue(&mut saved);
        match request {
            Ok(Request::Full(op, reply)) => {
                let result = player.apply(op).map(|_| player.snapshot());
                player.save_queue(&mut saved);
                let _ = reply.send(result);
            }
            Ok(Request::Presentation(reply)) => {
                let _ = reply.send(player.presentation());
            }
            Err(RecvTimeoutError::Timeout) => (),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    player.stop_output();
}

struct Actor {
    instance: u64,
    observe_queue: Option<crate::QueueObserver>,
    state: PlayerSnapshot,
    order: QueueOrder,
    decoder: Worker,
    generation: u64,
    presentation_generation: u64,
    sequence: Option<sequence::CueSequence>,
    revision: u64,
    seeks: Option<Sender<(u64, u64)>>,
    lifecycle: Option<Lifecycle>,
    output: Output,
    output_device: Option<String>,
    fades: FadeSettings,
    fade_in_ms: u64,
    paused: bool,
    processing: crate::audio::Processing,
}

impl Actor {
    fn new(decoder: Worker) -> Self {
        static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);
        Self {
            instance: NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed),
            observe_queue: None,
            state: PlayerSnapshot::default(),
            order: QueueOrder::default(),
            decoder,
            generation: 0,
            presentation_generation: 0,
            sequence: None,
            revision: 0,
            seeks: None,
            lifecycle: None,
            output: Output::default(),
            output_device: None,
            fades: FadeSettings::default(),
            fade_in_ms: 0,
            paused: false,
            processing: Default::default(),
        }
    }
    fn snapshot(&self) -> PlayerSnapshot {
        PlayerSnapshot {
            can_next: self.order.can_next(&self.state),
            can_previous: self.order.can_previous(&self.state),
            ..self.state.clone()
        }
    }

    fn presentation(&self) -> Presentation {
        let track = self.state.index.and_then(|i| self.state.queue.get(i));
        Presentation {
            instance: self.instance,
            generation: self.presentation_generation,
            title: track.map(|t| t.title.clone()),
            artists: track.map(|t| t.artists.clone()).unwrap_or_default(),
            source_id: self.state.active_source_track_id.clone(),
            cue: track.and_then(|t| t.cue),
            status: self.state.status,
            position_ms: self.state.position_ms,
            duration_ms: self.state.duration_ms,
            has_next: self.order.can_next(&self.state),
            has_previous: self.order.can_previous(&self.state),
            error: self.state.error.clone(),
        }
    }
    fn track_tail_ms(&self) -> u64 {
        let repeats_on_end = self.state.index.is_some()
            && matches!(
                self.state.playback_mode,
                PlaybackMode::RepeatOne | PlaybackMode::Shuffle
            );
        let remaining = self
            .sequence
            .as_ref()
            .map_or(0, |s| s.remaining().len() - 1);
        if repeats_on_end || self.order.can_next_after(&self.state, remaining) {
            self.fades.duration(self.fades.track_ms)
        } else {
            0
        }
    }
    fn update_track_tail(&self) {
        if let Some(clock) = &self.output.clock {
            clock
                .fades
                .track_tail_ms
                .store(self.track_tail_ms(), Ordering::Release);
        }
    }
    fn apply(&mut self, op: Operation) -> Result<(), String> {
        match op {
            Operation::Restore(tracks, index, observer) => {
                if self.observe_queue.is_some() || !self.state.queue.is_empty() {
                    return Err("Queue is already initialized.".into());
                }
                self.enqueue(tracks, false)?;
                if let Some(i) = index.filter(|i| *i < self.state.queue.len()) {
                    self.state.index = Some(i);
                    // 恢复时使用保存的位置开启新一轮，入队时临时选中的第一首仍可抽取。
                    self.order.reset_shuffle(&self.state);
                    self.state.duration_ms = self.state.queue[i].duration_ms;
                }
                self.observe_queue = Some(observer);
                Ok(())
            }
            Operation::Snapshot => Ok(()),
            Operation::PlayTrack(track) => self.play_track(track),
            Operation::Enqueue { tracks, next } => self.enqueue(tracks, next),
            Operation::Queue(tracks, start) => self.replace_queue(tracks, start),
            Operation::Command(command) => self.command(command),
        }
    }

    fn save_queue(&self, saved: &mut (std::sync::Weak<Vec<Track>>, Option<usize>)) {
        if let Some(save) = &self.observe_queue {
            let current = std::sync::Arc::downgrade(&self.state.queue);
            if !saved.0.ptr_eq(&current) || saved.1 != self.state.index {
                save(&self.state.queue, self.state.index);
                *saved = (current, self.state.index);
            }
        }
    }
    fn stop_output(&mut self) {
        self.reset_media(false, 0);
    }

    fn reset_media(&mut self, drain_tail: bool, fade_ms: u64) {
        self.output.detach(fade_ms);
        self.state.output = Default::default();
        self.generation = self.decoder.cancel();
        self.presentation_generation += 1;
        self.sequence = None;
        self.seeks = None;
        if !drain_tail && fade_ms == 0 {
            self.output = Output::default();
        }
        self.fade_in_ms = fade_ms;
        self.lifecycle = None;
        self.state.seekable = false;
        self.state.seek_range_ms = None;
        self.state.active_source_track_id = None;
        self.state.active_format = None;
        self.paused = false;
    }

    fn select(&mut self, index: usize) -> Result<(), String> {
        if index >= self.state.queue.len() {
            return Err("Queue index is out of range.".into());
        }
        self.order.select(index, &self.state);
        self.start(index, false)
    }

    fn play(&mut self) -> Result<(), String> {
        let index = self.state.index.ok_or("Queue is empty.")?;
        if self.seeks.is_none() {
            return self.start(index, false);
        }
        if self.paused {
            let ms = self.fades.duration(self.fades.pause_ms);
            if self.output.clock.is_none() {
                self.fade_in_ms = ms;
            }
            self.output.resume(ms);
        }
        self.paused = false;
        self.state.status = self.output.status(false);
        Ok(())
    }

    fn pause(&mut self) {
        if self.seeks.is_none() || self.paused {
            return;
        }
        self.paused = true;
        self.output.pause(self.fades.duration(self.fades.pause_ms));
        self.state.status = Status::Paused;
    }

    fn advance(&mut self, ended: bool) -> Result<(), String> {
        self.state.index.ok_or("Queue is empty.")?;
        if let Some(index) = self.order.next(&self.state, ended) {
            return self.start(index, ended);
        }
        if ended {
            // 曲终时保留输出设备，让系统缓冲区内的末尾样本实际播完。
            self.reset_media(true, 0);
            self.state.status = Status::Ended;
        }
        Ok(())
    }

    fn seek(&mut self, position_ms: u64) -> Result<(), String> {
        if !self.state.seekable {
            return Err("This stream does not support seeking.".into());
        }
        let (start, end) = self.state.seek_range_ms.ok_or("No seekable range.")?;
        if !(start..=end).contains(&position_ms) {
            return Err("Position is outside the seekable range.".into());
        }
        let target = if self.lifecycle.as_ref().is_some_and(|l| l.time_restart) {
            position_ms.min(end.saturating_sub(1))
        } else {
            position_ms
        };
        let origin = self.sequence.as_ref().map_or(0, |s| s.origin_ms());
        let revision = self.revision + 1;
        self.seeks
            .as_ref()
            .ok_or("No active playback.")?
            .send((revision, origin + target))
            .map_err(|_| "Decoder is unavailable.")?;
        self.revision = revision;
        self.fade_in_ms = if self.paused {
            0
        } else {
            self.fades.duration(self.fades.seek_ms)
        };
        self.output.detach(self.fade_in_ms);
        self.state.position_ms = target;
        self.state.status = if self.paused {
            Status::Paused
        } else {
            Status::Loading
        };
        Ok(())
    }

    fn fail(&mut self, error: String) {
        self.stop_output();
        self.state.status = Status::Error;
        self.state.error = Some(error);
    }

    fn poll(&mut self) {
        while let Ok((generation, event)) = self.decoder.events.try_recv() {
            if generation == self.generation {
                if let Err(error) = self.handle(event) {
                    self.fail(error);
                }
            }
        }
        if let Err(error) = self.output.poll(self.paused) {
            self.fail(error);
            return;
        }
        let ended = !self.paused && self.output.ended();
        if let Some(clock) = &self.output.clock {
            self.state.status = self.output.status(self.paused);
            let started = clock.started();
            if let Err(error) = self.update_position(clock.position_ms()) {
                self.fail(error);
                return;
            }
            if started {
                if let Some(started) = self.lifecycle.as_mut().and_then(|l| l.started.take()) {
                    started();
                }
            }
        }
        if ended {
            if self
                .sequence
                .as_ref()
                .is_some_and(|s| s.remaining().len() > 1)
            {
                self.fail("CUE stream ended before its last track.".into());
                return;
            }
            if let Err(error) = self.advance(true) {
                self.fail(error);
            }
        }
    }

    fn prepare_output(
        &mut self,
        clock: &crate::pcm::Clock,
        duration_ms: Option<u64>,
        seekable: bool,
    ) -> Result<(), String> {
        self.state.seek_range_ms = self
            .lifecycle
            .as_ref()
            .and_then(|l| l.seek_range_ms)
            .filter(|(start, end)| seekable && start < end);
        self.state.seekable = self.state.seek_range_ms.is_some();
        self.state.duration_ms = duration_ms.or(self.state.duration_ms);
        self.update_position(clock.position_ms())?;
        clock
            .fades
            .incoming_ms
            .store(self.fade_in_ms, Ordering::Relaxed);
        clock
            .fades
            .track_tail_ms
            .store(self.track_tail_ms(), Ordering::Release);
        Ok(())
    }

    fn handle(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Failed(error) => Err(error),
            Event::Opened(lifecycle) => {
                self.state.active_source_track_id = Some(lifecycle.source_id.clone());
                self.state.active_format = Some(lifecycle.format.clone());
                self.lifecycle = Some(lifecycle);
                Ok(())
            }
            Event::Ready {
                revision,
                source,
                clock,
                duration_ms,
                seekable,
            } => {
                if revision != self.revision {
                    return Ok(());
                }
                self.prepare_output(&clock, duration_ms, seekable)?;
                self.output.attach(
                    *source,
                    clock,
                    self.state.volume,
                    self.paused,
                    &self.processing,
                    self.output_device.as_deref(),
                )?;
                self.state.output = self.output.capabilities(&self.processing);
                self.state.status = self.output.status(self.paused);
                Ok(())
            }
        }
    }
}
