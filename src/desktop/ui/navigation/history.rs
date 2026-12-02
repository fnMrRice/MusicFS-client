use super::{Screen, SignedUi};
use crate::ui::{
    catalog::{Catalog, LibraryLocation},
    playlist_tracks::PlaylistTools,
};

pub(in crate::ui) enum HistoryEntry {
    Library(LibraryLocation),
    Page(Screen, PlaylistTools),
}

impl SignedUi {
    pub(in crate::ui) fn navigate(&mut self, screen: Screen) {
        if self.screen != screen {
            let previous = if self.screen == Screen::Library {
                HistoryEntry::Library(self.catalog.location())
            } else {
                HistoryEntry::Page(
                    self.screen.clone(),
                    std::mem::take(&mut self.catalog.playlist.tools),
                )
            };
            self.shell.history.push(previous);
        }
        self.set_screen(screen);
    }

    pub(in crate::ui) fn visit_library(&mut self, open: impl FnOnce(&mut Catalog)) {
        if self.screen == Screen::Library {
            let previous = self.catalog.location();
            open(&mut self.catalog);
            if previous != self.catalog.location() {
                self.shell.history.push(HistoryEntry::Library(previous));
            }
        } else {
            self.navigate(Screen::Library);
            open(&mut self.catalog);
        }
    }

    pub(in crate::ui) fn back(&mut self, wide: bool) {
        if self.screen == Screen::Library && self.catalog.dismiss_info_overlay() {
            return;
        }
        if self.screen == Screen::Playlists && self.playlists.back() {
            return;
        }
        match self.shell.history.pop() {
            Some(HistoryEntry::Library(location)) => {
                self.set_screen(Screen::Library);
                self.catalog.restore_location(location);
            }
            Some(HistoryEntry::Page(screen, tools)) => {
                self.set_screen(screen);
                self.catalog.playlist.tools = tools;
            }
            None => {
                self.shell.navigation = Some(!self.shell.navigation.unwrap_or(wide));
                self.works_closed = false;
            }
        }
    }
}
