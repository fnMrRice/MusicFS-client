use super::{data::CategoryTab, style, CreditLink};
use crate::i18n::tr;
use eframe::egui::{self, Response, Ui};

pub(super) fn info_label(tab: CategoryTab) -> &'static str {
    if tab == CategoryTab::Album {
        tr("专辑信息")
    } else {
        tr("歌手信息")
    }
}

pub(super) fn link(tab: CategoryTab, id: &str, name: &str, show_info: bool) -> CreditLink {
    CreditLink {
        tab,
        id: id.to_owned(),
        name: name.to_owned(),
        show_info,
    }
}

pub(super) fn actions(
    ui: &mut Ui,
    tab: CategoryTab,
    id: &str,
    name: &str,
    browse: &str,
) -> Option<CreditLink> {
    if style::button(ui, browse).clicked() {
        return Some(link(tab, id, name, false));
    }
    if !id.is_empty() && style::button(ui, info_label(tab)).clicked() {
        return Some(link(tab, id, name, true));
    }
    if style::add_button(
        ui,
        !name.trim().is_empty(),
        egui::Button::new(tr("复制名称")),
    )
    .clicked()
    {
        ui.ctx().copy_text(name.to_owned());
        ui.memory_mut(|m| m.close_popup());
    }
    None
}

/// 鼠标菜单锚定在点击位置，键盘菜单锚定在当前控件下方。
pub(super) fn context(
    ui: &Ui,
    response: &Response,
    target: impl std::hash::Hash,
    menu: impl FnOnce(&mut Ui) -> Option<CreditLink>,
) -> Option<CreditLink> {
    let id = response.id.with(("credit-context", target));
    let keyboard = response.has_focus()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
    if response.secondary_clicked() || keyboard {
        let pos = if keyboard {
            response.rect.left_bottom()
        } else {
            response
                .interact_pointer_pos()
                .unwrap_or(response.rect.center())
        };
        ui.data_mut(|d| d.insert_temp(id, pos));
        ui.memory_mut(|m| m.open_popup(id));
    }
    if !ui.memory(|m| m.is_popup_open(id)) {
        return None;
    }
    let mut anchor = response.clone();
    if let Some(pos) = ui.data(|d| d.get_temp::<egui::Pos2>(id)) {
        anchor.rect = egui::Rect::from_min_size(pos, egui::Vec2::ZERO);
    }
    let chosen = egui::popup_below_widget(
        ui,
        id,
        &anchor,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(120.);
            menu(ui)
        },
    )
    .flatten();
    if chosen.is_some() {
        ui.memory_mut(|m| m.close_popup());
    }
    chosen
}
