use super::*;

#[tokio::test]
async fn inspect_create_import_edit_and_clear_multi_disc_album() {
    let image = "data:image/png;base64,aW1hZ2U=";
    let discs = json!([
        {"number":1,"tracks":[{"number":1,"composer":"A","title":"First","source":"CD1/01.flac"}]},
        {"number":2,"coverImage":image,"tracks":[
            {"number":1,"composer":"","title":"Second","source":"CD2/01.flac",
             "cue":{"startFrames":0,"endFrames":225}},
            {"number":2,"composer":"","title":"Final","source":"CD2/01.flac",
             "cue":{"startFrames":225}},
            {"number":3,"composer":"","title":"Unlinked"}
        ]}
    ]);
    let selection =
        json!({"providerInstanceId":"rip","rootId":"root","path":"Album","kind":"cd_dump"});
    let draft = json!({"title":"Set","description":"","credits":[],"discs":discs});
    let mut create = draft.clone();
    create["contentType"] = json!("cd_album");
    create["showInTrackList"] = json!(false);
    create["tags"] = json!([]);
    create["externalIds"] = json!([]);
    let mut work = create.clone();
    work["workId"] = json!("album");
    work["revision"] = json!(1);
    let package = json!({
        "packageId":"pkg","workId":"album","kind":"cd_dump","name":"Album",
        "providerInstanceId":"rip","rootId":"root","relativePath":"Album","revision":1,
        "nodes": [
            {"nodeId":"n1","parentId":"d1","name":"01.flac","path":"CD1/01.flac","kind":"audio",
             "order":1,"sourceTrackId":"s1","track":{"sourceTrackId":"s1","availability":"available","composers":["A"]}},
            {"nodeId":"n2","parentId":"d2","name":"Display name","path":"CD2/01.flac","kind":"audio",
             "order":1,"sourceTrackId":"s2","track":{"sourceTrackId":"s2","availability":"available","composers":null}}
        ]
    });
    let preview = json!({"previewId":"preview","workId":"album","package":package,"warnings":[],
        "counts":{"directories":2,"attachments":0,"audio":2}});
    let mut edit = create.clone();
    edit.as_object_mut().unwrap().remove("contentType");
    edit["expectedRevision"] = json!(1);
    edit["discs"][1]["tracks"][0]["title"] = json!("Edited");
    let mut edited = work.clone();
    edited["discs"] = edit["discs"].clone();
    edited["revision"] = json!(2);
    let mut clear = edit.clone();
    clear["discs"] = json!([]);
    clear["expectedRevision"] = json!(2);
    let mut cleared = work.clone();
    cleared.as_object_mut().unwrap().remove("discs");
    cleared["revision"] = json!(3);
    let (session, server) = fixture(vec![
        (
            "POST /api/v1/cd-album-draft/inspect",
            Some(selection.clone()),
            None,
            draft,
        ),
        (
            "POST /api/v1/works",
            Some(create),
            Some("create"),
            work.clone(),
        ),
        (
            "POST /api/v1/works/album/package-previews",
            Some(selection),
            None,
            preview,
        ),
        (
            "POST /api/v1/works/album/packages",
            Some(json!({"previewId":"preview"})),
            Some("import"),
            package.clone(),
        ),
        ("GET /api/v1/works/album", None, None, work),
        (
            "GET /api/v1/works/album/packages",
            None,
            None,
            json!({"items":[package]}),
        ),
        ("PUT /api/v1/works/album", Some(edit), Some("edit"), edited),
        (
            "PUT /api/v1/works/album",
            Some(clear),
            Some("clear"),
            cleared,
        ),
    ])
    .await;
    let location = CdLocation {
        provider_instance_id: "rip".into(),
        root_id: "root".into(),
        path: "Album".into(),
    };
    let found = session.inspect_cd(&location).await.unwrap();
    let input = CdAlbumInput {
        title: found.title,
        discs: found.discs,
        ..Default::default()
    };
    let created = session.create_cd_album(&input, "create").await.unwrap();
    assert_eq!(created.discs[1].cover_image.as_deref(), Some(image));
    let tracks = &created.discs[1].tracks;
    assert_eq!(tracks[0].cue.unwrap().end_frames, Some(225));
    assert_eq!(tracks[1].cue.unwrap().start_frames, 225);
    assert_eq!(tracks[1].cue.unwrap().end_frames, None);
    assert!(tracks[2].source.is_empty());
    let preview = session.preview_cd("album", &location).await.unwrap();
    session
        .confirm_cd("album", &preview.preview_id, "import")
        .await
        .unwrap();
    let detail = session.work_detail("album").await.unwrap();
    let nodes = &detail.packages[0].audio;
    assert_eq!(nodes[0].composers, ["A"]);
    assert_eq!(
        nodes[1].relative_path(),
        detail.work.discs[1].tracks[0].source
    );
    let mut input = CdAlbumInput::from(&detail.work);
    input.discs[1].tracks[0].title = "Edited".into();
    let edited = session
        .update_cd_album("album", 1, &input, "edit")
        .await
        .unwrap();
    assert_eq!(edited.discs, input.discs);
    input.discs.clear();
    let cleared = session
        .update_cd_album("album", 2, &input, "clear")
        .await
        .unwrap();
    assert!(cleared.discs.is_empty());
    server.join().unwrap();
}

fn candidate(tracks: Value) -> CdCandidate {
    serde_json::from_value(json!({
        "id":"candidate", "title":"Set", "candidateToken":"token","tracks":tracks
    }))
    .unwrap()
}

#[test]
fn cue_malformed_ranges_never_turn_into_whole_file_bindings() {
    for cue in [
        json!(null),
        json!({"startFrames":75,"endFrames":null}),
        json!({"startFrames":75,"endFrames":75}),
        json!({"startFrames":6480000}),
        json!({"startFrames":0,"endFrames":6480001}),
        json!({"startFrames":0,"endFrame":75}),
    ] {
        let data =
            json!({"number":1,"composer":"","title":"Segment","source":"album.flac","cue":cue});
        assert!(serde_json::from_value::<crate::cd_album::DiscTrack>(data).is_err());
    }
}

#[test]
fn scraped_discs_keep_sources_and_covers_only_for_unambiguous_matches() {
    let mut input = CdAlbumInput {
        discs: serde_json::from_value(json!([
            {"number":0,"coverImage":"image","tracks":[
                {"number":1,"composer":"Credit","title":"Original","source":"01.flac",
                 "cue":{"startFrames":75,"endFrames":225}}
            ]}
        ]))
        .unwrap(),
        ..Default::default()
    };
    let mut single = input.clone();
    single.apply_candidate(
        "albumTracks",
        &candidate(json!([
            {"disc":1,"title":"No number"},
            {"disc":1,"number":1,"title":"Named"}
        ])),
        None,
    );
    assert_eq!(single.discs[0].number, 1);
    assert_eq!(single.discs[0].cover_image.as_deref(), Some("image"));
    assert_eq!(single.discs[0].tracks[0].number, 2);
    assert!(single.discs[0].tracks[0].source.is_empty());
    assert_eq!(single.discs[0].tracks[1].composer, "Credit");
    assert_eq!(single.discs[0].tracks[1].source, "01.flac");
    assert_eq!(single.discs[0].tracks[1].cue.unwrap().start_frames, 75);
    assert!(single.discs[0].tracks[0].cue.is_none());
    let set = candidate(json!([
        {"disc":1,"number":1,"title":"First"},
        {"disc":2,"number":1,"title":"Second","composer":"B"}
    ]));
    input.apply_candidate("albumDetails", &set, Some("0:150"));
    assert_eq!(input.discs.len(), 2);
    assert!(input.disc_toc.is_none());
    for disc in &input.discs {
        assert!(disc.tracks[0].source.is_empty());
        assert!(disc.tracks[0].cue.is_none());
        assert!(disc.cover_image.is_none());
    }
    input.discs[1].tracks[0].source = "CD2/01.flac".into();
    input.discs[1].cover_image = Some("cover-2".into());
    input.apply_candidate("albumTracks", &set, None);
    assert_eq!(input.discs[1].tracks[0].source, "CD2/01.flac");
    assert_eq!(input.discs[1].cover_image.as_deref(), Some("cover-2"));
    assert!(input.discs[0].tracks[0].source.is_empty());
}
