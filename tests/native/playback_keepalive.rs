use super::*;

const RENEW: &str = "/playback/sessions/session/keepalive";
const STOP: &str = "/playback/sessions/session";

fn renewed() -> Option<Value> {
    Some(json!({"expiresAt":"2099-01-01T00:30:00.123456789Z"}))
}

async fn create(listener: &TcpListener) {
    login(listener).await;
    command(
        listener,
        "POST",
        "/playback/sessions",
        201,
        Some(descriptor("first", 0)),
    )
    .await;
}

async fn open(endpoint: &str) -> (ServerSession, StreamLease) {
    let session = ServerSession::login(endpoint, "fixture").await.unwrap();
    let lease = session
        .create_playback("", "src", None, Some(CUE), &[], &["audio/wav"])
        .await
        .unwrap();
    (session, lease)
}

#[tokio::test]
async fn renewal_survives_seek_but_is_bound_to_the_logged_in_owner_and_session() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let peer = async {
        create(&listener).await;
        login(&listener).await;
        command(&listener, "POST", RENEW, 200, renewed()).await;
        command(
            &listener,
            "POST",
            "/playback/sessions/session/seek",
            200,
            Some(descriptor("second", 1250)),
        )
        .await;
        command(&listener, "POST", RENEW, 200, renewed()).await;
        stream(&listener, "second").await;
        command(&listener, "DELETE", STOP, 204, None).await;
    };
    let client = async {
        let (session, mut lease) = open(&endpoint).await;
        let other = ServerSession::login(&endpoint, "fixture").await.unwrap();
        assert!(other.keepalive_playback(&lease).await.is_err());
        session.keepalive_playback(&lease).await.unwrap();
        assert_lease(&lease, "first", 0);
        let original = lease.clone();
        session.seek_playback(&mut lease, 1250).await.unwrap();
        // 后台任务可以持有会话创建时的副本。续期不能把地址切回旧尝试。
        session.keepalive_playback(&original).await.unwrap();
        assert_lease(&lease, "second", 1250);
        read_stream(&session, &lease).await;
        session.close_playback(&lease).await.unwrap();
        assert!(session.keepalive_playback(&original).await.is_err());
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(peer, client)
    })
    .await
    .expect("Playback renewal fixture timed out");
}

#[tokio::test]
async fn a_late_renewal_cannot_reopen_a_closed_session() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (sent, pending) = tokio::sync::oneshot::channel();
    let peer = async {
        create(&listener).await;
        let (socket, request) = receive(&listener, "POST", RENEW).await;
        sent.send(()).unwrap();
        command(&listener, "DELETE", STOP, 204, None).await;
        respond(socket, &request, 200, renewed()).await;
    };
    let client = async {
        let (session, lease) = open(&endpoint).await;
        let close = async {
            pending.await.unwrap();
            session.close_playback(&lease).await.unwrap();
        };
        let (result, ()) = tokio::join!(session.keepalive_playback(&lease), close);
        assert_eq!(result.unwrap_err(), "MusicFS playback session closed.");
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(peer, client)
    })
    .await
    .expect("Concurrent renewal fixture timed out");
}

#[tokio::test]
async fn renewal_rejects_missing_expiry_and_propagates_server_errors() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let peer = async {
        create(&listener).await;
        for invalid in [
            json!({}),
            json!({"expiresAt":null}),
            json!({"expiresAt":" "}),
        ] {
            command(&listener, "POST", RENEW, 200, Some(invalid)).await;
        }
        let gone = json!({"error":{"code":"SESSION_EXPIRED"}});
        command(&listener, "POST", RENEW, 410, Some(gone)).await;
        command(&listener, "DELETE", STOP, 204, None).await;
    };
    let client = async {
        let (session, lease) = open(&endpoint).await;
        for _ in 0..3 {
            assert_eq!(
                session.keepalive_playback(&lease).await.unwrap_err(),
                "Invalid MusicFS playback renewal response."
            );
        }
        let error = session.keepalive_playback(&lease).await.unwrap_err();
        assert!(error.contains("SESSION_EXPIRED (HTTP 410)"));
        session.close_playback(&lease).await.unwrap();
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(peer, client)
    })
    .await
    .expect("Failed renewal fixture timed out");
}
