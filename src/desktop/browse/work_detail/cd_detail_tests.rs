use super::{tests::node, *};
use crate::browse::work_detail::AudioNode;
use egui::accesskit::{Action, ActionRequest, TreeUpdate};
use musicfs_server_adapter::cd_album::{AlbumDisc, CueRange, DiscTrack};

fn package(audio: Vec<AudioNode>) -> PackageAudio {
    PackageAudio {
        id: "album".into(),
        name: "Album".into(),
        kind: "cd_dump".into(),
        audio,
    }
}

fn disc(number: u16, source: &str) -> AlbumDisc {
    AlbumDisc {
        number,
        tracks: vec![DiscTrack {
            number: 1,
            title: format!("Title {number}"),
            composer: "A-B".into(),
            source: source.into(),
            cue: None,
        }],
        cover_image: None,
    }
}

fn work(discs: Vec<AlbumDisc>) -> Work {
    serde_json::from_value(serde_json::json!({
        "workId":"work", "contentType":"cd_album", "title":"Album",
        "description":"", "credits":[], "tags":[], "showInTrackList":false,
        "discs":discs, "revision":1
    }))
    .unwrap()
}

fn frames<'a>(
    pack: &'a PackageAudio,
    current: Option<ActiveRecording<'a>>,
) -> impl Fn(&mut Album, Vec<egui::Event>) -> (TreeUpdate, Option<BrowseAction>) + 'a {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    style::apply(&ctx, "dark", "default");
    move |album, events| {
        let mut action = None;
        let output = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = show(ui, pack, album, current);
                });
            },
        );
        (output.platform_output.accesskit_update.unwrap(), action)
    }
}

fn click(tree: &TreeUpdate, label: &str) -> Vec<egui::Event> {
    let target = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(label))
        .unwrap_or_else(|| panic!("Missing control: {label}"))
        .0;
    vec![egui::Event::AccessKitActionRequest(ActionRequest {
        action: Action::Click,
        target,
        data: None,
    })]
}

#[test]
fn explicit_source_wins_and_a_different_copy_can_supply_the_same_recording() {
    let mut pack = package(vec![
        node("CD 01/FLAC", "flac", "lossless"),
        node("MP3/Album Disc1", "mp3", "chosen"),
        node("CD 02", "wav", "other-disc"),
        node("Bonus/CD 1", "ogg", "bonus"),
    ]);
    // 编辑器重排碟号后，播放仍按源路径所在的第一碟选择。
    let work = work(vec![disc(3, &pack.audio[1].relative_path())]);
    let album = Album::from_work(&pack, &work);
    assert_eq!(album.current, 3);
    assert_eq!(album.formats, ["FLAC", "MP3"]);
    let track = &album.discs[&3][0];
    assert_eq!(queue_recording(track, &pack, "").unwrap().id, "chosen");
    assert_eq!(
        queue_recording(track, &pack, "FLAC").unwrap().id,
        "lossless"
    );
    assert_eq!(album.unlisted, [2, 3].into());
    pack.audio[1].source_track_id = None;
    assert_eq!(queue_recording(track, &pack, "MP3").unwrap().id, "lossless");
    pack.audio.remove(1);
    let copy = Album::from_work(&pack, &work);
    assert_eq!(
        queue_recording(&copy.discs[&3][0], &pack, "").unwrap().id,
        "lossless"
    );
}

#[test]
fn ambiguous_versions_and_separately_bound_files_stay_separate() {
    let pack = package(vec![
        node("CD1/FLAC", "flac", "first"),
        node("FLAC/CD1", "flac", "second"),
    ]);
    let source = node("CD1", "wav", "missing").relative_path();
    let album = Album::from_work(&pack, &work(vec![disc(1, &source)]));
    assert!(album.discs[&1][0].versions.is_empty());
    assert_eq!(album.unlisted.len(), 2);

    let pack = package(vec![node("", "flac", "first"), node("", "mp3", "second")]);
    let album = Album::from_work(
        &pack,
        &work(vec![
            disc(1, &pack.audio[0].relative_path()),
            disc(2, &pack.audio[1].relative_path()),
        ]),
    );
    assert_eq!(
        queue_recording(&album.discs[&1][0], &pack, "MP3")
            .unwrap()
            .id,
        "first"
    );
    assert_eq!(
        queue_recording(&album.discs[&2][0], &pack, "FLAC")
            .unwrap()
            .id,
        "second"
    );
    assert!(album.unlisted.is_empty());
}

#[test]
fn cue_track_list_is_visible_without_playing_the_whole_file_for_each_track() {
    let pack = package(vec![node("Disc 1", "flac", "whole-disc")]);
    let mut work = work(vec![disc(0, ""), disc(1, "")]);
    work.description = "01. A-B - Title 0\n\nDisc 1\n01. Title 1".into();
    let album = Album::from_work(&pack, &work);
    assert_eq!(album.current, 1);
    assert!(album.matches_description);
    assert!(album
        .discs
        .values()
        .flatten()
        .all(|t| queue_recording(t, &pack, "").is_none()));
    assert_eq!(album.unlisted, [0].into());
    work.description.push_str("\nAdditional liner notes");
    assert!(!Album::from_work(&pack, &work).matches_description);
    let album = Album::from_work(&package(vec![]), &work);
    assert_eq!(album.discs.len(), 2);
    assert!(album.unlisted.is_empty());
}

#[test]
fn disc_tabs_play_only_the_selected_disc_in_track_order_and_skip_missing_sources() {
    let mut last = node("CD2", "wav", "last");
    last.filename = "03. Last.wav".into();
    let pack = package(vec![
        node("CD1", "flac", "first-disc"),
        node("CD2", "flac", "first"),
        last,
    ]);
    let mut second = disc(2, &pack.audio[1].relative_path());
    second.tracks.insert(
        0,
        DiscTrack {
            title: "Finale".into(),
            number: 3,
            source: pack.audio[2].relative_path(),
            ..Default::default()
        },
    );
    second.tracks.push(DiscTrack {
        title: "Missing".into(),
        number: 2,
        ..Default::default()
    });
    let mut album = Album::from_work(
        &pack,
        &work(vec![
            disc(1, &pack.audio[0].relative_path()),
            second,
            AlbumDisc::default(),
        ]),
    );
    let frame = frames(&pack, None);
    let (tree, _) = frame(&mut album, vec![]);
    let (tree, _) = frame(&mut album, click(&tree, "Disc 2"));
    assert_eq!(album.current, 2);
    let (tree, action) = frame(&mut album, click(&tree, tr("播放此碟")));
    let Some(BrowseAction::PlayAll(queue)) = action else {
        panic!("Expected disc playback")
    };
    assert_eq!(
        queue.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["first", "last"]
    );
    assert_eq!(queue[0].title, "Title 2");
    assert_eq!(queue[1].title, "Finale");
    assert!(queue.iter().all(|t| t.source_only));
    assert!(queue
        .iter()
        .all(|t| t.cue.is_none() && t.duration_ms == Some(10_000)));
    let (tree, _) = frame(&mut album, click(&tree, tr("未编号")));
    assert_eq!(album.current, 0);
    let (_, action) = frame(&mut album, click(&tree, tr("播放此碟")));
    assert!(action.is_none());
}

fn split_disc(source: &str) -> Work {
    let mut disc = disc(1, source);
    disc.tracks[0].title = "Intro".into();
    disc.tracks[0].cue = Some(CueRange {
        start_frames: 75,
        end_frames: Some(300),
    });
    disc.tracks.push(DiscTrack {
        number: 2,
        title: "Finale".into(),
        source: source.into(),
        cue: Some(CueRange {
            start_frames: 300,
            end_frames: None,
        }),
        ..Default::default()
    });
    work(vec![disc])
}

#[test]
fn cue_rows_play_independent_ranges_from_one_file_and_keep_the_original() {
    let pack = package(vec![node("Disc 1", "flac", "whole-disc")]);
    let work = split_disc(&pack.audio[0].relative_path());
    let mut album = Album::from_work(&pack, &work);
    assert_eq!(album.unlisted, [0].into());
    let whole = queue_track(&pack.audio[0]).unwrap();
    assert!(whole.cue.is_none());
    assert_eq!(whole.duration_ms, Some(10_000));

    let frame = frames(&pack, None);
    let (tree, _) = frame(&mut album, vec![]);
    for duration in ["0:03", "0:06"] {
        assert!(tree.nodes.iter().any(|(_, n)| n.value() == Some(duration)));
    }
    for (title, start, end, duration) in [
        ("Intro", 75, Some(300), 3_000),
        ("Finale", 300, None, 6_000),
    ] {
        let (_, action) = frame(&mut album, click(&tree, title));
        let Some(BrowseAction::Play(item)) = action else {
            panic!("Expected track playback")
        };
        assert_eq!(item.id, "whole-disc");
        assert_eq!(item.source_track_id.as_deref(), Some("whole-disc"));
        assert_eq!(item.title, title);
        let cue = item.cue.unwrap();
        assert_eq!((cue.start_frames, cue.end_frames), (start, end));
        assert_eq!(item.duration_ms, Some(duration));
    }
    let (_, action) = frame(&mut album, click(&tree, tr("播放此碟")));
    let Some(BrowseAction::PlayAll(queue)) = action else {
        panic!("Expected disc playback")
    };
    assert_eq!(queue.len(), 2);
    assert_eq!(queue[0].id, queue[1].id);
    assert_eq!(queue[0].cue.unwrap().end_frames, Some(300));
    assert_eq!(queue[1].cue.unwrap().start_frames, 300);
    assert_eq!(queue[1].cue.unwrap().end_frames, None);
}

#[test]
fn cue_ranges_share_alternate_encodings_but_not_other_discs() {
    let mut pack = package(vec![
        node("Disc 1/FLAC", "flac", "lossless"),
        node("MP3/CD1", "mp3", "portable"),
        node("Disc 2", "wav", "other"),
    ]);
    pack.audio[1].duration_ms = None;
    let work = split_disc(&pack.audio[0].relative_path());
    let album = Album::from_work(&pack, &work);
    assert_eq!(album.formats, ["FLAC", "MP3"]);
    let tracks = &album.discs[&1];
    let first = queue_recording(&tracks[0], &pack, "MP3").unwrap();
    let last = queue_recording(&tracks[1], &pack, "MP3").unwrap();
    assert_eq!(first.id, "portable");
    assert_eq!(last.id, "portable");
    assert_eq!(first.duration_ms, Some(3_000));
    assert_eq!(last.duration_ms, None);
    assert_eq!(last.cue.unwrap().start_frames, 300);
    assert_eq!(album.unlisted.len(), 3);
    pack.audio.remove(0);
    let copy = Album::from_work(&pack, &work);
    for track in &copy.discs[&1] {
        assert_eq!(queue_recording(track, &pack, "").unwrap().id, "portable");
    }
}

#[test]
fn cue_highlight_follows_the_active_segment_and_the_opened_source() {
    use musicfs_player_core::Status;
    let pack = package(vec![node("Disc 1", "flac", "whole-disc")]);
    let work = split_disc(&pack.audio[0].relative_path());
    let mut album = Album::from_work(&pack, &work);
    let first = queue_recording(&album.discs[&1][0], &pack, "").unwrap();
    let last = queue_recording(&album.discs[&1][1], &pack, "").unwrap();
    let whole = queue_track(&pack.audio[0]).unwrap();
    let source = Some("whole-disc");
    for (status, id, track, expected) in [
        (
            Status::Loading,
            source,
            &first,
            Some(("Intro", tr("正在加载…"))),
        ),
        (
            Status::Playing,
            source,
            &last,
            Some(("Finale", tr("正在播放"))),
        ),
        (
            Status::Paused,
            source,
            &last,
            Some(("Finale", tr("已暂停"))),
        ),
        (Status::Playing, source, &whole, None),
        (Status::Playing, Some("another-copy"), &last, None),
        (Status::Playing, None, &last, None),
        (Status::Idle, source, &last, None),
        (Status::Ended, source, &last, None),
        (Status::Error, source, &last, None),
    ] {
        let current = ActiveRecording::new(status, id, Some(track));
        let (tree, _) = frames(&pack, current)(&mut album, vec![]);
        let marked = tree
            .nodes
            .iter()
            .filter_map(|(_, node)| {
                let title = node.label()?;
                matches!(title, "Intro" | "Finale").then_some((title, node.description()?))
            })
            .collect::<Vec<_>>();
        assert_eq!(marked, expected.as_slice(), "{status:?} {id:?}");
    }
}
