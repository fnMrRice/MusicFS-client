use super::{Actor, PlaybackMode, Status, Transition};
use crate::{CueRange, PlaybackRequest};

/// 队列始终保留独立曲目。一次播放只记录同一来源的连续区间，避免持有整份队列快照。
pub(super) struct CueSequence {
    cues: Vec<CueRange>,
    current: usize,
}

impl CueSequence {
    fn plan(actor: &Actor, index: usize) -> Option<Self> {
        let state = &actor.state;
        let track = state.queue.get(index)?;
        let first = track.cue?;
        let mut cues = vec![first];
        if matches!(
            state.playback_mode,
            PlaybackMode::Sequence | PlaybackMode::RepeatAll
        ) {
            let mut end = first.end_frames;
            for next in state.queue[index + 1..].iter().take(CueRange::MAX_NEXT) {
                let Some(cue) = next.cue else { break };
                if end != Some(cue.start_frames)
                    || track.source_track_id != next.source_track_id
                    || !actor.order.follows(index, cues.len())
                {
                    break;
                }
                cues.push(cue);
                end = cue.end_frames;
            }
        }
        Some(Self { cues, current: 0 })
    }

    pub(super) fn remaining(&self) -> &[CueRange] {
        &self.cues[self.current..]
    }

    // 所有分界都从会话首帧换算，不能累加逐曲向上取整的毫秒数。
    fn offset(&self, index: usize) -> u64 {
        let frames = self.cues[index].start_frames - self.cues[0].start_frames;
        (u64::from(frames) * 1000).div_ceil(75)
    }

    pub(super) fn origin_ms(&self) -> u64 {
        self.offset(self.current)
    }

    fn next_boundary(&self) -> Option<u64> {
        (self.current + 1 < self.cues.len()).then(|| self.offset(self.current + 1))
    }
}

impl Actor {
    pub(super) fn detach(&mut self, transition: Transition) {
        // 有预读时，手动切歌或定位的旧输出最多播放到当前曲目的终点。
        let end = self.sequence.as_ref().and_then(|run| {
            run.remaining()
                .get(1)
                .map(|next| next.start_frames - run.cues[0].start_frames)
        });
        self.output.detach(transition, self.fades, end);
        self.fade_in = transition;
    }

    pub(super) fn start(&mut self, index: usize, drain_tail: bool) -> Result<(), String> {
        let fade = if self.seeks.is_some() {
            Transition::Track
        } else {
            Transition::Immediate
        };
        self.load_track(index, drain_tail, fade, 0, false)
    }

    fn load_track(
        &mut self,
        index: usize,
        drain_tail: bool,
        fade: Transition,
        position_ms: u64,
        paused: bool,
    ) -> Result<(), String> {
        let track = self
            .state
            .queue
            .get(index)
            .ok_or("Queue index is out of range.")?
            .clone();
        let mut request = PlaybackRequest::from(track);
        let sequence = CueSequence::plan(self, index);
        if let Some(run) = &sequence {
            request.cue_next.extend_from_slice(&run.cues[1..]);
        }
        self.reset_media(drain_tail, fade);
        self.sequence = sequence;
        self.revision = 0;
        self.paused = paused;
        self.state.index = Some(index);
        self.state.duration_ms = request.track.duration_ms;
        self.state.position_ms = position_ms;
        request.position_ms = position_ms;
        self.state.status = if paused {
            Status::Paused
        } else {
            Status::Loading
        };
        self.state.error = None;
        match self.decoder.load(self.generation, request) {
            Ok(seeks) => {
                self.seeks = Some(seeks);
                Ok(())
            }
            Err(error) => {
                self.fail(error.clone());
                Err(error)
            }
        }
    }

    /// 删除已播放的前缀无需换流。后续区间改变时，丢弃预读样本，按当前曲内位置重新打开。
    pub(super) fn reconcile_sequence(&mut self) -> Result<(), String> {
        if let (Some(active), Some(index)) = (&self.sequence, self.state.index) {
            let desired = CueSequence::plan(self, index);
            if desired
                .as_ref()
                .is_none_or(|s| s.remaining() != active.remaining())
            {
                let position = self
                    .state
                    .duration_ms
                    .map_or(self.state.position_ms, |duration| {
                        self.state.position_ms.min(duration.saturating_sub(1))
                    });
                return self.load_track(index, false, Transition::Immediate, position, self.paused);
            }
        }
        self.update_track_tail();
        Ok(())
    }

    /// 只由设备已消费的样本推进曲目，解码预读和队列保存都不触发换流。
    pub(super) fn update_position(&mut self, position_ms: u64) -> Result<(), String> {
        let range = self
            .lifecycle
            .as_ref()
            .filter(|l| l.time_restart)
            .and_then(|l| l.seek_range_ms);
        let Some(run) = &mut self.sequence else {
            self.state.position_ms = range.map_or(position_ms, |(_, end)| position_ms.min(end));
            return Ok(());
        };
        let Some((0, total_ms)) = range else {
            return Err("Missing CUE playback timeline.".into());
        };
        while run
            .next_boundary()
            .is_some_and(|boundary| position_ms >= boundary)
        {
            let previous = self.state.index.ok_or("No active CUE track.")?;
            let next = self.order.next(&self.state, true);
            if next != Some(previous + 1) {
                return Err("CUE queue changed during playback.".into());
            }
            run.current += 1;
            self.state.index = next;
            // 界面按逻辑曲目刷新歌词与高亮，解码代次、音源和输出设备保持不变。
            self.presentation_generation += 1;
        }
        let origin = run.origin_ms();
        let end = run.next_boundary().unwrap_or(total_ms);
        if end <= origin || end > total_ms || position_ms < origin {
            return Err("Invalid CUE playback timeline.".into());
        }
        let duration = end - origin;
        self.state.duration_ms = Some(duration);
        self.state.position_ms = (position_ms - origin).min(duration);
        self.state.seek_range_ms = self.state.seekable.then_some((0, duration));
        Ok(())
    }
}
