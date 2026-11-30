use super::{
    data::{CategoryTab, TrackQuery},
    navigation::{Screen, SourcePlaylist},
    SignedUi,
};
use crate::i18n::tr;
use musicfs_player_core::{OriginKind, PlaybackOrigin};
use musicfs_server_adapter::Playlist;

pub(super) fn catalog(
    query: &TrackQuery,
    category: Option<&(String, String)>,
    lists: &[Playlist],
) -> PlaybackOrigin {
    match query {
        TrackQuery::Playlist { id, .. } => PlaybackOrigin::named(
            OriginKind::Playlist,
            id,
            lists
                .iter()
                .find(|p| &p.id == id)
                .map_or("", |p| p.name.as_str()),
        ),
        TrackQuery::Favorites => PlaybackOrigin::new(OriginKind::Favorites),
        TrackQuery::History => PlaybackOrigin::new(OriginKind::Recent),
        TrackQuery::Library(q) => PlaybackOrigin {
            kind: OriginKind::Search,
            query: q.clone(),
            ..Default::default()
        },
        TrackQuery::AvailableSources { query } => PlaybackOrigin {
            query: query.clone(),
            ..Default::default()
        },
        TrackQuery::Category { tab, id, query } => PlaybackOrigin {
            kind: match tab {
                CategoryTab::Artist => OriginKind::Artist,
                CategoryTab::Album => OriginKind::Album,
                _ => OriginKind::Library,
            },
            id: id.clone(),
            name: category.map(|(_, name)| name.clone()).unwrap_or_default(),
            query: query.clone(),
            local_route: if *tab == CategoryTab::Genre {
                "genre".into()
            } else {
                String::new()
            },
            ..Default::default()
        },
    }
}

pub(super) fn playlist_entry(origin: &PlaybackOrigin) -> serde_json::Value {
    let mut value = serde_json::json!({"kind": origin.kind});
    for (key, id, bound) in [
        ("id", &origin.id, 512),
        ("providerInstanceId", &origin.provider_instance_id, 128),
        ("platformId", &origin.platform_id, 256),
    ] {
        if !id.is_empty() && id.chars().count() <= bound && !id.chars().any(char::is_control) {
            value[key] = id.clone().into();
        }
    }
    for (key, text, bound) in [("name", &origin.name, 512), ("query", &origin.query, 256)] {
        let value_text: String = text
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(bound)
            .collect();
        if !value_text.is_empty() {
            value[key] = value_text.into();
        }
    }
    value
}

pub(super) fn can_open(origin: &PlaybackOrigin) -> bool {
    origin.kind != OriginKind::Playlist
        || !origin.id.is_empty()
        || (!origin.provider_instance_id.is_empty() && !origin.platform_id.is_empty())
}

pub(crate) fn label(origin: &PlaybackOrigin) -> String {
    let kind = tr(match origin.kind {
        OriginKind::Playlist => "歌单",
        OriginKind::Library => "曲库",
        OriginKind::Queue => "播放队列",
        OriginKind::Search => "搜索",
        OriginKind::Artist => "歌手",
        OriginKind::Album => "专辑",
        OriginKind::Favorites => "我的收藏",
        OriginKind::Recent => "最近播放",
        OriginKind::Recommendation => "推荐",
        OriginKind::Folder => "文件夹",
    });
    let detail = if origin.kind == OriginKind::Search {
        &origin.query
    } else {
        &origin.name
    };
    if detail.is_empty() {
        kind.to_owned()
    } else {
        format!("{kind} · {detail}")
    }
}

impl SignedUi {
    pub(super) fn open_origin(&mut self, o: &PlaybackOrigin) {
        match o.kind {
            OriginKind::Playlist | OriginKind::Recommendation
                if !o.provider_instance_id.is_empty() && !o.platform_id.is_empty() =>
            {
                if o.kind == OriginKind::Recommendation {
                    self.navigate(Screen::Recommendations);
                    let mut origin = o.clone();
                    if origin.local_route.is_empty() {
                        origin.local_route = self
                            .playlists
                            .origin_account(&origin.provider_instance_id)
                            .unwrap_or_default();
                    }
                    self.browse.open_recommendation(&origin);
                } else {
                    self.navigate(Screen::SourcePlaylist(SourcePlaylist {
                        instance: o.provider_instance_id.clone(),
                        account: (!o.local_route.is_empty())
                            .then(|| o.local_route.clone())
                            .or_else(|| self.playlists.origin_account(&o.provider_instance_id)),
                        external: o.platform_id.clone(),
                    }));
                }
            }
            OriginKind::Playlist if !o.id.is_empty() => {
                self.navigate(Screen::Playlist(o.id.clone()))
            }
            OriginKind::Search if !o.provider_instance_id.is_empty() => {
                self.navigate(Screen::Settings);
                self.settings
                    .open_online_search(&o.provider_instance_id, &o.query);
            }
            OriginKind::Search => {
                self.navigate(Screen::Search);
                self.catalog.open_query(&o.query);
            }
            OriginKind::Favorites => self.navigate(Screen::Favorites),
            OriginKind::Recent => {
                self.navigate(Screen::History);
                self.history_type = o.local_route.clone();
                if !o.id.is_empty() && !o.local_route.is_empty() {
                    self.browse.open_work_history(&o.local_route, &o.id);
                }
            }
            OriginKind::Recommendation => self.navigate(Screen::Recommendations),
            OriginKind::Library if o.local_route.starts_with("work/") => {
                let kind = &o.local_route[5..];
                self.navigate(Screen::Works(kind.into()));
                self.browse.open_work(kind, &o.id);
            }
            OriginKind::Artist | OriginKind::Album | OriginKind::Folder | OriginKind::Library => {
                self.navigate(Screen::Library);
                self.catalog.restore_origin(o);
            }
            OriginKind::Queue => self.player.open_queue(),
            OriginKind::Playlist => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_navigation_is_private_and_shared_playlist_links_open_the_source() {
        let origin = PlaybackOrigin {
            kind: OriginKind::Playlist,
            name: "Evening".into(),
            platform_id: "netease-list".into(),
            provider_instance_id: "netease".into(),
            local_route: "account-id".into(),
            ..Default::default()
        };
        let wire = playlist_entry(&origin);
        assert_eq!(
            wire,
            serde_json::json!({"kind":"playlist", "name":"Evening", "platformId":"netease-list", "providerInstanceId":"netease"})
        );
        let from_server: PlaybackOrigin = serde_json::from_value(wire).unwrap();
        assert!(from_server.local_route.is_empty());
        let oversized = PlaybackOrigin {
            platform_id: "长".repeat(257),
            name: "名".repeat(513),
            ..origin.clone()
        };
        let wire = playlist_entry(&oversized);
        assert!(wire.get("platformId").is_none());
        assert_eq!(wire["name"].as_str().unwrap().chars().count(), 512);
        let mut ui = SignedUi::default();
        ui.open_origin(&origin);
        assert!(
            matches!(ui.screen, Screen::SourcePlaylist(ref page) if page.external=="netease-list" && page.account.as_deref()==Some("account-id"))
        );
        let search = PlaybackOrigin {
            query: "Two words".into(),
            ..PlaybackOrigin::new(OriginKind::Search)
        };
        ui.open_origin(&search);
        assert!(matches!(ui.screen, Screen::Search));
        assert!(serde_json::from_value::<PlaybackOrigin>(serde_json::json!({})).is_err());
    }
}
