use musicfs_player_core::{
    Media, PlaybackFormat, PlaybackRequest, Player, PlayerCommand, Restart, SUPPORTED_MIMES,
};
use musicfs_server_adapter::ServerSession;
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;

#[path = "connection/keepalive.rs"]
mod keepalive;

pub struct Connection {
    pub server: ServerSession,
    pub player: Player,
    pub saved_login: Option<String>,
    pub new_login: Option<crate::model::credentials::NewLogin>,
    pub login_notice: Option<String>,
}

impl Connection {
    pub async fn from_session(server: ServerSession) -> Result<Self, String> {
        let playback = server.clone();
        let runtime = Handle::current();
        match Player::new(move |request| load(&runtime, &playback, request)) {
            Ok(player) => Ok(Self {
                server,
                player,
                saved_login: None,
                new_login: None,
                login_notice: None,
            }),
            Err(error) => {
                let _ = server.logout().await;
                Err(error)
            }
        }
    }

    pub async fn close(self) -> Result<(), String> {
        let stopped = self.player.command(PlayerCommand::Stop);
        self.server.logout().await?;
        stopped.map(|_| ())
    }
}

// 在播放器的加载线程打开授权的固定音频表示。设备线程只消费 PCM。
fn load(
    runtime: &Handle,
    server: &ServerSession,
    request: &PlaybackRequest,
) -> Result<Media, String> {
    let track = &request.track;
    let source = track.source_track_id.as_deref().unwrap_or_default();
    let mut lease = runtime.block_on(server.create_playback(
        if track.source_only { "" } else { &track.id },
        source,
        track.forced_source_track_id.as_deref(),
        track.cue,
        &request.cue_next,
        SUPPORTED_MIMES,
    ))?;
    // 编排改变时从当前曲目重新协商，先恢复曲内位置，避免读取已失效的前缀。
    let positioned = if request.position_ms > 0 {
        runtime.block_on(server.seek_playback(&mut lease, request.position_ms))
    } else {
        Ok(())
    };
    let reader = match positioned.and_then(|()| server.open_audio_reader(&lease)) {
        Ok(reader) => reader,
        Err(error) => {
            let _ = runtime.block_on(server.close_playback(&lease));
            return Err(error);
        }
    };
    // 首帧输出前可能已经发生定位。最近播放记录使用当前尝试，关闭仍按会话处理。
    let active = Arc::new(Mutex::new(lease.clone()));
    let restart: Option<Restart> = if lease.time_restart {
        let (runtime, server, mut next) = (runtime.clone(), server.clone(), lease.clone());
        let active = active.clone();
        Some(Box::new(move |position_ms| {
            runtime.block_on(server.seek_playback(&mut next, position_ms))?;
            let reader = server.open_audio_reader(&next)?;
            *active.lock().unwrap() = next.clone();
            Ok(Box::new(reader))
        }))
    } else {
        None
    };
    let started = (runtime.clone(), server.clone());
    let closing = (runtime.clone(), server.clone());
    let renewal = keepalive::start(runtime, server.clone(), lease.clone());
    Ok(Media {
        source_track_id: lease.source_id.clone(),
        format: PlaybackFormat {
            codec: lease.codec.clone(),
            sample_rate: lease.sample_rate,
            bitrate_bps: lease.bitrate_bps,
        },
        seek_range_ms: lease.seek_range_ms,
        seekable: reader.byte_seekable(),
        byte_length: reader.byte_length(),
        reader: Box::new(reader),
        restart,
        on_started: Box::new(move || {
            let (runtime, server) = started;
            let lease = active.lock().unwrap().clone();
            runtime.spawn(async move {
                let _ = server.record_started(&lease).await;
            });
        }),
        on_close: Box::new(move || {
            drop(renewal);
            let (runtime, server) = closing;
            runtime.spawn(async move {
                let _ = server.close_playback(&lease).await;
            });
        }),
    })
}
