use super::*;

// 中间曲目仅一帧。整段向上取整为 4000 ms，逐曲向上取整再相加会多出 1 ms。
const NEXT: [CueRange; 2] = [
    CueRange {
        start_frames: 300,
        end_frames: Some(301),
    },
    CueRange {
        start_frames: 301,
        end_frames: Some(375),
    },
];

#[derive(Clone, Copy)]
enum Case {
    Closed,
    Open,
    MissingNext,
    RoundedPerTrack,
    TruncatedTail,
    ChangedSeekBoundary,
}

async fn exercise_sequence(case: Case) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let mut next = NEXT;
    let mut echo = json!([{"startFrames":300,"endFrames":301},{"startFrames":301,"endFrames":375}]);
    if matches!(case, Case::Open | Case::TruncatedTail) {
        next[1].end_frames = None;
        echo[1] = json!({"startFrames":301});
    }
    let created = matches!(case, Case::Closed | Case::Open | Case::ChangedSeekBoundary);
    let seek_ok = matches!(case, Case::Closed | Case::Open);
    let peer = async {
        login(&listener).await;
        let mut initial = descriptor("first", 0);
        if !matches!(case, Case::MissingNext) {
            initial["cueNext"] = echo.clone();
        }
        initial["seekableRange"]["endMs"] = match case {
            Case::RoundedPerTrack => json!(4001),
            Case::TruncatedTail => json!(3014),
            _ => json!(4000),
        };
        let create = command(&listener, "POST", "/playback/sessions", 201, Some(initial)).await;
        assert_eq!(create["body"]["sourceTrackId"], "src");
        assert_eq!(
            create["body"]["cue"],
            json!({"startFrames":75,"endFrames":300})
        );
        assert_eq!(create["body"]["cueNext"], echo);
        if created {
            stream(&listener, "first").await;
            let mut reply = descriptor("second", 3500);
            reply["seekableRange"]["endMs"] = json!(4000);
            reply["cueNext"] = echo;
            if matches!(case, Case::ChangedSeekBoundary) {
                // 保持整段首尾一致，仅移动分曲边界。
                reply["cueNext"][0]["endFrames"] = json!(302);
                reply["cueNext"][1]["startFrames"] = json!(302);
            }
            let seek = command(
                &listener,
                "POST",
                "/playback/sessions/session/seek",
                200,
                Some(reply),
            )
            .await;
            assert_eq!(seek["body"], json!({"attemptId":"first","positionMs":3500}));
            if seek_ok {
                stream(&listener, "second").await;
            }
        }
        command(&listener, "DELETE", "/playback/sessions/session", 204, None).await;
    };
    let client = async {
        let session = ServerSession::login(&endpoint, "fixture").await.unwrap();
        let result = session
            .create_playback("", "src", None, Some(CUE), &next, &["audio/wav"])
            .await;
        if !created {
            assert!(result.is_err());
            return;
        }
        let mut lease = result.unwrap();
        assert_eq!(lease.cue, Some(CUE));
        assert_eq!(lease.cue_next, next);
        assert_eq!(lease.seek_range_ms, Some((0, 4000)));
        read_stream(&session, &lease).await;
        assert!(session.seek_playback(&mut lease, 4000).await.is_err());
        let sought = session.seek_playback(&mut lease, 3500).await;
        if seek_ok {
            sought.unwrap();
            assert_eq!(lease.attempt_id, "second");
            assert_eq!(lease.position_origin_ms, 3500);
            read_stream(&session, &lease).await;
        } else {
            assert!(sought.is_err());
            assert_eq!(lease.attempt_id, "first");
            assert_eq!(lease.position_origin_ms, 0);
        }
        assert_eq!(lease.cue_next, next);
        session.close_playback(&lease).await.unwrap();
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(peer, client)
    })
    .await
    .expect("Continuous playback fixture timed out");
}

#[tokio::test]
async fn continuous_cues_seek_from_the_first_frame_into_the_last_track() {
    exercise_sequence(Case::Closed).await;
    exercise_sequence(Case::Open).await;
}

#[tokio::test]
async fn continuous_cues_require_exact_boundaries_and_one_combined_duration() {
    exercise_sequence(Case::MissingNext).await;
    exercise_sequence(Case::RoundedPerTrack).await;
    exercise_sequence(Case::TruncatedTail).await;
    exercise_sequence(Case::ChangedSeekBoundary).await;
}

#[tokio::test]
async fn invalid_continuations_are_rejected_before_opening_a_control_socket() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (_, session) = tokio::join!(login(&listener), ServerSession::login(&endpoint, "fixture"));
    let session = session.unwrap();
    for (first, next) in [
        (None, &NEXT[..]),
        (Some(CUE), &NEXT[1..]),
        (Some(CUE), &[CUE][..]),
    ] {
        let error = session
            .create_playback("", "src", None, first, next, &["audio/wav"])
            .await
            .err()
            .unwrap();
        assert_eq!(error, "Invalid CUE segment or source.");
    }
}
