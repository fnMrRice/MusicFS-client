use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub const FADE_MS: u64 = 300;
pub const MAX_FADE_MS: u64 = 2000;

// 等待解码或旧曲淡出时，用户仍可独立修改切歌、定位和暂停设置。
#[derive(Clone, Copy)]
pub enum Transition {
    Immediate,
    Track,
    Seek,
    Resume,
}

impl Transition {
    pub fn duration(self, settings: crate::FadeSettings) -> u64 {
        settings.duration(match self {
            Self::Immediate => 0,
            Self::Track => settings.track_ms,
            Self::Seek => settings.seek_ms,
            Self::Resume => settings.pause_ms,
        })
    }
}

// 生产者发布可用样本数；设备线程按音频帧计算增益，所有声道同步变化。
#[derive(Default)]
pub struct FadeControl {
    pub incoming_ms: AtomicU64,
    pub track_ms: AtomicU64,
    pub written: AtomicU64,
    pub finished: AtomicBool,
    pub track_tail_ms: AtomicU64,
    pub retiring_ms: AtomicU64,
    pub retiring_end: AtomicU64,
    pub cancelled: AtomicBool,
}

impl FadeControl {
    pub fn configure(&self, settings: crate::FadeSettings, tail_ms: u64) {
        self.track_ms
            .store(Transition::Track.duration(settings), Ordering::Release);
        self.track_tail_ms.store(tail_ms, Ordering::Release);
    }
}

pub struct Envelope {
    pub control: Arc<FadeControl>,
    rate: u32,
    origin: u64,
    boundaries: Vec<u64>,
    index: usize,
    estimated_end: Option<u64>,
    natural_length: Option<(u64, u64)>,
    manual: Option<(u64, u64, f32)>,
}

impl Envelope {
    pub fn new(rate: u32, control: Arc<FadeControl>) -> Self {
        Self {
            control,
            rate,
            origin: 0,
            boundaries: Vec::new(),
            index: 0,
            estimated_end: None,
            natural_length: None,
            manual: None,
        }
    }

    // 解码线程提前计算各分界。设备线程只跟随已消费的 PCM 帧，既不分配也不依赖界面轮询。
    pub fn timeline(
        &mut self,
        request: &crate::PlaybackRequest,
        origin_ms: u64,
        duration_ms: Option<u64>,
    ) {
        let rate = u64::from(self.rate);
        let at_ms = |ms: u64| ms.saturating_mul(rate) / 1000;
        self.origin = at_ms(origin_ms);
        self.estimated_end = duration_ms.map(at_ms);
        if let Some(first) = request.track.cue {
            let at_cue =
                |frame: u32| u64::from(frame.saturating_sub(first.start_frames)) * rate / 75;
            self.boundaries = request
                .cue_next
                .iter()
                .map(|c| at_cue(c.start_frames))
                .collect();
            let last = request.cue_next.last().unwrap_or(&first);
            if let Some(end) = last.end_frames {
                self.estimated_end = Some(at_cue(end));
            }
            self.index = self.boundaries.partition_point(|&end| end <= self.origin);
        }
    }

    pub fn gain(&mut self, frame: u64, channels: u16) -> Option<f32> {
        let absolute = self.origin + frame;
        while self
            .boundaries
            .get(self.index)
            .is_some_and(|&end| absolute >= end)
        {
            self.index += 1;
        }
        let start = if self.index == 0 {
            0
        } else {
            self.boundaries[self.index - 1]
        };
        let boundary = self.boundaries.get(self.index).copied();
        let written = || self.control.written.load(Ordering::Acquire) / u64::from(channels);
        let finished = boundary.is_none() && self.control.finished.load(Ordering::Acquire);
        let end = if finished {
            Some(self.origin + written())
        } else {
            boundary.or(self.estimated_end)
        };
        let half = end.map_or(u64::MAX, |end| end.saturating_sub(start) / 2);
        let frames = |ms: u64| (u64::from(self.rate) * ms / 1000).min(half);
        let track = frames(self.control.track_ms.load(Ordering::Relaxed));
        let mut gain = 1.0_f32;
        // 定位或换流的淡入只作用于当前曲目，不跨过下一个 CUE 分界。
        if start <= self.origin {
            let incoming = frames(self.control.incoming_ms.load(Ordering::Relaxed));
            gain = incoming_gain(
                frame,
                incoming.min(end.unwrap_or(u64::MAX).saturating_sub(self.origin)),
            );
        }
        if self.index > 0 {
            gain = gain.min(incoming_gain(absolute - start, track));
        }
        if let Some(end) = boundary {
            gain = gain.min(remaining_gain(end - absolute, track));
        }
        let tail_ms = self.control.track_tail_ms.load(Ordering::Relaxed);
        if tail_ms != 0 && finished {
            // 解码到文件末尾才使用真实样本数，时长估算误差不会提前静音。
            let left = written().saturating_sub(frame);
            let (configured, length) = self.natural_length.get_or_insert((0, 0));
            if *configured != tail_ms {
                *configured = tail_ms;
                *length = left.min(frames(tail_ms));
            }
            gain = gain.min(remaining_gain(left, *length));
        } else {
            self.natural_length = None;
        }
        let retiring_ms = self.control.retiring_ms.load(Ordering::Acquire);
        if retiring_ms != 0 {
            let (start, length, initial) = *self.manual.get_or_insert_with(|| {
                // 解码线程可能已经预读了下一首 CUE。旧流只能输出当前分段的剩余样本。
                let available = self
                    .control
                    .retiring_end
                    .load(Ordering::Relaxed)
                    .saturating_sub(frame);
                (
                    frame,
                    written()
                        .saturating_sub(frame)
                        .min(frames(retiring_ms))
                        .min(available),
                    gain,
                )
            });
            let left = length.saturating_sub(frame - start);
            if left == 0 {
                return None;
            }
            gain = gain.min(initial * remaining_gain(left, length));
        }
        Some(gain)
    }
}

fn incoming_gain(elapsed: u64, length: u64) -> f32 {
    if elapsed >= length.saturating_sub(1) {
        1.0
    } else {
        elapsed as f32 / (length - 1) as f32
    }
}

fn remaining_gain(left: u64, length: u64) -> f32 {
    if left >= length || length < 2 {
        1.0
    } else {
        left.saturating_sub(1) as f32 / (length - 1) as f32
    }
}
