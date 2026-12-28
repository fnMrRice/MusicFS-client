mod actor;
mod origin;
pub use origin::{OriginKind, PlaybackOrigin};
pub mod audio;
mod decode;
mod devices;
mod fade;
mod filters;
mod level;
mod output;
mod pause;
mod pcm;
mod processing;
mod queue_order;
mod routing;
pub use devices::{device_channels, output_devices, OutputDeviceInfo};
pub use musicfs_media_types::CueRange;
pub use queue_order::PlaybackMode;

#[cfg(test)]
#[path = "../../tests/native/player.rs"]
mod tests;

use serde::{Deserialize, Serialize};
use std::io::{Read, Seek};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread;

pub const SUPPORTED_MIMES: &[&str] = &["audio/mpeg", "audio/flac", "audio/wav", "audio/x-wav"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct FadeSettings {
    pub enabled: bool,
    pub track_ms: u64,
    pub pause_ms: u64,
    pub seek_ms: u64,
}

impl Default for FadeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            track_ms: fade::FADE_MS,
            pause_ms: fade::FADE_MS,
            seek_ms: fade::FADE_MS,
        }
    }
}

impl FadeSettings {
    pub fn normalize(&mut self) {
        self.track_ms = self.track_ms.min(fade::MAX_FADE_MS);
        self.pause_ms = self.pause_ms.min(fade::MAX_FADE_MS);
        self.seek_ms = self.seek_ms.min(fade::MAX_FADE_MS);
    }

    fn duration(self, millis: u64) -> u64 {
        if self.enabled {
            millis
        } else {
            0
        }
    }
}

pub trait AudioReader: Read + Seek + Send + Sync + 'static {}
impl<T: Read + Seek + Send + Sync + 'static> AudioReader for T {}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackFormat {
    pub codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub bitrate_bps: Option<u32>,
}

/// 解码线程串行申请新尝试。读取器从本次会话的目标时间开始，连续分曲以首曲起点为零。
pub type Restart = Box<dyn FnMut(u64) -> Result<Box<dyn AudioReader>, String> + Send>;

pub struct Media {
    pub reader: Box<dyn AudioReader>,
    pub restart: Option<Restart>,
    pub source_track_id: String,
    pub format: PlaybackFormat,
    pub seek_range_ms: Option<(u64, u64)>,
    pub byte_length: Option<u64>,
    pub seekable: bool,
    pub on_started: Box<dyn FnOnce() + Send>,
    pub on_close: Box<dyn FnOnce() + Send>,
}

/// 加载时从当前队列临时生成。后续分段不写入单首曲目的持久化资料。
pub struct PlaybackRequest {
    pub track: Track,
    pub cue_next: Vec<CueRange>,
    /// 创建会话后、打开音频流前需要定位到的曲内位置。
    pub position_ms: u64,
}

impl From<Track> for PlaybackRequest {
    fn from(track: Track) -> Self {
        Self {
            track,
            cue_next: Vec::new(),
            position_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    #[serde(default)]
    pub source_only: bool,
    #[serde(
        default,
        deserialize_with = "CueRange::optional",
        skip_serializing_if = "Option::is_none"
    )]
    pub cue: Option<CueRange>,
    pub title: String,
    pub artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artist_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback_origin: Option<PlaybackOrigin>,
    pub album: Option<String>,
    pub source_track_id: Option<String>,
    pub forced_source_track_id: Option<String>,
    pub version_name: Option<String>,
    pub cover_object_id: Option<String>,
    pub online_cover_path: Option<String>,
    pub duration_ms: Option<u64>,
}

impl Track {
    // 曲目级引用的版本为 0（None），具体来源使用服务端的稳定标识。
    pub(crate) fn queue_key(&self) -> (&str, Option<&str>, Option<CueRange>) {
        let version = if self.source_only {
            self.source_track_id.as_deref()
        } else {
            self.forced_source_track_id.as_deref()
        };
        (&self.id, version, self.cue)
    }

    pub fn cover(&self) -> Option<&str> {
        self.cover_object_id
            .as_deref()
            .or(self.online_cover_path.as_deref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Idle,
    Loading,
    Playing,
    Paused,
    Error,
    Ended,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    pub queue: Arc<Vec<Track>>,
    pub index: Option<usize>,
    pub playback_mode: PlaybackMode,
    pub can_previous: bool,
    pub can_next: bool,
    pub status: Status,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub volume: f32,
    pub seekable: bool,
    pub seek_range_ms: Option<(u64, u64)>,
    pub active_source_track_id: Option<String>,
    pub active_format: Option<PlaybackFormat>,
    pub error: Option<String>,
    pub output: audio::OutputStatus,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            queue: Arc::default(),
            index: None,
            playback_mode: PlaybackMode::default(),
            can_previous: false,
            can_next: false,
            status: Status::Idle,
            position_ms: 0,
            duration_ms: None,
            volume: 1.0,
            seekable: false,
            seek_range_ms: None,
            active_source_track_id: None,
            active_format: None,
            error: None,
            output: Default::default(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PlayerCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    SetPlaybackMode { mode: PlaybackMode },
    Stop,
    Clear,
    Seek { position_ms: u64 },
    Volume { volume: f32 },
    OutputDevice { device: Option<String> },
    SetFades { settings: FadeSettings },
    AutoVolume { enabled: bool },
    Processing { settings: audio::Processing },
    Select { index: usize },
    Remove { index: usize },
}

pub type QueueObserver = Box<dyn Fn(&[Track], Option<usize>) + Send>;

enum Operation {
    Restore(Vec<Track>, Option<usize>, QueueObserver),
    Snapshot,
    PlayTrack(Track),
    Enqueue { tracks: Vec<Track>, next: bool },
    Queue(Vec<Track>, usize),
    Command(PlayerCommand),
}

type Reply = Result<PlayerSnapshot, String>;
enum Request {
    Full(Operation, Sender<Reply>),
    Presentation(Sender<Presentation>),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Presentation {
    pub instance: u64,
    pub generation: u64,
    pub title: Option<String>,
    pub artists: Vec<String>,
    pub source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cue: Option<CueRange>,
    pub status: Status,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub has_next: bool,
    pub has_previous: bool,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct Player {
    requests: Sender<Request>,
}

impl Player {
    pub fn new(
        loader: impl Fn(&PlaybackRequest) -> Result<Media, String> + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let (requests, receiver) = channel();
        let decoder = decode::Worker::new(loader)?;
        thread::Builder::new()
            .name("player-control".into())
            .spawn(move || actor::run(receiver, decoder))
            .map_err(|e| e.to_string())?;
        Ok(Self { requests })
    }

    fn request(&self, operation: Operation) -> Reply {
        let (reply, response) = channel();
        self.requests
            .send(Request::Full(operation, reply))
            .map_err(|_| "Player is unavailable.")?;
        response.recv().map_err(|_| "Player is unavailable.")?
    }

    pub fn snapshot(&self) -> Reply {
        self.request(Operation::Snapshot)
    }

    pub fn presentation(&self) -> Result<Presentation, String> {
        let (reply, response) = channel();
        self.requests
            .send(Request::Presentation(reply))
            .map_err(|_| "Player is unavailable.")?;
        response.recv().map_err(|_| "Player is unavailable.".into())
    }

    pub fn restore_queue(
        &self,
        tracks: Vec<Track>,
        index: Option<usize>,
        observer: QueueObserver,
    ) -> Reply {
        self.request(Operation::Restore(tracks, index, observer))
    }

    pub fn set_queue(&self, tracks: Vec<Track>, start_index: usize) -> Reply {
        self.request(Operation::Queue(tracks, start_index))
    }
    pub fn play_track(&self, track: Track) -> Reply {
        self.request(Operation::PlayTrack(track))
    }

    pub fn enqueue(&self, track: Track) -> Reply {
        self.enqueue_many(vec![track])
    }

    pub fn enqueue_many(&self, tracks: Vec<Track>) -> Reply {
        self.request(Operation::Enqueue {
            tracks,
            next: false,
        })
    }

    pub fn play_next(&self, track: Track) -> Result<(), String> {
        self.play_next_many(vec![track])
    }

    pub fn play_next_many(&self, tracks: Vec<Track>) -> Result<(), String> {
        self.request(Operation::Enqueue { tracks, next: true })
            .map(|_| ())
    }

    pub fn command(&self, command: PlayerCommand) -> Reply {
        self.request(Operation::Command(command))
    }
}
