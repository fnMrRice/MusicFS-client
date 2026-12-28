use super::{ServerSession, StreamLease};
use crate::cd_album::CueRange;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};
use tokio_tungstenite::tungstenite::{
    handshake::server::{Request, Response},
    Message,
};

#[path = "cue_sequence.rs"]
mod cue_sequence;
#[path = "playback_keepalive.rs"]
mod playback_keepalive;

const CUE: CueRange = CueRange {
    start_frames: 75,
    end_frames: Some(300),
};

// 走正常登录流程，确保后续每次控制连接都使用登录响应建立的会话。
async fn login(listener: &TcpListener) {
    let ready = json!({
        "product":"MusicFS", "apiVersion":"1", "instanceId":"fixture",
        "serverVersion":"1", "ready":true
    });
    for (path, body) in [
        ("health/ready", ready),
        ("auth/status", json!({"authenticated":true})),
    ] {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(tcp);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        assert!(line.starts_with(&format!("GET /api/v1/{path} ")));
        let mut authorized = false;
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            authorized |= line
                .trim()
                .eq_ignore_ascii_case("Authorization: Bearer fixture");
        }
        let cookie = if path == "auth/status" {
            assert!(authorized);
            "Set-Cookie: musicfs_access=test; Path=/api/v1\r\n"
        } else {
            ""
        };
        let body = body.to_string();
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{cookie}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
    }
}

type Socket = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

async fn receive(listener: &TcpListener, method: &str, path: &str) -> (Socket, Value) {
    let (tcp, _) = listener.accept().await.unwrap();
    let mut socket =
        tokio_tungstenite::accept_hdr_async(tcp, |req: &Request, mut res: Response| {
            assert_eq!(req.uri().path(), "/api/v1/control");
            assert_eq!(req.headers()["cookie"], "musicfs_access=test");
            assert_eq!(
                req.headers()["sec-websocket-protocol"],
                "musicfs.control.v1"
            );
            res.headers_mut().insert(
                "sec-websocket-protocol",
                "musicfs.control.v1".parse().unwrap(),
            );
            Ok(res)
        })
        .await
        .unwrap();
    let auth = socket.next().await.unwrap().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(auth.to_text().unwrap()).unwrap(),
        json!({"type":"auth"})
    );
    let ready = json!({"type":"ready", "instanceId":"fixture",
        "heartbeatIntervalMs":10000, "heartbeatTimeoutMs":30000});
    socket.send(Message::text(ready.to_string())).await.unwrap();
    let request = socket.next().await.unwrap().unwrap();
    let request: Value = serde_json::from_str(request.to_text().unwrap()).unwrap();
    assert_eq!(request["type"], "request");
    assert_eq!(request["method"], method);
    assert_eq!(request["path"], path);
    if path.ends_with("/keepalive") {
        assert!(request.get("body").is_none());
        assert!(request.get("idempotencyKey").is_none());
    } else if method == "POST" {
        assert!(request["idempotencyKey"]
            .as_str()
            .is_some_and(|s| !s.is_empty()));
    }
    (socket, request)
}

async fn respond(mut socket: Socket, request: &Value, status: u16, body: Option<Value>) {
    let mut reply = json!({"type":"response", "id":request["id"], "status":status});
    if let Some(body) = body {
        reply["body"] = body;
    }
    socket.send(Message::text(reply.to_string())).await.unwrap();
}

async fn command(
    listener: &TcpListener,
    method: &str,
    path: &str,
    status: u16,
    body: Option<Value>,
) -> Value {
    let (socket, request) = receive(listener, method, path).await;
    respond(socket, &request, status, body).await;
    request
}

fn descriptor(attempt: &str, origin: u64) -> Value {
    json!({
        "sessionId":"session", "attemptId":attempt, "sourceTrackId":"src",
        "assetId":"asset", "representationId":"clip", "resumeDecision":"continue",
        "expiresAt":"2099-01-01T00:00:00Z", "effectiveProcessing":[],
        "cue":{"startFrames":75,"endFrames":300},
        "deliveryMode":"processed", "seekMode":"timeRestart", "positionOriginMs":origin,
        "seekableRange":{"startMs":0,"endMs":3000},
        "outputProfile":{"transport":"nativeHttp","mime":"audio/wav","codec":"pcm_s16le","container":"wav"},
        "dspExecution":"client",
        "streamUrl":format!("/api/v1/playback/sessions/session/attempts/{attempt}/stream")
    })
}

// 转码响应无 Content-Length，必须直接顺序 GET，定位后只打开新尝试的地址。
async fn stream(listener: &TcpListener, attempt: &str) {
    let (tcp, _) = listener.accept().await.unwrap();
    let mut reader = BufReader::new(tcp);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let path = format!("GET /api/v1/playback/sessions/session/attempts/{attempt}/stream ");
    assert!(line.starts_with(&path));
    let mut cookie = false;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        assert!(!line.to_ascii_lowercase().starts_with("range:"));
        cookie |= line
            .trim()
            .eq_ignore_ascii_case("Cookie: musicfs_access=test");
    }
    assert!(cookie);
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n4\r\nRIFF\r\n{:x}\r\n{attempt}\r\n0\r\n\r\n",
        attempt.len()
    );
    reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
}

async fn read_stream(session: &ServerSession, lease: &StreamLease) {
    let session = session.clone();
    let lease = lease.clone();
    tokio::task::spawn_blocking(move || {
        let mut reader = session.open_audio_reader(&lease).unwrap();
        assert!(!reader.byte_seekable());
        assert_eq!(reader.byte_length(), None);
        let mut data = Vec::new();
        reader.read_to_end(&mut data).unwrap();
        assert_eq!(data, format!("RIFF{}", lease.attempt_id).as_bytes());
    })
    .await
    .unwrap();
}

fn assert_lease(lease: &StreamLease, attempt: &str, origin: u64) {
    assert_eq!(lease.source_id, "src");
    assert_eq!(lease.mime, "audio/wav");
    assert_eq!(lease.attempt_id, attempt);
    assert_eq!(lease.position_origin_ms, origin);
    assert_eq!(lease.cue, Some(CUE));
    assert!(lease.cue_next.is_empty());
    assert_eq!(lease.seek_range_ms, Some((0, 3000)));
    assert!(!lease.byte_range);
    assert_eq!(
        lease.url.path(),
        format!("/api/v1/playback/sessions/session/attempts/{attempt}/stream")
    );
}

#[derive(Clone, Copy)]
enum Scenario {
    Seek,
    WrongSeekOrigin,
    MissingCue,
    EmptyNext,
    NullNext,
    UnexpectedNext,
    WholeFile,
    WrongDuration,
}

async fn exercise(scenario: Scenario) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let peer = async {
        login(&listener).await;
        let mut initial = descriptor("first", 0);
        match scenario {
            Scenario::Seek | Scenario::WrongSeekOrigin => {}
            Scenario::MissingCue => {
                initial.as_object_mut().unwrap().remove("cue");
            }
            Scenario::EmptyNext => initial["cueNext"] = json!([]),
            Scenario::NullNext => initial["cueNext"] = Value::Null,
            Scenario::UnexpectedNext => initial["cueNext"] = json!([{"startFrames":300}]),
            Scenario::WrongDuration => {
                initial["seekableRange"]["endMs"] = json!(60_000);
            }
            Scenario::WholeFile => {
                initial["deliveryMode"] = json!("proxy");
                initial["seekMode"] = json!("byteRange");
            }
        }
        let create = command(&listener, "POST", "/playback/sessions", 201, Some(initial)).await;
        let body = &create["body"];
        assert_eq!(body["cue"], json!({"startFrames":75,"endFrames":300}));
        assert!(body.get("cueNext").is_none());
        assert_eq!(body["sourceTrackId"], "src");
        assert!(body.get("trackId").is_none());
        assert_eq!(body["capabilities"]["nativeHttp"], true);
        assert_eq!(body["capabilities"]["formats"][0]["mime"], "audio/wav");
        assert_eq!(body["preferences"]["dspExecution"], "client");
        if matches!(scenario, Scenario::Seek | Scenario::WrongSeekOrigin) {
            stream(&listener, "first").await;
            let origin = if matches!(scenario, Scenario::Seek) {
                1250
            } else {
                2250
            };
            let seek = command(
                &listener,
                "POST",
                "/playback/sessions/session/seek",
                200,
                Some(descriptor("second", origin)),
            )
            .await;
            // 曲内定位从零起算，客户端不能再叠加源文件上的首帧时间。
            assert_eq!(seek["body"], json!({"attemptId":"first","positionMs":1250}));
            assert_ne!(seek["idempotencyKey"], create["idempotencyKey"]);
            if matches!(scenario, Scenario::Seek) {
                stream(&listener, "second").await;
            }
        }
        // 即使描述校验失败，也要释放已经创建的服务端会话。
        let stop = command(&listener, "DELETE", "/playback/sessions/session", 204, None).await;
        assert!(stop.get("body").is_none());
    };
    let client = async {
        let session = ServerSession::login(&endpoint, "fixture").await.unwrap();
        let result = session
            .create_playback("", "src", None, Some(CUE), &[], &["audio/wav"])
            .await;
        if matches!(scenario, Scenario::Seek | Scenario::WrongSeekOrigin) {
            let mut lease = result.unwrap();
            assert_lease(&lease, "first", 0);
            read_stream(&session, &lease).await;
            assert!(session.seek_playback(&mut lease, 3000).await.is_err());
            let sought = session.seek_playback(&mut lease, 1250).await;
            if matches!(scenario, Scenario::Seek) {
                sought.unwrap();
                assert_lease(&lease, "second", 1250);
                read_stream(&session, &lease).await;
            } else {
                assert!(sought.is_err());
                assert_lease(&lease, "first", 0);
            }
            session.close_playback(&lease).await.unwrap();
        } else {
            assert!(result.is_err());
        }
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(peer, client)
    })
    .await
    .expect("Playback fixture timed out");
}

#[tokio::test]
async fn cue_session_seeks_within_the_track_and_replaces_the_attempt() {
    exercise(Scenario::Seek).await;
}

#[tokio::test]
async fn cue_rejects_a_seek_response_that_uses_absolute_file_time() {
    exercise(Scenario::WrongSeekOrigin).await;
}

#[tokio::test]
async fn missing_cue_is_rejected_and_releases_the_session() {
    exercise(Scenario::MissingCue).await;
}

#[tokio::test]
async fn a_single_cue_requires_cue_next_to_be_absent() {
    exercise(Scenario::EmptyNext).await;
    exercise(Scenario::NullNext).await;
    exercise(Scenario::UnexpectedNext).await;
}

#[tokio::test]
async fn cue_rejects_a_processed_stream_with_whole_file_duration() {
    exercise(Scenario::WrongDuration).await;
}

#[tokio::test]
async fn untrimmed_proxy_is_rejected_and_releases_the_session() {
    exercise(Scenario::WholeFile).await;
}
