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
