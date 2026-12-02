use super::*;
use crate::ui::data::CategoryTab;

fn catalog_response(url: &url::Url) -> Value {
    let mut track = json!({
        "trackId":"song", "title":"A song",
        "artists":[{"artistId":"artist-1", "name":"Artist credit"}],
        "albums":[{"albumId":"album-1", "name":"Album credit"}]
    });
    match url.path() {
        "/api/v1/library/albums" | "/api/v1/library/artists" => {
            if !url.query_pairs().any(|(k, v)| k == "q" && v == "demo") {
                return json!({"items":[]});
            }
            let item = if url.path().ends_with("albums") {
                json!({"albumId":"album-1","name":"Album match","trackCount":1})
            } else {
                json!({"artistId":"artist-1","name":"Artist match","trackCount":1})
            };
            json!({"items":[item]})
        }
        "/api/v1/library/tracks" => json!({"items":[track]}),
        "/api/v1/library/favorites" => {
            track["title"] = json!("Favorite song");
            json!({"items":[{"musicTrack":track}]})
        }
        _ => json!({"items":[]}),
    }
}

fn shell_frame(
    library: &mut Library<'_>,
    modifiers: egui::Modifiers,
    events: Vec<Event>,
) -> TreeUpdate {
    library
        .ctx
        .run(
            egui::RawInput {
                modifiers,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280., 720.),
                )),
                ..Default::default()
            },
            |ctx| {
                library
                    .ui
                    .show(ctx, library.services, &Preferences::default(), false, None);
            },
        )
        .platform_output
        .accesskit_update
        .unwrap()
}

fn key(key: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> Event {
    Event::Key {
        key,
        modifiers,
        pressed,
        repeat: false,
        physical_key: None,
    }
}

fn header_back(library: &mut Library<'_>) {
    let tree = shell_frame(library, egui::Modifiers::NONE, vec![]);
    let back = node(&tree, tr("返回")).expect("Missing header back button");
    shell_frame(
        library,
        egui::Modifiers::NONE,
        vec![action(Action::Click, back)],
    );
}

fn keyboard_back(library: &mut Library<'_>) {
    let alt = egui::Modifiers::ALT;
    shell_frame(
        library,
        alt,
        vec![
            key(egui::Key::ArrowLeft, alt, true),
            key(egui::Key::ArrowLeft, alt, false),
        ],
    );
}

fn type_query(library: &mut Library<'_>, query: &str) {
    let field = library
        .frame(vec![])
        .nodes
        .into_iter()
        .find(|(_, n)| n.role() == Role::TextInput)
        .unwrap()
        .0;
    library.frame(vec![action(Action::Focus, field)]);
    library.frame(vec![Event::Text(query.into())]);
}

#[test]
fn category_cards_return_to_their_filtered_list_before_the_previous_screen() {
    with_library(catalog_response, |library| {
        for (tab, card) in [
            (CategoryTab::Album, "Album match"),
            (CategoryTab::Artist, "Artist match"),
        ] {
            library.ui.navigate(Screen::Favorites);
            library.ui.navigate(Screen::Library);
            library.click(tab.label());
            type_query(library, "demo");
            library.frame(vec![
                key(egui::Key::Enter, egui::Modifiers::NONE, true),
                key(egui::Key::Enter, egui::Modifiers::NONE, false),
            ]);
            library.wait_for(card);
            type_query(library, " draft");
            let draft = library
                .frame(vec![])
                .nodes
                .into_iter()
                .find(|(_, n)| n.role() == Role::TextInput)
                .unwrap()
                .1
                .value()
                .unwrap()
                .to_owned();
            assert!(draft.contains("draft"));
            library.click(card);
            assert!(library.ui.catalog.category.is_some());
            header_back(library);
            assert!(library.ui.screen == Screen::Library);
            assert!(library.ui.catalog.tabs == tab && library.ui.catalog.category.is_none());
            library.wait_for(card);
            assert!(library
                .frame(vec![])
                .nodes
                .iter()
                .any(|(_, n)| n.role() == Role::TextInput && n.value() == Some(draft.as_str())));
            keyboard_back(library);
            assert!(library.ui.screen == Screen::Favorites);
        }
    });
}

#[test]
fn track_credits_unwind_nested_details_and_restore_the_entry_screen() {
    with_library(catalog_response, |library| {
        library.wait_for("Artist credit");
        library.click("Artist credit");
        assert!(library.ui.catalog.tabs == CategoryTab::Artist);
        header_back(library);
        assert!(
            library.ui.screen == Screen::Library && library.ui.catalog.tabs == CategoryTab::All
        );
        library.wait_for("Album credit");
        library.click("Album credit");
        assert!(library.ui.catalog.tabs == CategoryTab::Album);
        for pressed in [true, false] {
            shell_frame(
                library,
                egui::Modifiers::NONE,
                vec![Event::PointerButton {
                    pos: egui::pos2(600., 370.),
                    button: egui::PointerButton::Extra1,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert!(
            library.ui.screen == Screen::Library && library.ui.catalog.tabs == CategoryTab::All
        );

        library.ui.navigate(Screen::Favorites);
        library.wait_for("Album credit");
        library.click("Album credit");
        assert!(
            library.ui.screen == Screen::Library && library.ui.catalog.tabs == CategoryTab::Album
        );
        library.wait_for("Artist credit");
        library.click("Artist credit");
        assert!(
            library.ui.catalog.tabs == CategoryTab::Artist && library.ui.catalog.category.is_some()
        );
        keyboard_back(library);
        assert!(
            library.ui.screen == Screen::Library && library.ui.catalog.tabs == CategoryTab::Album
        );
        assert_eq!(
            library
                .ui
                .catalog
                .category
                .as_ref()
                .map(|(id, _)| id.as_str()),
            Some("album-1")
        );
        header_back(library);
        assert!(library.ui.screen == Screen::Favorites);
        library.wait_for("Album credit");
    });
}
