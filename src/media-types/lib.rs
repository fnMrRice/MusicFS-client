use serde::{Deserialize, Deserializer, Serialize};

/// CUE 使用每秒 75 帧的源文件时间，含起点、不含终点。省略终点时播放到文件尾。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CueRange {
    pub start_frames: u32,
    #[serde(
        default,
        deserialize_with = "end_frame",
        skip_serializing_if = "Option::is_none"
    )]
    pub end_frames: Option<u32>,
}

fn end_frame<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    u32::deserialize(deserializer).map(Some)
}

impl CueRange {
    pub const LIMIT: u32 = 24 * 60 * 60 * 75;
    pub const MAX_NEXT: usize = 998;

    /// 合并相邻的源文件区间。起点和终点始终用帧表示，避免逐曲取整累积误差。
    pub fn joined(mut self, next: &[Self]) -> Option<Self> {
        if !self.is_valid() || next.len() > Self::MAX_NEXT {
            return None;
        }
        for cue in next {
            if self.end_frames != Some(cue.start_frames) || !cue.is_valid() {
                return None;
            }
            self.end_frames = cue.end_frames;
        }
        Some(self)
    }

    // 省略 cue 表示整轨。显式 null 或无效区间不能退化为整轨。
    pub fn optional<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Self>, D::Error> {
        let cue = Self::deserialize(deserializer)?;
        if !cue.is_valid() {
            return Err(serde::de::Error::custom("Invalid CUE segment."));
        }
        Ok(Some(cue))
    }

    pub fn is_valid(self) -> bool {
        self.start_frames < Self::LIMIT
            && self
                .end_frames
                .is_none_or(|end| end > self.start_frames && end <= Self::LIMIT)
    }

    pub fn start_ms(self) -> u64 {
        u64::from(self.start_frames) * 1000 / 75
    }

    // 入队前估算曲长，播放时以服务端确认的曲内时间范围为准。
    pub fn duration_ms(self, full_ms: Option<u64>) -> Option<u64> {
        if !self.is_valid() {
            return None;
        }
        match self.end_frames {
            Some(end) => Some((u64::from(end - self.start_frames) * 1000).div_ceil(75)),
            None => full_ms?.checked_sub(self.start_ms()).filter(|n| *n > 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CueRange;

    #[test]
    fn join_cue_ranges_requires_adjacent_frames_and_at_most_999_tracks() {
        let cue = |start| CueRange {
            start_frames: start,
            end_frames: Some(start + 1),
        };
        let first = cue(1);
        assert_eq!(first.joined(&[]), Some(first));
        assert_eq!(
            first.joined(&[cue(2), cue(3)]).unwrap().duration_ms(None),
            Some(40)
        );
        assert!(first.joined(&[cue(3)]).is_none());
        assert!(first.joined(&[cue(1)]).is_none());
        let last = CueRange {
            start_frames: 2,
            end_frames: None,
        };
        assert_eq!(first.joined(&[last]).unwrap().end_frames, None);
        assert!(first.joined(&[last, cue(3)]).is_none());
        let rest = (2..=1000).map(cue).collect::<Vec<_>>();
        assert!(first.joined(&rest[..998]).is_some());
        assert!(first.joined(&rest).is_none());
    }

    #[test]
    fn cue_rounds_the_track_length_up_once_and_allows_an_open_final_range() {
        let cue = CueRange {
            start_frames: 1,
            end_frames: Some(2),
        };
        assert_eq!(cue.duration_ms(None), Some(14));
        let tail = CueRange {
            end_frames: None,
            ..cue
        };
        assert_eq!(tail.duration_ms(Some(100)), Some(87));
        assert_eq!(tail.duration_ms(Some(13)), None);
        assert_eq!(tail.duration_ms(None), None);
    }
}
