use futures_util::{SinkExt, StreamExt};
use musicfs_media_types::CueRange;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio_tungstenite::tungstenite::Message;
use url::Url;
use uuid::Uuid;

use super::{check_id, Result, ServerSession, API_TIMEOUT};

#[derive(Clone)]
pub struct StreamLease {
    pub mime: String,
    pub codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub bitrate_bps: Option<u32>,
    pub source_id: String,
    pub seek_range_ms: Option<(u64, u64)>,
    pub cue: Option<CueRange>,
    pub cue_next: Vec<CueRange>,
    pub position_origin_ms: u64,
    pub time_restart: bool,
    pub(crate) url: Url,
    pub(crate) byte_range: bool,
    pub(crate) closed: Arc<AtomicBool>,
    owner: Arc<AtomicBool>,
    id: String,
    attempt_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    mime: String,
    transport: String,
    codec: Option<String>,
    sample_rate: Option<u32>,
    bitrate_bps: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeekRange {
    start_ms: u64,
    end_ms: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Descriptor {
    session_id: String,
    attempt_id: String,
    source_track_id: String,
    stream_url: String,
    delivery_mode: String,
    dsp_execution: String,
    seek_mode: String,
    seekable_range: Option<SeekRange>,
    #[serde(default, deserialize_with = "CueRange::optional")]
    cue: Option<CueRange>,
    #[serde(default, deserialize_with = "cue_next")]
    cue_next: Vec<CueRange>,
    position_origin_ms: u64,
    output_profile: Profile,
}

// 单曲响应省略 cueNext。显式空数组和 null 都意味着协商不一致。
fn cue_next<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<CueRange>, D::Error> {
    let next = Vec::deserialize(d)?;
    if next.is_empty() {
        return Err(serde::de::Error::custom("Empty CUE continuation."));
    }
    Ok(next)
}

impl Descriptor {
    fn matches_cue(&self, expected: Option<CueRange>, next: &[CueRange]) -> bool {
        if self.cue != expected || self.cue_next != next {
            return false;
        }
        let Some(first) = expected else {
            return next.is_empty();
        };
        let Some(cue) = first.joined(next) else {
            return false;
        };
        let Some(range) = &self.seekable_range else {
            return false;
        };
        // 末曲省略终点时，文件仍须覆盖末曲起点。整段时长只在合并后取整。
        let last = next.last().copied().unwrap_or(first);
        let last_start_ms = (u64::from(last.start_frames - first.start_frames) * 1000).div_ceil(75);
        self.delivery_mode == "processed"
            && self.seek_mode == "timeRestart"
            && range.start_ms == 0
            && range.end_ms > last_start_ms
            && self.position_origin_ms < range.end_ms
            && cue
                .duration_ms(None)
                .is_none_or(|known| range.end_ms == known)
    }
}

impl ServerSession {
    // 播放命令只发送一次，断线后不重试结果未知的操作。
    async fn command(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let id = Uuid::new_v4().to_string();
        let mut frame = json!({ "type":"request", "id":id, "method":method, "path":path });
        if let Some(body) = body {
            frame["body"] = body;
            frame["idempotencyKey"] = json!(Uuid::new_v4().to_string());
        }
        let run = async {
            let (mut socket, _) = self.control_socket().await?;
            socket
                .send(Message::text(frame.to_string()))
                .await
                .map_err(|_| "MusicFS control request interrupted.")?;
            while let Some(message) = socket.next().await {
                let Message::Text(text) =
                    message.map_err(|_| "MusicFS control channel interrupted.")?
                else {
                    continue;
                };
                let reply: Value = serde_json::from_str(text.as_str())
                    .map_err(|_| "Invalid MusicFS control response.")?;
                if reply["type"] == "response" && reply["id"].as_str() == Some(id.as_str()) {
                    let status = reply["status"]
                        .as_u64()
                        .ok_or("Invalid MusicFS control status.")?;
                    let _ = socket.close(None).await;
                    if !(200..300).contains(&status) {
                        let code = reply
                            .pointer("/body/error/code")
                            .and_then(Value::as_str)
                            .filter(|s| {
                                s.len() < 64
                                    && s.bytes().all(|c| c.is_ascii_uppercase() || c == b'_')
                            })
                            .unwrap_or("CONTROL_ERROR");
                        return Err(format!("MusicFS returned {code} (HTTP {status})."));
                    }
                    return Ok(reply["body"].clone());
                }
            }
            Err("MusicFS control connection closed before the operation was confirmed.".into())
        };
        tokio::time::timeout(API_TIMEOUT, run)
            .await
            .map_err(|_| "MusicFS control operation timed out.")?
    }

    pub async fn create_playback(
        &self,
        track_id: &str,
        source_track_id: &str,
        forced_source_track_id: Option<&str>,
        cue: Option<CueRange>,
        cue_next: &[CueRange],
        mimes: &[&str],
    ) -> Result<StreamLease> {
        if cue.map_or(!cue_next.is_empty(), |first| {
            !track_id.is_empty() || first.joined(cue_next).is_none()
        }) {
            return Err("Invalid CUE segment or source.".into());
        }
        if let Some(id) = forced_source_track_id {
            check_id(id)?;
        }
        let source = if track_id.is_empty() {
            if forced_source_track_id.is_some() {
                return Err("Unexpected forced source without a library track.".into());
            }
            check_id(source_track_id)?.to_owned()
        } else {
            self.playback_source(track_id, forced_source_track_id)
                .await?
        };
        let body = create_body(
            track_id,
            &source,
            forced_source_track_id,
            cue,
            cue_next,
            mimes,
        );
        let reply = self
            .command("POST", "/playback/sessions", Some(body))
            .await?;
        let id = check_id(
            reply["sessionId"]
                .as_str()
                .ok_or("Missing MusicFS playback session.")?,
        )?
        .to_owned();
        let result = self.parse_descriptor(reply, &id, &source, mimes, (cue, cue_next), 0);
        if result.is_err() {
            let _ = self
                .command("DELETE", &format!("/playback/sessions/{id}"), None)
                .await;
        }
        result
    }

    fn parse_descriptor(
        &self,
        reply: Value,
        id: &str,
        source: &str,
        mimes: &[&str],
        (cue, cue_next): (Option<CueRange>, &[CueRange]),
        origin: u64,
    ) -> Result<StreamLease> {
        let d: Descriptor =
            serde_json::from_value(reply).map_err(|_| "Invalid MusicFS playback descriptor.")?;
        check_id(&d.attempt_id)?;
        let url = self.url(&format!(
            "playback/sessions/{id}/attempts/{}/stream",
            d.attempt_id
        ));
        if d.source_track_id != source
            || d.session_id != id
            || !d.matches_cue(cue, cue_next)
            || d.position_origin_ms != origin
            || d.dsp_execution != "client"
            || d.stream_url != url.path()
            || !matches!(d.delivery_mode.as_str(), "proxy" | "processed")
            || !matches!(d.seek_mode.as_str(), "byteRange" | "timeRestart" | "none")
            || d.seekable_range
                .as_ref()
                .is_some_and(|r| r.start_ms > r.end_ms)
            || d.output_profile.transport != "nativeHttp"
            || !mimes
                .iter()
                .any(|mime| mime.split(';').next() == Some(d.output_profile.mime.as_str()))
        {
            return Err("Unsupported MusicFS playback descriptor.".into());
        }
        Ok(StreamLease {
            id: d.session_id,
            attempt_id: d.attempt_id,
            source_id: d.source_track_id,
            mime: d.output_profile.mime,
            codec: d.output_profile.codec,
            sample_rate: d.output_profile.sample_rate,
            bitrate_bps: d.output_profile.bitrate_bps,
            url,
            byte_range: d.seek_mode == "byteRange",
            time_restart: d.seek_mode == "timeRestart" && d.delivery_mode == "processed",
            position_origin_ms: d.position_origin_ms,
            cue,
            cue_next: d.cue_next,
            seek_range_ms: d.seekable_range.map(|r| (r.start_ms, r.end_ms)),
            owner: self.active.clone(),
            closed: Arc::new(AtomicBool::new(false)),
        })
    }

    /// 服务端定位会更换 attempt。核对相对首曲的时间、全部区间和音频表示后才切换地址。
    pub async fn seek_playback(&self, lease: &mut StreamLease, position_ms: u64) -> Result<()> {
        self.check_stream(lease)?;
        if !lease.time_restart
            || !lease
                .seek_range_ms
                .is_some_and(|(start, end)| (start..end).contains(&position_ms))
        {
            return Err("Invalid playback seek position.".into());
        }
        let body = json!({"attemptId":lease.attempt_id,"positionMs":position_ms});
        let reply = self
            .command(
                "POST",
                &format!("/playback/sessions/{}/seek", lease.id),
                Some(body),
            )
            .await?;
        self.check_stream(lease)?;
        let next = self.parse_descriptor(
            reply,
            &lease.id,
            &lease.source_id,
            &[&lease.mime],
            (lease.cue, &lease.cue_next),
            position_ms,
        )?;
        if !next.time_restart
            || next.attempt_id == lease.attempt_id
            || next.seek_range_ms != lease.seek_range_ms
            || next.codec != lease.codec
            || next.sample_rate != lease.sample_rate
        {
            return Err("Inconsistent MusicFS playback seek response.".into());
        }
        lease.attempt_id = next.attempt_id;
        lease.url = next.url;
        lease.position_origin_ms = position_ms;
        Ok(())
    }

    pub(crate) fn check_stream(&self, lease: &StreamLease) -> Result<()> {
        self.ensure_active()?;
        if !Arc::ptr_eq(&self.active, &lease.owner) || lease.closed.load(Ordering::Acquire) {
            return Err("MusicFS playback session closed.".into());
        }
        Ok(())
    }

    pub async fn record_started(&self, lease: &StreamLease) -> Result<()> {
        self.check_stream(lease)?;
        let body = json!({ "sourceTrackId":lease.source_id, "playbackSessionId":lease.id, "attemptId":lease.attempt_id });
        self.send(
            Method::POST,
            self.url("library/recently-played"),
            Some(&body),
        )
        .await
        .map(|_| ())
    }

    pub async fn close_playback(&self, lease: &StreamLease) -> Result<()> {
        if !Arc::ptr_eq(&self.active, &lease.owner) {
            return Err("Mismatched MusicFS playback session.".into());
        }
        lease.closed.store(true, Ordering::Release);
        self.command("DELETE", &format!("/playback/sessions/{}", lease.id), None)
            .await
            .map(|_| ())
    }
}

fn create_body(
    track_id: &str,
    source_id: &str,
    forced_source_id: Option<&str>,
    cue: Option<CueRange>,
    cue_next: &[CueRange],
    mimes: &[&str],
) -> Value {
    let formats: Vec<Value> = mimes
        .iter()
        .map(|mime| json!({"mime":mime, "canPlay":"probably"}))
        .collect();
    let mut body = json!({ "sourceTrackId":source_id, "capabilities":{"nativeHttp":true,"formats":formats},
        "preferences":{"dspExecution":"client"} });
    if !track_id.is_empty() {
        body["trackId"] = json!(track_id);
    }
    if let Some(id) = forced_source_id {
        body["forcedSourceTrackId"] = json!(id);
    }
    if let Some(cue) = cue {
        body["cue"] = json!(cue);
    }
    if !cue_next.is_empty() {
        body["cueNext"] = json!(cue_next);
    }
    body
}

#[cfg(test)]
#[path = "../../../tests/native/cue_session.rs"]
mod cue_session;

#[cfg(test)]
mod tests {
    #[test]
    fn playback_profile_retains_negotiated_codec_and_optional_bitrate() {
        let p: super::Profile = serde_json::from_value(serde_json::json!({
            "mime": "audio/mpeg", "codec": "mp3", "transport": "nativeHttp", "sampleRate": 44100, "bitrateBps": 320000
        }))
        .unwrap();
        assert_eq!(p.codec.as_deref(), Some("mp3"));
        assert_eq!(p.sample_rate, Some(44100));
        assert_eq!(p.bitrate_bps, Some(320000));
        let p: super::Profile = serde_json::from_value(serde_json::json!({
            "mime": "audio/flac", "transport": "nativeHttp", "codec": null
        }))
        .unwrap();
        assert!(p.codec.is_none() && p.bitrate_bps.is_none());
    }

    #[test]
    fn work_track_uses_only_its_source_identity() {
        let body = super::create_body("", "work-audio", None, None, &[], &["audio/wav"]);
        assert!(body.get("cue").is_none());
        assert!(body.get("cueNext").is_none());
        assert!(body["preferences"].get("forceProcessing").is_none());
        assert_eq!(body["preferences"]["dspExecution"], "client");
        assert_eq!(body["capabilities"]["nativeHttp"], true);
        assert_eq!(body["capabilities"]["formats"][0]["mime"], "audio/wav");
        assert_eq!(body["sourceTrackId"], "work-audio");
        assert!(body.get("trackId").is_none());
        assert!(body.get("forcedSourceTrackId").is_none());
    }
}
