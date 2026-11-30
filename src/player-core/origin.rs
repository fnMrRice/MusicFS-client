use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OriginKind {
    #[default]
    Library,
    Search,
    Playlist,
    Album,
    Artist,
    Favorites,
    Recent,
    Recommendation,
    Folder,
    Queue,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackOrigin {
    pub kind: OriginKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub query: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub provider_instance_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform_id: String,
    // 桌面返回原页面所需的账号、作品类型或分类等信息，仅保存在本地队列。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_route: String,
}

impl PlaybackOrigin {
    pub fn new(kind: OriginKind) -> Self {
        Self {
            kind,
            ..Default::default()
        }
    }
    pub fn named(kind: OriginKind, id: &str, name: &str) -> Self {
        Self {
            kind,
            id: id.to_owned(),
            name: name.to_owned(),
            ..Default::default()
        }
    }
}

impl super::Track {
    pub fn from_origin(mut self, origin: &PlaybackOrigin) -> Self {
        self.playback_origin = Some(origin.clone());
        self
    }
}
