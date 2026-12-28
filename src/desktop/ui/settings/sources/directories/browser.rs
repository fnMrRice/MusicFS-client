mod row;

use super::super::DirectoryKind;
use super::{get, path_id, Load, Root, Services};
use crate::{i18n::tr, ui::style};
use eframe::egui;
use serde::Deserialize;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    name: String,
    path: String,
    available: bool,
    configured_root_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    revision: String,
    items: Vec<Item>,
    next_cursor: Option<String>,
}

struct Node {
    item: Item,
    expanded: bool,
    children: Option<Box<Branch>>,
}

#[derive(Default)]
struct Branch {
    entries: Vec<Node>,
    page: Load<Page>,
    next: Option<String>,
    revision: Option<String>,
    seen_cursors: HashSet<String>,
}

impl Branch {
    fn poll(&mut self) {
        if !self.page.poll() {
            return;
        }
        let page = self.page.value.take().unwrap();
        if self
            .revision
            .as_ref()
            .is_some_and(|old| old != &page.revision)
            || page.next_cursor.as_ref().is_some_and(|cursor| {
                cursor.is_empty() || !self.seen_cursors.insert(cursor.clone())
            })
        {
            self.page.error = Some(tr("目录列表已变化，请重新读取当前目录。").into());
            self.next = None;
            return;
        }
        self.revision = Some(page.revision);
        self.next = page.next_cursor;
        self.entries.extend(page.items.into_iter().map(|item| Node {
            item,
            expanded: false,
            children: None,
        }));
    }

    fn empty(&self) -> bool {
        self.entries.is_empty()
            && self.revision.is_some()
            && self.next.is_none()
            && self.page.error.is_none()
    }

    fn load(&mut self, ui: &egui::Ui, svc: Services<'_>, instance: &str, parent: Option<&str>) {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        if let Some(path) = parent {
            query.append_pair("path", path);
        }
        if let Some(cursor) = &self.next {
            query.append_pair("cursor", cursor);
        }
        let url = format!(
            "/admin/plugin-instances/{}/directories?{}",
            path_id(instance),
            query.finish()
        );
        let server = svc.server.clone();
        self.page
            .start(ui, svc, async move { get(&server, &url).await });
    }
}

#[derive(Default)]
pub(super) struct Browser {
    root: Branch,
    single: bool,
    pending_leaf: Option<String>,
}

impl Browser {
    pub fn single() -> Self {
        Self {
            single: true,
            ..Self::default()
        }
    }

    pub fn resolving_leaf(&self) -> bool {
        self.pending_leaf.is_some()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        svc: Services<'_>,
        instance: &str,
        roots: &[Root],
        selected: &mut Vec<(String, String, String)>,
        kind: DirectoryKind,
    ) {
        let mut tree = Tree {
            svc,
            instance,
            roots,
            selected,
            single: self.single,
            pending_leaf: &mut self.pending_leaf,
        };
        self.root.poll();
        let height = (ui.ctx().screen_rect().height() - 240.).clamp(58., 300.);
        egui::Frame::new()
            .fill(style::background(ui.visuals().dark_mode))
            .stroke(ui.visuals().window_stroke)
            .corner_radius(8)
            .inner_margin(6)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("source-directory-tree")
                    .auto_shrink([false, false])
                    .min_scrolled_height(height)
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 2.;
                        tree.branch(ui, &mut self.root, None, 0);
                        if self.root.empty() {
                            let message = match kind {
                                DirectoryKind::Music => tr("暂无可选目录。请在「本地文件读取」的「可读目录」中添加本机目录，或在对应读取插件 YAML 的 locations 中配置远程位置。"),
                                _ => tr("暂无可选目录"),
                            };
                            let response = ui.weak(message);
                            if kind == DirectoryKind::CdAlbum {
                                response.on_hover_text(tr("请在插件管理的「本地文件读取」配置中添加可读目录。"));
                            }
                        }
                    });
            });
    }
}

struct Tree<'a> {
    single: bool,
    pending_leaf: &'a mut Option<String>,
    svc: Services<'a>,
    instance: &'a str,
    roots: &'a [Root],
    selected: &'a mut Vec<(String, String, String)>,
}

impl Tree<'_> {
    fn branch(
        &mut self,
        ui: &mut egui::Ui,
        branch: &mut Branch,
        parent: Option<&str>,
        depth: usize,
    ) {
        if branch.revision.is_none() && branch.page.initial() {
            branch.load(ui, self.svc, self.instance, parent);
        }
        for node in &mut branch.entries {
            ui.push_id(egui::Id::new(&node.item.path), |ui| {
                self.node(ui, node, depth)
            });
        }

        if branch.page.busy() || branch.page.error.is_some() {
            let retry = ui
                .horizontal_wrapped(|ui| {
                    ui.add_space((depth as f32 * 16.).min(ui.available_width() / 3.));
                    branch.page.status(ui)
                })
                .inner;
            if retry {
                // 游标可能已过期，只重读出错的分支，其他展开的目录和勾选保持不变。
                *branch = Branch::default();
                branch.load(ui, self.svc, self.instance, parent);
            }
        } else if branch.next.is_some() && crate::ui::page_end_visible(ui) {
            branch.load(ui, self.svc, self.instance, parent);
        }
    }

    fn node(&mut self, ui: &mut egui::Ui, node: &mut Node, depth: usize) {
        if let Some(children) = &mut node.children {
            children.poll();
            if self.pending_leaf.as_deref() == Some(&node.item.path)
                && (!children.entries.is_empty() || children.page.error.is_some())
            {
                *self.pending_leaf = None;
            }
        }
        let leaf = node.children.as_deref().is_some_and(Branch::empty);
        let select_leaf =
            leaf && node.expanded && self.pending_leaf.as_deref() == Some(&node.item.path);
        if leaf {
            node.expanded = false;
        }
        let item = &node.item;
        let saved = item
            .configured_root_id
            .as_ref()
            .is_some_and(|id| self.roots.iter().any(|root| &root.id == id));
        let selected = self
            .selected
            .iter()
            .position(|(_, _, path)| path == &item.path);
        let (toggle, check) = row::show(
            ui,
            item,
            depth,
            node.expanded,
            leaf,
            saved && !self.single,
            selected.is_some(),
        );
        if check || select_leaf && item.available && (self.single || !saved) {
            *self.pending_leaf = None;
            if let Some(index) = selected {
                self.selected.remove(index);
            } else {
                if self.single {
                    self.selected.clear();
                }
                self.selected.push((
                    item.configured_root_id
                        .clone()
                        .filter(|_| saved)
                        .unwrap_or_else(|| format!("root-{}", Uuid::new_v4())),
                    item.name.clone(),
                    item.path.clone(),
                ));
            }
        }
        if toggle {
            node.expanded = !node.expanded;
            *self.pending_leaf = (node.expanded && self.single).then(|| item.path.clone());
        }
        if node.expanded && !leaf {
            self.branch(
                ui,
                node.children.get_or_insert_with(Box::default),
                Some(&item.path),
                depth + 1,
            );
        }
    }
}
