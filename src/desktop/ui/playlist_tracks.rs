use crate::{i18n::tr, icons};
use eframe::egui;
use musicfs_server_adapter::Track;
use std::cmp::Reverse;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Order {
    #[default]
    Original,
    Title,
    Artist,
    Album,
    Duration,
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum SortValue {
    Number(u64),
    Text(String),
    DescendingText(Reverse<String>),
    Missing,
}

pub(crate) struct Metadata<'a> {
    pub title: &'a str,
    pub artists: &'a [String],
    pub album: Option<&'a str>,
    pub duration_ms: Option<u64>,
}

impl<'a> From<&'a Track> for Metadata<'a> {
    fn from(track: &'a Track) -> Self {
        Self {
            title: &track.title,
            artists: &track.artists,
            album: track.album.as_deref(),
            duration_ms: track.source().and_then(|s| s.duration_ms),
        }
    }
}

#[derive(Default)]
pub(crate) struct PlaylistTools {
    text: String,
    terms: Vec<String>,
    order: Order,
    descending: bool,
}

impl PlaylistTools {
    pub fn active(&self) -> bool {
        self.searching() || self.sorted()
    }

    pub fn searching(&self) -> bool {
        !self.terms.is_empty()
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let field = ui.add_sized(
            [190., 36.],
            egui::TextEdit::singleline(&mut self.text)
                .id(egui::Id::new("active-playlist-track-query"))
                .hint_text(tr("搜索当前列表"))
                .margin(egui::Margin::symmetric(12, 4))
                .vertical_align(egui::Align::Center)
                .char_limit(256),
        );
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            field.request_focus();
        }
        let clear =
            !self.text.is_empty() && icons::button(ui, "close", tr("清除"), 28., 14.).clicked();
        if clear {
            self.text.clear();
        }
        if field.changed() || clear {
            self.terms = self
                .text
                .split_whitespace()
                .map(str::to_lowercase)
                .collect();
            true
        } else {
            false
        }
    }

    pub fn matches(&self, meta: &Metadata<'_>) -> bool {
        if self.terms.is_empty() {
            return true;
        }
        let text = format!(
            "{}\n{}\n{}",
            meta.title,
            meta.artists.join(" / "),
            meta.album.unwrap_or_default()
        )
        .to_lowercase();
        self.terms.iter().all(|term| text.contains(term))
    }

    pub fn sorted(&self) -> bool {
        self.order != Order::Original || self.descending
    }

    pub fn sort_state(&self) -> (Order, bool) {
        (self.order, self.descending)
    }

    pub fn toggle_sort(&mut self, column: Order) {
        self.descending = self.order == column && !self.descending;
        self.order = column;
    }

    pub fn sort_key(&self, number: u64, meta: Metadata<'_>) -> (SortValue, u64) {
        let numeric = |n| SortValue::Number(if self.descending { u64::MAX - n } else { n });
        let text = |s: String| {
            if self.descending {
                SortValue::DescendingText(Reverse(s))
            } else {
                SortValue::Text(s)
            }
        };
        let key = match self.order {
            Order::Original => numeric(number),
            Order::Title => text(meta.title.to_lowercase()),
            Order::Artist => text(meta.artists.join(" / ").to_lowercase()),
            Order::Album => meta
                .album
                .map_or(SortValue::Missing, |s| text(s.to_lowercase())),
            Order::Duration => meta.duration_ms.map_or(SortValue::Missing, numeric),
        };
        (key, number)
    }
}

#[derive(Default)]
pub(super) struct LocalTracks {
    pub tools: PlaylistTools,
    // 普通浏览直接使用表格数据。启用筛选或排序后保留原顺序，清除时无需重新读取快照。
    original: Option<Vec<Track>>,
    numbers: Vec<usize>,
    scroll_reset: bool,
}

impl LocalTracks {
    pub fn refresh_sources(&mut self, visible: &mut Vec<Track>, updated: &Track) {
        for row in visible.iter_mut().chain(self.original.iter_mut().flatten()) {
            if row.id == updated.id {
                row.sources.clone_from(&updated.sources);
            }
        }
        self.sort(visible);
    }

    pub fn reset_pages(&mut self) {
        self.original = None;
        self.numbers.clear();
        self.scroll_reset = true;
    }

    pub fn take_scroll_reset(&mut self) -> bool {
        std::mem::take(&mut self.scroll_reset)
    }

    pub fn number(&self, visible_index: usize) -> usize {
        self.numbers
            .get(visible_index)
            .copied()
            .unwrap_or(visible_index + 1)
    }

    pub fn rebuild(&mut self, visible: &mut Vec<Track>) {
        self.scroll_reset = true;
        self.numbers.clear();
        if !self.tools.active() {
            if let Some(original) = self.original.take() {
                *visible = original;
            }
            return;
        }
        let original = self.original.get_or_insert_with(|| std::mem::take(visible));
        visible.clear();
        for (i, track) in original.iter().enumerate() {
            if self.tools.matches(&Metadata::from(track)) {
                self.numbers.push(i + 1);
                visible.push(track.clone());
            }
        }
        self.sort(visible);
    }

    pub fn append(&mut self, page: Vec<Track>, visible: &mut Vec<Track>) {
        if !self.tools.active() {
            visible.extend(page);
            return;
        }
        let original = self.original.get_or_insert_with(Vec::new);
        for (i, track) in page.iter().enumerate() {
            if self.tools.matches(&Metadata::from(track)) {
                self.numbers.push(original.len() + i + 1);
                visible.push(track.clone());
            }
        }
        original.extend(page);
        self.sort(visible);
    }

    fn sort(&mut self, visible: &mut Vec<Track>) {
        if self.tools.sorted() {
            let mut rows: Vec<_> = self.numbers.drain(..).zip(visible.drain(..)).collect();
            rows.sort_by_cached_key(|(n, track)| {
                self.tools.sort_key(*n as u64, Metadata::from(track))
            });
            self.numbers.extend(rows.iter().map(|(n, _)| *n));
            visible.extend(rows.into_iter().map(|(_, track)| track));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_filtered_snapshot_rows_preserves_sources_and_original_order() {
        let row = |id: &str, title: &str, source: &str| Track {
            id: id.into(),
            title: title.into(),
            artists: vec!["Band".into()],
            album: Some("Studio".into()),
            forced_source_track_id: Some(source.into()),
            ..Default::default()
        };
        let mut view = LocalTracks::default();
        let mut rows = vec![
            row("first", "Song", "auto"),
            row("second", "Overture", "local"),
        ];
        view.tools.terms = vec!["band".into(), "studio".into()];
        view.tools.order = Order::Title;
        view.rebuild(&mut rows);
        view.append(
            vec![row("first", "Song", "cloud"), row("last", "Anthem", "disc")],
            &mut rows,
        );
        let ids = |rows: &[Track]| {
            rows.iter()
                .map(|r| r.forced_source_track_id.clone().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&rows), ["disc", "local", "auto", "cloud"]);
        assert_eq!(view.numbers, [4, 2, 1, 3]);
        view.tools.terms = vec!["song".into()];
        view.rebuild(&mut rows);
        assert_eq!(ids(&rows), ["auto", "cloud"]);
        assert_eq!(view.numbers, [1, 3]);
        view.tools.toggle_sort(Order::Original);
        view.tools.toggle_sort(Order::Original);
        view.rebuild(&mut rows);
        assert_eq!(view.numbers, [3, 1]);
        view.tools = Default::default();
        view.rebuild(&mut rows);
        assert_eq!(ids(&rows), ["auto", "local", "cloud", "disc"]);
        assert_eq!(view.number(3), 4);
    }

    #[test]
    fn duration_sort_is_numeric_and_keeps_unknown_durations_last() {
        let mut tools = PlaylistTools::default();
        let durations = [None, Some(90_000), Some(7_000), Some(7_000)];
        let mut order = [0, 1, 2, 3];
        for expected in [[2, 3, 1, 0], [1, 2, 3, 0]] {
            tools.toggle_sort(Order::Duration);
            order.sort_by_cached_key(|&i| {
                tools.sort_key(
                    i as u64,
                    Metadata {
                        title: "",
                        artists: &[],
                        album: None,
                        duration_ms: durations[i],
                    },
                )
            });
            assert_eq!(order, expected);
        }
    }
}
