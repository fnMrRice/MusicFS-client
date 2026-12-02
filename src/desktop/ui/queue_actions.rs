use super::{
    data::{CategoryTab, CreditLink},
    Services, SignedUi,
};
use crate::{player_ui::RowAction, task::Task};
use eframe::egui::Context;
use musicfs_player_core::Track;
impl SignedUi {
    pub(super) fn queue_row_action(&mut self, ctx: &Context, svc: Services<'_>, action: RowAction) {
        match action {
            RowAction::Origin(origin) => self.open_origin(&origin),
            RowAction::Artist(id, name) => self.open_credit(CreditLink {
                tab: CategoryTab::Artist,
                id,
                name,
                show_info: false,
            }),
            RowAction::Next(track) => {
                if let Err(e) = svc.player.play_next(track) {
                    self.actions.notice = Some((e, true));
                }
                self.player.refresh();
            }
            RowAction::Favorite(track) => self.queue_track_action(ctx, svc, track, true),
            RowAction::Add(track) => self.queue_track_action(ctx, svc, track, false),
        }
    }
    pub(super) fn poll_queue_lookup(&mut self, ctx: &Context, svc: Services<'_>) {
        if let Some(reply) = self.queue_lookup.as_mut().and_then(Task::poll) {
            self.queue_lookup = None;
            match reply {
                Ok((track, fav)) => self.queue_track_action(ctx, svc, track, fav),
                Err(e) => self.actions.notice = Some((e, true)),
            }
        }
    }
    fn queue_track_action(
        &mut self,
        ctx: &Context,
        svc: Services<'_>,
        mut track: Track,
        favorite: bool,
    ) {
        if track.source_only {
            let server = svc.server.clone();
            self.queue_lookup = Some(Task::spawn(svc.runtime, ctx, async move {
                track.id = server
                    .track_id_for_source(
                        track
                            .source_track_id
                            .as_deref()
                            .ok_or("Missing source track.")?,
                    )
                    .await?;
                track.source_only = false;
                Ok((track, favorite))
            }));
            return;
        }
        if favorite {
            if let Some(saved) = self.actions.favorites.contains(&track.id, false) {
                self.actions.toggle_at(ctx, svc, track.id, !saved);
            }
        } else {
            self.actions.open(
                &musicfs_server_adapter::Track {
                    id: track.id,
                    title: track.title,
                    ..Default::default()
                },
                &self.lists.items,
                track.playback_origin.as_ref(),
            );
        }
    }
}
