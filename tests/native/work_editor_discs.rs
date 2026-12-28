use super::*;
use musicfs_server_adapter::cd_album::CueRange;

fn cue(start_frames: u32, end_frames: Option<u32>) -> CueRange {
    CueRange {
        start_frames,
        end_frames,
    }
}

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
    let mut found = inspection();
    found.discs[0].tracks[0].cue = Some(cue(75, Some(300)));
    dialog.location_changed(Some(location::Change::Inspect(found)));
    assert!(dialog.data.description.is_empty());
    assert_eq!(dialog.data.discs[0].tracks[0].cue, Some(cue(75, Some(300))));
    assert_eq!(dialog.data.discs[1].tracks[0].source, "CD2/01.flac");
    dialog.data.discs[0].tracks[0].title = "Edited".into();
    dialog.location_changed(Some(location::Change::Select(None)));
    assert_eq!(dialog.data.discs[0].tracks[0].title, "Edited");
    assert!(dialog
        .data
        .discs
        .iter()
        .flat_map(|d| &d.tracks)
        .all(|t| t.source.is_empty() && t.cue.is_none()));
    dialog.location_changed(Some(location::Change::Inspect(inspection())));
    assert_eq!(dialog.data.discs[0].tracks[0].title, "Edited");
    assert!(dialog.data.discs[0].tracks[0].source.is_empty());
}

#[test]
fn cue_ranges_allow_touching_intervals_across_discs_without_reordering() {
    let mut input = CdAlbumInput::default();
    fields::apply_inspection(&mut input, &inspection());
    input.discs[1].tracks[0].source = "01.flac".into();
    input.discs[0].tracks[0].cue = Some(cue(300, None));
    input.discs[1].tracks[0].cue = Some(cue(75, Some(300)));
    assert_eq!(fields::normalized(&input, "").unwrap().discs, input.discs);

    for overlap in [cue(75, Some(301)), cue(75, None), cue(300, Some(450))] {
        input.discs[1].tracks[0].cue = Some(overlap);
        assert!(fields::normalized(&input, "").is_err());
    }
    input.discs[0].tracks[0].cue = None;
    assert!(fields::normalized(&input, "").is_err());
    input.discs[1].tracks[0].source = "CD2/01.flac".into();
    assert!(fields::normalized(&input, "").is_ok());
}

#[test]
fn cue_ranges_require_a_source_and_valid_frames_within_one_day() {
    let mut input = CdAlbumInput::default();
    fields::apply_inspection(&mut input, &inspection());
    let limit = CueRange::LIMIT;
    input.discs[0].tracks[0].cue = Some(cue(limit - 1, Some(limit)));
    assert!(fields::normalized(&input, "").is_ok());
    for invalid in [
        cue(limit, None),
        cue(0, Some(limit + 1)),
        cue(10, Some(10)),
        cue(20, Some(5)),
    ] {
        input.discs[0].tracks[0].cue = Some(invalid);
        assert!(fields::normalized(&input, "").is_err());
    }
    input.discs[0].tracks[0].cue = Some(cue(0, None));
    input.discs[0].tracks[0].source.clear();
    assert!(fields::normalized(&input, "").is_err());
    input.discs[0].tracks[0].cue = None;
    assert!(fields::normalized(&input, "").is_ok());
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
    detail["discs"][0]["tracks"][0]["cue"] = json!({"startFrames":4653,"endFrames":6000});
    detail["revision"] = json!(2);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(http_fixture::session(move |url| match url.path() {
        "/api/v1/works/album" => detail.clone(),
        "/api/v1/works/album/packages" => json!({"items":[{
            "workId":"album","packageId":"pkg","name":"Album","kind":"cd_dump",
            "nodes":[{"nodeId":"first","parentId":"root","name":"01.flac","path":"01.flac",
                "kind":"audio","order":1,"sourceTrackId":"first-version","track":null},
                {"nodeId":"src","parentId":"root","name":"03.flac","path":"Bonus/03.flac",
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
    let tree = panel.frame(vec![]);
    assert!(tree
        .nodes
        .iter()
        .any(|(_, n)| { n.role() == Role::ComboBox && n.value() == Some("CUE 01:02:03") }));
    panel.field_action("关联音频", Role::ComboBox, Action::Click);
    panel.click("01.flac");
    assert_eq!(
        panel.editor.dialog.as_ref().unwrap().data.discs[0].tracks[0].cue,
        Some(cue(4653, Some(6000)))
    );
    panel.field_action("关联音频", Role::ComboBox, Action::Click);
    panel.click("Bonus/03.flac");
    let discs = &panel.editor.dialog.as_ref().unwrap().data.discs;
    assert_eq!(discs[0].number, 0);
    assert_eq!(discs[0].tracks[0].source, "Bonus/03.flac");
    assert!(discs[0].tracks[0].cue.is_none());
    assert_eq!(discs[1].tracks[0].source, "CD2/01.flac");
    panel.editor.dialog.as_mut().unwrap().data.discs[0].tracks[0].cue = Some(cue(75, None));
    panel.field_action("关联音频", Role::ComboBox, Action::Click);
    panel.click("解除关联");
    let track = &panel.editor.dialog.as_ref().unwrap().data.discs[0].tracks[0];
    assert!(track.source.is_empty() && track.cue.is_none());
    for _ in 0..2 {
        panel.click("移除碟片");
        panel.click("确认移除碟片");
    }
    assert!(panel.editor.dialog.as_ref().unwrap().data.discs.is_empty());
    panel.click("添加曲目");
    assert_eq!(panel.editor.dialog.as_ref().unwrap().data.discs.len(), 1);
}
