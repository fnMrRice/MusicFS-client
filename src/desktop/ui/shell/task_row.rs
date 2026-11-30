use crate::{i18n::tr, icons, ui::style};
use eframe::egui::{self, Align, Color32, Frame, Label, Layout, Margin, RichText, Ui};
use musicfs_server_adapter::tasks::{AlbumResult, LibraryTask, TaskAction, TaskDetails};

#[cfg(test)]
#[path = "../../../../tests/native/task_queue_card.rs"]
mod tests;

pub(super) fn show(
    ui: &mut Ui,
    task: &LibraryTask,
    pending: bool,
    action_error: Option<&str>,
) -> Option<TaskAction> {
    let dark = ui.visuals().dark_mode;
    let card = Frame::new()
        .fill(style::background(dark))
        .corner_radius(8)
        .stroke(egui::Stroke::new(1_f32, style::line(dark)))
        .inner_margin(Margin::symmetric(12, 10));
    card.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = egui::vec2(8., 5.);
        ui.spacing_mut().interact_size.y = 20.;
        let (icon, title) = match &task.details {
            TaskDetails::MetadataRefresh { .. } => ("refresh", tr("元数据刷新")),
            TaskDetails::AlbumAutoScrape { .. } => ("album", tr("专辑自动刮削")),
            TaskDetails::BulkMerge { .. } => ("music", tr("一键合并重复音乐")),
        };
        let (label, tone) = status(ui, &task.status);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.),
            Layout::right_to_left(Align::Center),
            |ui| {
                Frame::new()
                    .fill(
                        style::background(dark).lerp_to_gamma(tone, if dark { 0.14 } else { 0.10 }),
                    )
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(7, 2))
                    .show(ui, |ui| {
                        ui.label(RichText::new(label).size(12.).color(tone));
                    });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(18.), egui::Sense::hover());
                    icons::paint(ui, icon, rect, style::muted(dark));
                    ui.add(Label::new(RichText::new(title).font(style::bold(ui, 15.))).truncate())
                        .on_hover_text(title);
                });
            },
        );
        details(ui, task);
        if let Some(error) = task.error.as_ref().filter(|error| {
            !(matches!(error.code.as_str(), "CANCELED" | "CANCELLED")
                && matches!(task.status.as_str(), "cancelled" | "cancelling"))
        }) {
            error_message(ui, &error.message);
        }
        if let Some(message) = action_error {
            error_message(ui, message);
        }
        actions(ui, task, pending)
    })
    .inner
}

fn status<'a>(ui: &Ui, value: &'a str) -> (&'a str, Color32) {
    let dark = ui.visuals().dark_mode;
    match value {
        "running" => (tr("执行中"), style::accent(ui)),
        "succeeded" => (
            tr("已完成"),
            if dark {
                Color32::from_rgb(133, 201, 167)
            } else {
                Color32::from_rgb(40, 106, 72)
            },
        ),
        "failed" => (tr("失败"), error_color(dark)),
        "paused" | "pausing" => (
            tr(if value == "paused" {
                "已暂停"
            } else {
                "正在暂停"
            }),
            if dark {
                Color32::from_rgb(225, 189, 123)
            } else {
                Color32::from_rgb(127, 87, 23)
            },
        ),
        other => (
            tr(match other {
                "queued" => "排队中",
                "cancelling" => "正在取消",
                "cancelled" => "已取消",
                other => other,
            }),
            style::muted(dark),
        ),
    }
}

fn details(ui: &mut Ui, task: &LibraryTask) {
    let ink = style::muted(ui.visuals().dark_mode);
    let note = |ui: &mut Ui, text: String| {
        ui.add(Label::new(RichText::new(text).size(12.5).color(ink)).wrap());
    };
    match &task.details {
        TaskDetails::MetadataRefresh {
            provider_name,
            roots,
        } => {
            let target = std::iter::once(provider_name.as_str())
                .chain(roots.iter().map(|root| root.name.as_str()))
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            if !target.is_empty() {
                note(ui, target);
            }
        }
        TaskDetails::AlbumAutoScrape { progress, result } => {
            if progress.total > 0 {
                note(
                    ui,
                    tr("已处理 {0}/{1} 张专辑")
                        .replace("{0}", &progress.completed.to_string())
                        .replace("{1}", &progress.total.to_string()),
                );
                if !task.deletable() {
                    ui.add(
                        egui::ProgressBar::new(progress.completed as f32 / progress.total as f32)
                            .desired_width(ui.available_width())
                            .desired_height(4.)
                            .fill(style::accent_fill(ui))
                            .corner_radius(2),
                    );
                }
            }
            if task.deletable() || progress.completed > 0 {
                album_result(ui, result);
            }
        }
        TaskDetails::BulkMerge { result } if task.deletable() => {
            note(
                ui,
                tr("已合并 {0} 组，涉及 {1} 个来源，跳过 {2} 组")
                    .replace("{0}", &result.merged_groups.to_string())
                    .replace("{1}", &result.merged_sources.to_string())
                    .replace("{2}", &result.skipped_groups.to_string()),
            );
        }
        TaskDetails::BulkMerge { .. } => {}
    }
}

fn album_result(ui: &mut Ui, result: &AlbumResult) {
    let dark = ui.visuals().dark_mode;
    let ink = style::text(dark);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.;
        ui.label(
            RichText::new(tr("已保存 {0}").replace("{0}", &result.updated.to_string()))
                .size(12.5)
                .color(ink),
        );
        for (label, count, color) in [
            ("已保留 {0}", result.retained, ink),
            ("未匹配 {0}", result.not_found, ink),
            ("失败 {0}", result.failed, error_color(dark)),
        ] {
            if count > 0 {
                ui.label(
                    RichText::new(tr(label).replace("{0}", &count.to_string()))
                        .size(12.5)
                        .color(color),
                );
            }
        }
    })
    .response
    .on_hover_text(
        tr("已保存 {0}，已保留 {1}，未匹配 {2}，失败 {3}")
            .replace("{0}", &result.updated.to_string())
            .replace("{1}", &result.retained.to_string())
            .replace("{2}", &result.not_found.to_string())
            .replace("{3}", &result.failed.to_string()),
    );
}

fn error_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(238, 160, 163)
    } else {
        Color32::from_rgb(157, 56, 68)
    }
}

pub(super) fn error_message(ui: &mut Ui, message: &str) {
    let dark = ui.visuals().dark_mode;
    let tone = error_color(dark);
    Frame::new()
        .fill(style::background(dark).lerp_to_gamma(tone, 0.09))
        .corner_radius(5)
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(Label::new(RichText::new(message).size(12.5).color(tone)).wrap());
        });
}

fn actions(ui: &mut Ui, task: &LibraryTask, pending: bool) -> Option<TaskAction> {
    let choices = [
        (task.cancellable, TaskAction::Cancel, "取消"),
        (task.resumable(), TaskAction::Resume, "继续"),
        (task.pausable, TaskAction::Pause, "暂停"),
        (task.deletable(), TaskAction::Delete, "删除记录"),
    ];
    if !choices.iter().any(|(available, _, _)| *available) {
        return None;
    }
    let mut requested = None;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 24.),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().button_padding = egui::vec2(9., 3.);
            ui.spacing_mut().item_spacing.x = 5.;
            for (available, action, label) in choices {
                if available
                    && style::add_button(ui, !pending, egui::Button::new(tr(label))).clicked()
                {
                    requested = Some(action);
                }
            }
            if pending {
                ui.add(egui::Spinner::new().size(14.));
            }
        },
    );
    requested
}
