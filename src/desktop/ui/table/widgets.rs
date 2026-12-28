use super::*;
use crate::ui::{credit_menu, CreditLink};
use egui::{pos2, vec2, Align, Color32, Layout, Rect, Response, RichText, Sense, UiBuilder};
use musicfs_server_adapter::TrackCredit;

pub(super) fn favorite_button(ui: &mut egui::Ui, saved: bool, label: &str) -> Response {
    crate::ui::favorites::favorite_button(ui, saved, label, layout::BUTTON)
}

pub(super) fn contents(ui: &mut egui::Ui, rect: Rect, id: impl std::hash::Hash) -> egui::Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.x = 0.;
    child
}

pub(super) fn entry_origin(
    raw: Option<&serde_json::Value>,
) -> Option<musicfs_player_core::PlaybackOrigin> {
    serde_json::from_value(raw?.clone()).ok()
}

pub(super) fn origin_link(
    ui: &mut egui::Ui,
    rect: Rect,
    origin: &musicfs_player_core::PlaybackOrigin,
) -> bool {
    let mut cell = contents(ui, rect.shrink2(vec2(8., 0.)), "playlist-entry-origin");
    let label = tr("来自 {0}").replace("{0}", &crate::ui::origin_label(origin));
    cell.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    if !crate::ui::origins::can_open(origin) {
        cell.add(egui::Label::new(&label).truncate())
            .on_hover_text(&label);
        return false;
    }
    cell.add(egui::Link::new(&label))
        .on_hover_text(&label)
        .clicked()
}

pub(super) fn label(
    ui: &mut egui::Ui,
    rect: Rect,
    id: &str,
    text: &str,
    color: Color32,
    size: f32,
) {
    if rect.width() <= 0. {
        return;
    }
    // 截断文本由 Label 自带的提示展示，短字段无需重复弹出。
    let rect = rect.shrink2(vec2(
        if id == "duration" && rect.width() < 57. {
            3.
        } else {
            8.
        },
        0.,
    ));
    contents(ui, rect, id)
        .add(egui::Label::new(RichText::new(text).size(size).color(color)).truncate());
}

pub(super) fn select_all(ui: &mut egui::Ui, rect: Rect, data: &mut Catalog) {
    let selected: std::collections::HashSet<_> =
        data.matching.selected_tracks().iter().map(key).collect();
    let count = if selected.is_empty() {
        0
    } else {
        data.tracks
            .items
            .iter()
            .filter(|t| selected.contains(&key(t)))
            .count()
    };
    let mut all = count > 0 && count == data.tracks.items.len();
    let mut check = contents(ui, rect, "select-all");
    let partial = count > 0 && !all;
    style::checkbox_style(&mut check);
    let enabled = !data.matching.locked() && !data.tracks.items.is_empty();
    let response = style::add_checkbox(
        &mut check,
        enabled,
        all || partial,
        egui::Checkbox::without_text(&mut all).indeterminate(partial),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            enabled,
            all,
            tr("全选已加载曲目"),
        )
    });
    if response.on_hover_text(tr("全选已加载曲目")).changed() {
        data.matching.select_rows(&data.tracks.items, all);
    }
}

pub(super) fn check_rect(mut rect: Rect) -> Rect {
    rect.min.x += (rect.width() - 20.).min(16.);
    rect
}

pub(super) fn credit(
    ui: &mut egui::Ui,
    rect: Rect,
    credits: &[TrackCredit],
    names: &[String],
    tab: CategoryTab,
) -> (Option<CreditLink>, bool) {
    if rect.width() < 1. {
        return (None, false);
    }
    let entries = credit_entries(credits, names);
    let credits = entries.as_ref();
    if credits.is_empty() {
        label(ui, rect, tab.label(), "—", ui.visuals().text_color(), 13.);
        return (None, false);
    }
    let mut child = contents(ui, rect.shrink2(vec2(8., 0.)), tab.label());
    let full = credits
        .iter()
        .map(|c| c.name.as_str())
        .collect::<Vec<_>>()
        .join(" / ");
    let font = egui::FontId::proportional(13.);
    let natural = child
        .painter()
        .layout_no_wrap(full.clone(), font, child.visuals().text_color())
        .size()
        .x;
    let mut chosen = None;
    let mut secondary = false;
    if credits.len() > 1 && natural > child.available_width() {
        let button = style::add_button(
            &mut child,
            true,
            egui::Button::new(RichText::new(&full).size(13.).underline())
                .frame(false)
                .truncate(),
        )
        .on_hover_text(&full);
        let id = button.id.with("credits");
        if button.clicked() {
            child.memory_mut(|m| m.toggle_popup(id));
        }
        secondary = button.secondary_clicked();
        chosen = credit_menu::context(&child, &button, &full, |ui| {
            credit_info_item(ui, tab, credits, &[])
        });
        egui::popup_below_widget(
            &child,
            id,
            &button,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                for c in credits {
                    if style::button(ui, &c.name).clicked() {
                        chosen = Some(credit_menu::link(tab, &c.id, &c.name, false));
                    }
                }
            },
        );
    } else {
        child.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        for (j, c) in credits.iter().enumerate() {
            if j > 0 {
                child.label(" / ");
            }
            let text = RichText::new(&c.name).size(13.);
            let response = style::link(&mut child, text.underline());
            secondary |= response.secondary_clicked();
            if response.clicked() {
                chosen = Some(credit_menu::link(tab, &c.id, &c.name, false));
            }
            if let Some(link) = credit_menu::context(&child, &response, (&c.id, &c.name), |ui| {
                let browse = if c.id.is_empty() {
                    tr("按名称搜索")
                } else {
                    tr("查看曲目")
                };
                credit_menu::actions(ui, tab, &c.id, &c.name, browse)
            }) {
                chosen = Some(link);
            }
        }
    }
    (chosen, secondary)
}

fn credit_entries<'a>(
    credits: &'a [TrackCredit],
    names: &[String],
) -> std::borrow::Cow<'a, [TrackCredit]> {
    if !credits.is_empty() {
        return credits.into();
    }
    names
        .iter()
        .filter(|name| !name.trim().is_empty())
        .map(|name| TrackCredit {
            id: String::new(),
            name: name.clone(),
        })
        .collect::<Vec<_>>()
        .into()
}

pub(super) fn credit_info_item(
    ui: &mut egui::Ui,
    tab: CategoryTab,
    credits: &[TrackCredit],
    names: &[String],
) -> Option<CreditLink> {
    let entries = credit_entries(credits, names);
    for c in entries.iter() {
        let known = !c.id.is_empty();
        let label = if known {
            credit_menu::info_label(tab)
        } else {
            tr("按名称搜索")
        };
        let command = if known && entries.len() == 1 {
            label.to_owned()
        } else {
            format!("{label} · {}", c.name)
        };
        if style::button(ui, command).on_hover_text(&c.name).clicked() {
            return Some(credit_menu::link(tab, &c.id, &c.name, known));
        }
    }
    None
}

pub(super) enum TitleControl {
    Play { enabled: bool, current: bool },
    Versions { open: bool },
}

pub(super) fn title_control(
    ui: &mut egui::Ui,
    rect: Rect,
    control: TitleControl,
    text: &str,
    accessible: &str,
) -> Response {
    let dark = ui.visuals().dark_mode;
    let (id, enabled, selected, size, base) = match control {
        TitleControl::Play { enabled, current } => {
            ("play", enabled, current, 14., style::text(dark))
        }
        TitleControl::Versions { open } => ("versions", true, open, 12., style::muted(dark)),
    };
    let mut child = contents(ui, rect, id);
    if !enabled {
        child.disable();
    }
    let hit = child.interact(rect, child.id().with("button"), Sense::click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, accessible));
    let motion = style::interaction(&child, &hit);
    let mark = style::transition(ui, hit.id.with("selected"), selected, 0.15);
    let color = if !enabled {
        style::muted(dark)
    } else {
        motion.color(
            base.lerp_to_gamma(style::highlight(dark), mark),
            style::accent(ui),
            style::text(dark),
        )
    };
    let mut text_rect = rect.shrink2(vec2(2., 0.));
    if let TitleControl::Versions { open } = control {
        ui.ctx()
            .accesskit_node_builder(hit.id, |node| node.set_expanded(open));
        let center = pos2(rect.left() + 8., rect.center().y);
        let rotate = egui::emath::Rot2::from_angle(mark * std::f32::consts::PI);
        let points =
            [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)].map(|point| center + rotate * point);
        child.painter().add(egui::Shape::line(
            points.to_vec(),
            egui::Stroke::new(1.5_f32, color),
        ));
        text_rect.min.x += 16.;
    }
    view::focus_outline(&child, &hit);
    contents(&mut child, text_rect, "title-text").add(
        egui::Label::new(RichText::new(text).size(size).color(color))
            .truncate()
            .selectable(false),
    );
    hit.on_hover_text(accessible)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
