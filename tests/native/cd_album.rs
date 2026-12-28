use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

#[path = "cd_discs.rs"]
mod cd_discs;

type Case = (&'static str, Option<Value>, Option<&'static str>, Value);

async fn fixture(cases: Vec<Case>) -> (ServerSession, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let login = [
            (
                "GET /api/v1/health/ready",
                None,
                None,
                json!({"product":"MusicFS","apiVersion":"1","ready":true,"instanceId":"test","serverVersion":"1"}),
            ),
            (
                "GET /api/v1/auth/status",
                None,
                None,
                json!({"authenticated":true}),
            ),
        ];
        for (path, body, key, reply) in login.into_iter().chain(cases) {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), format!("{path} HTTP/1.1"));
            let mut headers = String::new();
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                headers.push_str(&line.to_lowercase());
            }
            if !path.ends_with("auth/status") && !path.ends_with("health/ready") {
                assert!(headers.contains("cookie: musicfs_access=fixture"));
                assert!(!headers.contains("authorization:"));
            }
            if let Some(expected) = body {
                let size = headers
                    .lines()
                    .find_map(|h| h.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut buf = vec![0; size];
                reader.read_exact(&mut buf).unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&buf).unwrap(), expected);
                assert!(headers.contains("origin: http://127.0.0.1:"));
            }
            if let Some(key) = key {
                assert!(headers.contains(&format!("idempotency-key: {key}\r\n")));
            }
            if let Some(location) = reply.get("redirect").and_then(Value::as_str) {
                write!(stream, "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            let image = path.ends_with("/cover");
            let mime = if image {
                "image/jpeg"
            } else {
                "application/json"
            };
            let bytes = if image {
                vec![0xff, 0xd8, 0xff, 0xd9]
            } else {
                reply.to_string().into_bytes()
            };
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nSet-Cookie: musicfs_access=fixture; Path=/api/v1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
            stream.write_all(&bytes).unwrap();
        }
    });
    (
        ServerSession::login(&endpoint, "fixture").await.unwrap(),
        handle,
    )
}

#[tokio::test]
async fn authenticated_work_cover_does_not_follow_another_origin() {
    let external = TcpListener::bind("127.0.0.1:0").unwrap();
    external.set_nonblocking(true).unwrap();
    let location = format!("http://{}/image", external.local_addr().unwrap());
    let (s, server) = fixture(vec![(
        "GET /api/v1/works/release/cover",
        None,
        None,
        json!({"redirect":location}),
    )])
    .await;
    let error = s
        .work_cover_bytes("/api/v1/works/release/cover")
        .await
        .unwrap_err();
    assert!(error.contains("HTTP 307"));
    assert_eq!(
        external.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    server.join().unwrap();
}

#[tokio::test]
async fn external_work_covers_use_only_declared_hosts_and_cache_the_catalog() {
    let declarations = json!({"items":[{"imageHosts":["coverartarchive.org","*.archive.org"]},{}]});
    let (s, server) = fixture(vec![("GET /api/v1/scrapers", None, None, declarations)]).await;
    for url in [
        "https://archive.org.example/image",
        "https://elsewhere.invalid/image",
    ] {
        assert_eq!(
            s.work_cover_bytes(url).await.unwrap_err(),
            "Unrecognized work cover host."
        );
    }
    assert!(s.work_cover_bytes("/api/v1/auth/status").await.is_err());
    assert!(s
        .work_cover_bytes("https://user@example.org/image")
        .await
        .is_err());
    server.join().unwrap();
}

#[test]
fn work_revisions_and_track_visibility_are_required_server_fields() {
    let mut work = json!({"workId":"a","contentType":"radio","title":"Audio","description":"",
        "externalIds":[],"credits":[],"tags":[],"revision":1,"showInTrackList":false});
    assert!(serde_json::from_value::<Work>(work.clone()).is_ok());
    work.as_object_mut().unwrap().remove("revision");
    assert!(serde_json::from_value::<Work>(work.clone()).is_err());
    work["revision"] = json!(1);
    work.as_object_mut().unwrap().remove("showInTrackList");
    assert!(serde_json::from_value::<Work>(work).is_err());
}

#[tokio::test]
#[ignore = "requires public Cover Art Archive connectivity"]
async fn live_ctdb_cover_downloads_from_the_declared_archive_hosts() {
    let declarations =
        json!({"items":[{"imageHosts":["coverartarchive.org","archive.org","*.archive.org"]}]});
    let (s, server) = fixture(vec![("GET /api/v1/scrapers", None, None, declarations)]).await;
    let bytes = s.work_cover_bytes("https://coverartarchive.org/release/bdb07428-f23b-4b5c-a946-b08f14d1101f/4327376330-250.jpg").await.unwrap();
    assert_eq!(
        image::guess_format(&bytes).unwrap(),
        image::ImageFormat::Jpeg
    );
    server.join().unwrap();
}

#[tokio::test]
async fn cd_directories_create_preview_confirm_edit_and_authenticated_cover() {
    let work = json!({"workId":"release","contentType":"cd_album","title":"CD","description":"Two tracks","tags":[],
        "externalIds":[],"credits":[],"showInTrackList":false,"discToc":"0:150:300","revision":1,"coverPath":"/api/v1/works/release/cover"});
    let source = json!({"providerInstanceId":"cd-instance","name":"CD rips","roots":[{"id":"root","name":"Music"}]});
    let directory = json!({"path":".","directories":[{"path":"Disc 1","name":"Disc 1"}]});
    let image = "data:image/jpeg;base64,/9j/2Q==";
    let selection = json!({"providerInstanceId":"cd-instance","rootId":"root","path":"Disc 1","kind":"cd_dump"});
    let inspection = json!({"title":"CD","description":"Two tracks","credits":[],"coverImage":image,"discToc":"0:150:300"});
    let input = json!({"contentType":"cd_album","title":"CD","description":"Two tracks","credits":[],"externalIds":[],"tags":[],
        "showInTrackList":false,"coverImage":image,"discToc":"0:150:300"});
    let package = json!({"packageId":"pkg","workId":"release","kind":"cd_dump","providerInstanceId":"cd-instance",
        "rootId":"root","relativePath":"Disc 1","revision":1});
    let preview = json!({"previewId":"view","workId":"release","package":package,"warnings":[],"counts":{"directories":1,"attachments":1,"audio":2}});
    let mut updated = work.clone();
    updated["revision"] = json!(2);
    updated["description"] = json!("Edited");
    let update = json!({"expectedRevision":1,"title":"CD","description":"Edited","externalIds":[],"credits":[],"tags":[],"showInTrackList":false,"discs":[]});
    let (s, server) = fixture(vec![
        ("GET /api/v1/cd-album-draft/package-sources",None,None,json!({"items":[source]})),
        ("GET /api/v1/cd-album-draft/package-directories?providerInstanceId=cd-instance&rootId=root&path=.",None,None,directory),
        ("POST /api/v1/cd-album-draft/inspect",Some(selection.clone()),None,inspection),
        ("POST /api/v1/works",Some(input),Some("create"),work.clone()),
        ("POST /api/v1/works/release/package-previews",Some(selection),None,preview),
        ("POST /api/v1/works/release/packages",Some(json!({"previewId":"view"})),Some("confirm"),package),
        ("GET /api/v1/works/release/cover",None,None,Value::Null),
        ("PUT /api/v1/works/release",Some(update),Some("edit"),updated.clone()),
        ("GET /api/v1/works?contentType=cd_album&limit=40&q=Night+wind&tag=Moon&after=cursor",None,None,json!({"items":[updated], "nextAfter":null})),
    ]).await;
    let source = s.cd_sources().await.unwrap().remove(0);
    let mut location = CdLocation {
        provider_instance_id: source.provider_instance_id,
        root_id: source.roots[0].id.clone(),
        path: ".".into(),
    };
    location.path = s.cd_directories(&location).await.unwrap().directories[0]
        .path
        .clone();
    let data = s.inspect_cd(&location).await.unwrap();
    let input = CdAlbumInput {
        title: data.title,
        description: data.description,
        credits: data.credits,
        disc_toc: data.disc_toc,
        cover_image: data.cover_image,
        ..Default::default()
    };
    let work = s.create_cd_album(&input, "create").await.unwrap();
    let view = s.preview_cd(&work.work_id, &location).await.unwrap();
    assert_eq!(view.counts.audio, 2);
    s.confirm_cd(&work.work_id, &view.preview_id, "confirm")
        .await
        .unwrap();
    assert_eq!(
        s.work_cover_bytes(work.cover_path.as_deref().unwrap())
            .await
            .unwrap(),
        [255, 216, 255, 217]
    );
    let mut edit = CdAlbumInput::from(&work);
    edit.description = "Edited".into();
    assert_eq!(
        s.update_cd_album(&work.work_id, work.revision, &edit, "edit")
            .await
            .unwrap()
            .revision,
        2
    );
    assert_eq!(
        s.works_filtered("cd_album", "Night wind", "Moon", Some("cursor"))
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    assert!(s.cover_bytes("/api/v1/works/../cover").await.is_err());
    server.join().unwrap();
}

#[tokio::test]
async fn cd_title_and_toc_queries_apply_selected_edition_and_signed_candidate() {
    let text = json!({"pluginId":"musicfs.scraper.discogs","name":"Catalog","available":true,"fields":["albumDetails","lyrics"]});
    let gd3 = json!({"pluginId":"musicfs.scraper.gd3","name":"GD3","available":true,"fields":["albumDetails"],"requiresDiscToc":true,"externalIdNamespace":"gd3"});
    let (toc, id) = ("0:150:300", "82");
    let summary = json!({"id":id,"title":"Release","candidateToken":"summary"});
    let full = json!({"id":id,"title":"Release","album":"Edition","artist":"Band","candidateToken":"signed","description":"A concert",
        "imageUrl":"https://coverartarchive.org/release/82/front","tracks":[{"title":"Prelude","disc":1,"number":1},{"title":"Finale","disc":1,"number":2}]});
    let (s, server) = fixture(vec![
        ("GET /api/v1/scrapers",None,None,json!({"items":[text,gd3]})),
        ("POST /api/v1/scrapers/musicfs.scraper.discogs/search",Some(json!({"field":"albumDetails","query":{"title":"Release"}})),None,json!({"items":[summary]})),
        ("POST /api/v1/scrapers/musicfs.scraper.gd3/search",Some(json!({"field":"albumDetails","query":{"discToc":toc}})),None,json!({"items":[summary]})),
        ("POST /api/v1/scrapers/musicfs.scraper.gd3/search",Some(json!({"field":"albumDetails","query":{"discToc":toc,"externalId":id}})),None,json!({"items":[full]})),
        ("PUT /api/v1/works/album/scraped-fields/albumDetails",Some(json!({"expectedRevision":2,"pluginId":"musicfs.scraper.gd3","candidateToken":"signed"})),Some("select"),json!({"revision":3})),
    ]).await;
    let sources = s.cd_scrapers().await.unwrap();
    assert_eq!(sources[0].fields, ["albumDetails"]);
    assert_eq!(
        s.search_cd(&sources[0], "albumDetails", "Release", toc, "")
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(s
        .search_cd(&sources[1], "albumDetails", "Release", "", "")
        .await
        .is_err());
    let matches = s
        .search_cd(&sources[1], "albumDetails", "", toc, "")
        .await
        .unwrap();
    let items = s
        .search_cd(&sources[1], "albumDetails", "", toc, &matches[0].id)
        .await
        .unwrap();
    let mut input = CdAlbumInput {
        cover_image: Some("local".into()),
        ..Default::default()
    };
    input.apply_candidate("albumDetails", &items[0], Some(toc));
    assert_eq!(input.title, "Edition");
    assert_eq!(input.description, "A concert");
    assert_eq!(input.discs[0].tracks[1].title, "Finale");
    assert_eq!(input.disc_toc.as_deref(), Some(toc));
    assert_eq!(input.credits[0].name, "Band");
    assert!(input.cover_image.is_none());
    assert_eq!(
        s.select_cd_candidate(
            "album",
            2,
            &sources[1].plugin_id,
            "albumDetails",
            &items[0],
            "select"
        )
        .await
        .unwrap(),
        3
    );
    server.join().unwrap();
}
