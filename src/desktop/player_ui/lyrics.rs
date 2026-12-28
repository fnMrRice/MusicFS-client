use musicfs_player_core::CueRange;
use std::sync::Arc;
use std::time::Duration;

pub enum Lyrics {
    Empty,
    Plain(String),
    Timed(Vec<Line>),
}

pub struct Line {
    pub time_ms: u64,
    pub parts: Vec<Arc<str>>,
}

fn timestamp(tag: &str) -> Option<u64> {
    let (minutes, seconds) = tag.split_once(':')?;
    if minutes.is_empty() || minutes.len() > 3 || !minutes.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (seconds, fraction) = seconds.split_once(['.', ':']).unwrap_or((seconds, ""));
    if seconds.len() != 2
        || !seconds.bytes().all(|c| c.is_ascii_digit())
        || fraction.len() > 3
        || !fraction.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let seconds: u64 = seconds.parse().ok()?;
    if seconds >= 60 {
        return None;
    }
    let ms = fraction.parse::<u64>().unwrap_or(0) * 10u64.pow((3 - fraction.len()) as u32);
    Some((minutes.parse::<u64>().ok()? * 60 + seconds) * 1000 + ms)
}

impl Lyrics {
    // 歌词按源文件保存，分段播放时将区间内的时间戳改到曲内时间轴。
    pub fn for_cue(self, cue: Option<CueRange>) -> Self {
        let Some(cue) = cue else { return self };
        let Self::Timed(mut lines) = self else {
            return self;
        };
        let start = cue.start_ms();
        let end = cue.end_frames.map(|frame| u64::from(frame) * 1000 / 75);
        lines.retain_mut(|line| {
            if line.time_ms < start || end.is_some_and(|end| line.time_ms >= end) {
                return false;
            }
            line.time_ms -= start;
            true
        });
        if lines.is_empty() {
            Self::Empty
        } else {
            Self::Timed(lines)
        }
    }

    pub fn parse(raw: Option<String>) -> Self {
        let Some(raw) = raw.filter(|text| !text.trim().is_empty()) else {
            return Self::Empty;
        };
        let offset = raw
            .lines()
            .find_map(|line| {
                let tag = line
                    .trim()
                    .trim_start_matches('\u{feff}')
                    .strip_prefix('[')?
                    .strip_suffix(']')?;
                let (key, value) = tag.split_once(':')?;
                key.eq_ignore_ascii_case("offset")
                    .then(|| value.trim().parse::<i64>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        let mut values = Vec::new();
        for line in raw.lines() {
            let mut text = line.trim().trim_start_matches('\u{feff}');
            let mut times = Vec::new();
            while let Some((tag, rest)) = text.strip_prefix('[').and_then(|s| s.split_once(']')) {
                let Some(ms) = timestamp(tag) else { break };
                times.push(ms.saturating_add_signed(offset.saturating_neg()));
                text = rest;
            }
            if !times.is_empty() {
                // 多时间戳共享同一段文字；同一行重复标记不应成倍扩大歌词内存。
                times.sort_unstable();
                times.dedup();
                let text: Arc<str> = text.trim().into();
                values.extend(times.into_iter().map(|time_ms| (time_ms, text.clone())));
            }
        }
        if values.is_empty() {
            return Self::Plain(raw);
        }
        values.sort_by_key(|(time_ms, _)| *time_ms);
        let mut lines: Vec<Line> = Vec::new();
        for (time_ms, text) in values {
            if lines.last().is_none_or(|line| line.time_ms != time_ms) {
                lines.push(Line {
                    time_ms,
                    parts: Vec::new(),
                });
            }
            if !text.is_empty() {
                lines.last_mut().unwrap().parts.push(text);
            }
        }
        Self::Timed(lines)
    }
}

pub fn time(ms: u64) -> String {
    let seconds = Duration::from_millis(ms).as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offsets_repeated_tags_and_translations_use_the_output_clock() {
        let source = "[offset:+250]\r\n[ar:Example]\n[00:01.5][00:05.050]First\n[00:01.500]Translation\n[00:03:20]";
        let Lyrics::Timed(lines) = Lyrics::parse(Some(source.into())) else {
            panic!("Expected timed lyrics")
        };
        assert_eq!(
            lines.iter().map(|l| l.time_ms).collect::<Vec<_>>(),
            [1250, 2950, 4800]
        );
        assert_eq!(
            lines[0]
                .parts
                .iter()
                .map(AsRef::as_ref)
                .collect::<Vec<&str>>(),
            ["First", "Translation"]
        );
        assert!(lines[1].parts.is_empty());
        assert!(Arc::ptr_eq(&lines[0].parts[0], &lines[2].parts[0]));
        assert_eq!(lines.partition_point(|l| l.time_ms <= 1250), 1);
    }
    #[test]
    fn cue_lyrics_move_to_track_time_and_exclude_adjacent_tracks() {
        let raw = "[00:00]Previous\n[00:01]Current\n[00:02.50]Last\n[00:03]Next";
        let cue = CueRange {
            start_frames: 75,
            end_frames: Some(225),
        };
        let Lyrics::Timed(lines) = Lyrics::parse(Some(raw.into())).for_cue(Some(cue)) else {
            panic!("Expected timed lyrics")
        };
        assert_eq!(
            lines.iter().map(|l| l.time_ms).collect::<Vec<_>>(),
            [0, 1500]
        );
        assert_eq!(lines[0].parts[0].as_ref(), "Current");
    }
    #[test]
    fn untimed_text_and_missing_lyrics_are_distinct() {
        assert!(matches!(
            Lyrics::parse(Some("[00:99]Verse".into())),
            Lyrics::Plain(_)
        ));
        assert!(matches!(Lyrics::parse(None), Lyrics::Empty));
    }
}
