mod playlist_detail;
pub(crate) use playlist_detail::Detail as OnlinePlaylistDetail;
mod recommendations;
pub(crate) use recommendations::playlist_cards;
pub(crate) mod resource;
mod work_detail;
mod work_gallery;
mod works;

use eframe::egui;
use musicfs_player_core::{CueRange, Status, Track};
use musicfs_server_adapter::{ServerSession, WorkType};
use tokio::runtime::Handle;

use self::{
    recommendations::Recommendations,
    resource::Resource,
    works::{History, Works},
};

#[derive(Clone, Copy)]
pub(crate) struct ActiveRecording<'a> {
    source: &'a str,
    cue: Option<CueRange>,
    state: &'static str,
}

impl<'a> ActiveRecording<'a> {
    pub(crate) fn new(
        status: Status,
        source: Option<&'a str>,
        track: Option<&Track>,
    ) -> Option<Self> {
        let state = match status {
            Status::Playing => "正在播放",
            Status::Paused => "已暂停",
            Status::Loading => "正在加载…",
            Status::Idle | Status::Ended | Status::Error => return None,
        };
        Some(Self {
            source: source.filter(|id| !id.is_empty())?,
            cue: track?.cue,
            state,
        })
    }
}

pub enum BrowseAction {
    IgnoreSource(String),
    CreateWork(String),
    EditWork(musicfs_server_adapter::Work),
    DeleteWork(musicfs_server_adapter::Work),
    SearchWork(musicfs_server_adapter::Work),
    Play(Track),
    Next(Track),
    PlayAll(Vec<Track>),
    OpenCredit(crate::ui::CreditLink),
    OpenOrigin(musicfs_player_core::PlaybackOrigin),
}

impl BrowseAction {
    fn from_origin(self, origin: &musicfs_player_core::PlaybackOrigin) -> Self {
        match self {
            Self::Play(t) => Self::Play(t.from_origin(origin)),
            Self::Next(t) => Self::Next(t.from_origin(origin)),
            Self::PlayAll(ts) => {
                Self::PlayAll(ts.into_iter().map(|t| t.from_origin(origin)).collect())
            }
            other => other,
        }
    }
}
#[derive(Default)]
pub struct BrowseUi {
    types: Resource<Vec<WorkType>>,
    recommendations: Recommendations,
    works: Works,
    history: History,
}

impl BrowseUi {
    pub(crate) fn invalidate_audio(&mut self) {
        self.works.invalidate_audio();
        self.history.invalidate_audio();
    }

    pub fn poll_types(&mut self, ctx: &egui::Context, rt: &Handle, session: &ServerSession) {
        self.types.poll();
        if !self.types.started {
            let server = session.clone();
            self.types
                .start(ctx, rt, async move { server.content_types().await });
        }
    }

    pub fn types(&self) -> &[WorkType] {
        self.types.value.as_deref().unwrap_or_default()
    }

    pub fn types_error(&self) -> Option<&str> {
        self.types.error.as_deref()
    }

    pub fn retry_types(&mut self) {
        self.types.started = false;
    }

    pub fn leave_recommendations(&mut self) {
        self.recommendations = Recommendations::default();
    }

    pub(crate) fn open_recommendation(&mut self, o: &musicfs_player_core::PlaybackOrigin) {
        self.recommendations.open(o);
    }
    pub(crate) fn open_work_history(&mut self, kind: &str, id: &str) {
        self.history.open(kind, id);
    }
    pub(crate) fn open_work(&mut self, kind: &str, id: &str) {
        self.works.open(kind, id);
    }
    pub(crate) fn work_saved(&mut self, kind: &str, id: &str, created: bool) {
        self.works.saved(kind, id, created);
        self.history.saved(kind, id);
    }
    pub(crate) fn work_list_changed(&mut self, kind: &str) {
        self.works.invalidate(kind);
    }

    pub(crate) fn work_deleted(&mut self, kind: &str, id: &str) {
        self.works.deleted(kind, id);
        self.history.deleted(kind, id);
    }
    pub fn recommendations(
        &mut self,
        ui: &mut egui::Ui,
        svc: crate::ui::Services<'_>,
        artwork: &mut crate::ui::Artwork,
    ) -> Option<BrowseAction> {
        self.recommendations.show(ui, svc, artwork)
    }

    pub fn works(
        &mut self,
        ui: &mut egui::Ui,
        svc: crate::ui::Services<'_>,
        artwork: &mut crate::ui::Artwork,
        type_id: &str,
        view: &mut crate::model::WorkView,
        current: Option<ActiveRecording<'_>>,
    ) -> Option<BrowseAction> {
        let kind = self
            .types
            .value
            .as_ref()?
            .iter()
            .find(|t| t.id == type_id)?;
        self.works.show(ui, svc, artwork, kind, view, current)
    }

    pub fn history(
        &mut self,
        ui: &mut egui::Ui,
        svc: crate::ui::Services<'_>,
        artwork: &mut crate::ui::Artwork,
        type_id: &str,
        current: Option<ActiveRecording<'_>>,
    ) -> Option<BrowseAction> {
        let kind = self
            .types
            .value
            .as_ref()?
            .iter()
            .find(|t| t.id == type_id)?;
        self.history.show(ui, svc, artwork, kind, current)
    }
}
