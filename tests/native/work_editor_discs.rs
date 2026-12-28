use super::*;

fn inspection() -> CdInspection {
    serde_json::from_value(json!({
        "title":"Album","description":"01. Opening","credits":[],
        "discs":[
            {"number":0,"tracks":[{"number":1,"composer":"A","title":"Opening","source":"01.flac"}]},
            {"number":2,"tracks":[{"number":1,"composer":"B","title":"Finale","source":"CD2/01.flac"}]}
        ]
    })).unwrap()
}

#[test]
fn edited_discs_keep_manual_fields_but_drop_paths_on_directory_change() {
    let mut dialog = Dialog::new(&kind("cd_album"), None, None);
    dialog.location_changed(Some(location::Change::Inspect(inspection())));
    assert!(dialog.data.description.is_empty());
    assert_eq!(dialog.data.discs[1].tracks[0].source, "CD2/01.flac");
    dialog.data.discs[0].tracks[0].title = "Edited".into();
    dialog.location_changed(Some(location::Change::Select(None)));
    assert_eq!(dialog.data.discs[0].tracks[0].title, "Edited");
    assert!(dialog
        .data
        .discs
        .iter()
        .flat_map(|d| &d.tracks)
        .all(|t| t.source.is_empty()));
    dialog.location_changed(Some(location::Change::Inspect(inspection())));
    assert_eq!(dialog.data.discs[0].tracks[0].title, "Edited");
    assert!(dialog.data.discs[0].tracks[0].source.is_empty());
}

#[test]
fn validate_disc_and_track_identity_before_submitting() {
    let mut input = CdAlbumInput::default();
    fields::apply_inspection(&mut input, &inspection());
    input.disc_toc = Some("0:150".into());
    assert!(fields::normalized(&input, "").unwrap().disc_toc.is_none());
    input.discs[1].number = 0;
    assert!(fields::normalized(&input, "").is_err());
    input.discs[1].number = 2;
    input.discs[1].tracks[0].source = "01.flac".into();
    assert!(fields::normalized(&input, "").is_err());
    input.discs[1].tracks[0].source.clear();
    let duplicate = input.discs[1].tracks[0].clone();
    input.discs[1].tracks.push(duplicate);
    assert!(fields::normalized(&input, "").is_err());
    input.discs[1].tracks[1].number = 2;
    assert!(fields::normalized(&input, "").is_ok());
    input.discs.pop();
    assert_eq!(
        fields::normalized(&input, "").unwrap().disc_toc.as_deref(),
        Some("0:150")
    );
}

#[test]
fn editing_a_gallery_entry_loads_details_and_allows_rebinding_and_clearing_discs() {
    let summary = json!({
        "workId":"album","revision":1,"contentType":"cd_album","title":"Album",
        "description":"","credits":[],"tags":[],"showInTrackList":false
    });
    let mut detail = summary.clone();
    detail["discs"] = json!(inspection().discs);
    detail["revision"] = json!(2);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(http_fixture::session(move |url| match url.path() {
        "/api/v1/works/album" => detail.clone(),
        "/api/v1/works/album/packages" => json!({"items":[{
            "workId":"album","packageId":"pkg","name":"Album","kind":"cd_dump",
            "nodes":[{"nodeId":"src","parentId":"root","name":"03.flac","path":"Bonus/03.flac",
                "kind":"audio","order":3,"sourceTrackId":"version","track":null}]
        }]}),
        _ => json!({}),
    }));
    let activity = server.listen_activity(|| {});
    let player = Player::new(|_| Err("Unexpected playback".into())).unwrap();
    let mut panel = Panel::new(Services {
        runtime: rt.handle(),
        server: &server,
        activity: &activity,
        player: &player,
    });
    panel
        .editor
        .edit(&kind("cd_album"), &serde_json::from_value(summary).unwrap());
    let first = panel.frame(vec![]);
    assert!(first
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some(tr("保存")) && n.is_disabled()));
    let end = Instant::now() + Duration::from_secs(5);
    while panel.editor.dialog.as_ref().unwrap().detail.is_some() {
        panel.frame(vec![]);
        assert!(Instant::now() < end, "CD details did not load");
        std::thread::sleep(Duration::from_millis(8));
    }
    let draft = panel.editor.dialog.as_ref().unwrap();
    assert_eq!(draft.original.as_ref().unwrap().revision, 2);
    assert_eq!(draft.data.discs.len(), 2);
    panel.field_action("关联音频", Role::ComboBox, Action::Click);
    panel.click("Bonus/03.flac");
    let discs = &panel.editor.dialog.as_ref().unwrap().data.discs;
    assert_eq!(discs[0].number, 0);
    assert_eq!(discs[0].tracks[0].source, "Bonus/03.flac");
    assert_eq!(discs[1].tracks[0].source, "CD2/01.flac");
    panel.field_action("关联音频", Role::ComboBox, Action::Click);
    panel.click("解除关联");
    assert!(
        panel.editor.dialog.as_ref().unwrap().data.discs[0].tracks[0]
            .source
            .is_empty()
    );
    for _ in 0..2 {
        panel.click("移除碟片");
        panel.click("确认移除碟片");
    }
    assert!(panel.editor.dialog.as_ref().unwrap().data.discs.is_empty());
    panel.click("添加曲目");
    assert_eq!(panel.editor.dialog.as_ref().unwrap().data.discs.len(), 1);
}
