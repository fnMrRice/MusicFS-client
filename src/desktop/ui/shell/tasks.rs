#[path = "task_popup.rs"]
mod task_popup;
#[path = "task_row.rs"]
mod task_row;
use super::{style, Services};
use crate::{i18n::tr, task::Task};
use eframe::egui::Ui;
use musicfs_server_adapter::{
    tasks::{LibraryTask, TaskAction, TaskDetails, TaskPage, TaskSnapshot, TaskUpdates},
    ServerSession,
};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Queue {
    page: TaskPage,
    updates: Option<TaskUpdates>,
    waiting: bool,
    history: Vec<LibraryTask>,
    history_pages: usize,
    history_cursor: Option<String>,
    history_cursors: HashSet<String>,
    history_error: Option<String>,
    pending: Option<Task<(TaskPage, HashSet<String>)>>,
    changed_during_read: HashMap<String, LibraryTask>,
    actions: HashMap<String, Task<()>>,
    action_errors: HashMap<String, String>,
    subscription_error: Option<String>,
}

impl Queue {
    fn subscribe(&mut self, svc: Services<'_>) {
        self.updates = Some(svc.activity.subscribe_tasks());
        self.waiting = true;
        self.subscription_error = None;
    }

    fn action_pending(&self, id: &str) -> bool {
        self.actions.contains_key(id)
    }

    fn action_error(&self, id: &str) -> Option<&str> {
        self.action_errors.get(id).map(String::as_str)
    }

    fn start_action(&mut self, ui: &Ui, svc: Services<'_>, id: String, action: TaskAction) {
        if self.action_pending(&id) {
            return;
        }
        self.action_errors.remove(&id);
        let server = svc.server.clone();
        self.actions.insert(
            id.clone(),
            Task::spawn(svc.runtime, ui.ctx(), async move {
                server.control_task(&id, action).await
            }),
        );
    }

    fn apply(&mut self, snapshot: TaskSnapshot) -> bool {
        let previous = std::mem::replace(&mut self.page, snapshot.page);
        self.waiting = false;
        self.subscription_error = None;
        if self.page.next_cursor.is_none() {
            self.history_pages = 0;
        }
        let first: HashSet<_> = self.page.items.iter().map(|row| row.id.as_str()).collect();
        let overlap = previous
            .items
            .iter()
            .any(|row| first.contains(row.id.as_str()));
        if self.history_pages == 0 || snapshot.reset || !overlap {
            self.history.clear();
            self.history_cursor = None;
            self.history_cursors.clear();
            self.history_error = None;
            self.pending = None;
            self.changed_during_read.clear();
            return self.history_pages > 0;
        }
        let changed: HashMap<_, _> = snapshot
            .changed
            .into_iter()
            .map(|row| (row.id.clone(), row))
            .collect();
        if self.pending.is_some() {
            self.changed_during_read.extend(changed.clone());
        }
        // 新任务可能把首屏末尾的旧任务挤到历史区，保留已展开的连续范围。
        self.history = previous
            .items
            .into_iter()
            .chain(self.history.drain(..))
            .filter(|row| !first.contains(row.id.as_str()))
            .map(|row| changed.get(&row.id).cloned().unwrap_or(row))
            .collect();
        false
    }

    fn load_history(&mut self, ui: &Ui, svc: Services<'_>, cursor: String, pages: usize) {
        let server = svc.server.clone();
        self.history_error = None;
        let cursors = self.history_cursors.clone();
        self.changed_during_read.clear();
        self.pending = Some(Task::spawn(svc.runtime, ui.ctx(), async move {
            read_history(&server, cursor, pages, cursors).await
        }));
    }

    fn next_history(&self) -> Option<(&str, usize)> {
        let cursor = if self.history_cursors.is_empty() {
            self.page.next_cursor.as_deref()
        } else {
            self.history_cursor.as_deref()
        }?;
        // 快照重置或读取失败时，从已确认的游标补齐此前展开的范围。
        let pages = self
            .history_pages
            .saturating_sub(self.history_cursors.len())
            .max(1);
        Some((cursor, pages))
    }

    fn history_footer(&mut self, ui: &mut Ui, svc: Services<'_>) {
        if self.pending.is_some() {
            ui.spinner();
            return;
        }
        let Some((cursor, pages)) = self.next_history() else {
            return;
        };
        if let Some(error) = &self.history_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if !style::button(ui, tr("重试")).clicked() {
                return;
            }
        } else if !crate::ui::page_end_visible(ui) {
            return;
        }
        let cursor = cursor.to_owned();
        self.history_pages = self.history_cursors.len() + pages;
        self.load_history(ui, svc, cursor, pages);
    }

    fn append(&mut self, page: TaskPage) {
        let mut ids: HashSet<_> = self
            .page
            .items
            .iter()
            .chain(&self.history)
            .map(|row| row.id.clone())
            .collect();
        self.history.extend(
            page.items
                .into_iter()
                .filter(|row| ids.insert(row.id.clone()))
                .map(|row| self.changed_during_read.remove(&row.id).unwrap_or(row)),
        );
        self.changed_during_read.clear();
        self.history_cursor = page.next_cursor;
    }

    pub(super) fn button(&mut self, ui: &mut Ui, svc: Services<'_>) -> bool {
        let mut catalog_changed = false;
        if let Some(result) = self.pending.as_mut().and_then(Task::poll) {
            self.pending = None;
            match result {
                Ok((page, cursors)) => {
                    self.history_cursors = cursors;
                    self.history_pages = self.history_cursors.len();
                    self.append(page);
                }
                Err(e) => self.history_error = Some(e),
            }
        }
        // HTTP 只确认操作。任务状态、历史页与角标统一采用订阅快照。
        self.actions.retain(|id, request| match request.poll() {
            Some(Err(error)) => {
                self.action_errors.insert(id.clone(), error);
                false
            }
            Some(Ok(())) => false,
            None => true,
        });
        if self.updates.is_none() {
            self.subscribe(svc);
        }
        if let Some(update) = self.updates.as_mut().and_then(TaskUpdates::take) {
            match update {
                Ok(snapshot) => {
                    catalog_changed =
                        snapshot
                            .page
                            .items
                            .iter()
                            .chain(&snapshot.changed)
                            .any(|task| {
                                let updated = match &task.details {
                                    TaskDetails::AlbumAutoScrape { result, .. } => {
                                        result.updated > 0
                                    }
                                    TaskDetails::BulkMerge { result } => result.merged_groups > 0,
                                    TaskDetails::MetadataRefresh { .. } => true,
                                };
                                updated
                                    && task.deletable()
                                    && !self
                                        .page
                                        .items
                                        .iter()
                                        .chain(&self.history)
                                        .any(|old| old.id == task.id && old.status == task.status)
                            });
                    if self.apply(snapshot) {
                        if let Some(cursor) = self.page.next_cursor.clone() {
                            self.load_history(ui, svc, cursor, self.history_pages);
                        }
                    }
                    self.action_errors.retain(|id, _| {
                        self.page
                            .items
                            .iter()
                            .chain(&self.history)
                            .any(|row| &row.id == id)
                    });
                }
                Err(error) => {
                    self.waiting = false;
                    self.subscription_error = Some(error);
                }
            }
        }
        self.show_popup(ui, svc);
        catalog_changed
    }
}

async fn read_history(
    server: &ServerSession,
    mut cursor: String,
    pages: usize,
    mut cursors: HashSet<String>,
) -> Result<(TaskPage, HashSet<String>), String> {
    let mut result = TaskPage::default();
    for _ in 0..pages {
        if cursor.is_empty() || !cursors.insert(cursor.clone()) {
            return Err("Repeated MusicFS task cursor.".into());
        }
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("limit", "50")
            .append_pair("cursor", &cursor)
            .finish();
        let value = server
            .settings_json("GET", &format!("/tasks?{query}"), None, &[])
            .await?;
        let page: TaskPage =
            serde_json::from_value(value).map_err(|_| "Invalid MusicFS task page.")?;
        result.items.extend(page.items);
        result.next_cursor = page.next_cursor;
        let Some(next) = &result.next_cursor else {
            break;
        };
        if next.is_empty() || cursors.contains(next) {
            return Err("Invalid MusicFS task cursor.".into());
        }
        cursor = next.clone();
    }
    Ok((result, cursors))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, status: &str) -> LibraryTask {
        LibraryTask {
            id: id.into(),
            status: status.into(),
            cancellable: false,
            pausable: false,
            error: None,
            details: TaskDetails::MetadataRefresh {
                provider_name: String::new(),
                roots: vec![],
            },
        }
    }

    fn page(ids: &[&str]) -> TaskPage {
        TaskPage {
            items: ids.iter().map(|id| task(id, "queued")).collect(),
            next_cursor: Some("cursor".into()),
            active_count: 1,
        }
    }

    #[test]
    fn pushed_head_preserves_open_history_and_updates_old_rows() {
        let mut queue = Queue {
            page: page(&["b", "a"]),
            history: vec![task("old", "running")],
            history_pages: 1,
            history_cursor: Some("tail".into()),
            history_cursors: HashSet::from(["cursor".into()]),
            ..Default::default()
        };
        assert!(!queue.apply(TaskSnapshot {
            page: page(&["c", "b"]),
            changed: vec![task("old", "succeeded")],
            reset: false
        }));
        assert_eq!(
            queue
                .history
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "old"]
        );
        assert_eq!(queue.history[1].status, "succeeded");
        assert_eq!(queue.history_cursor.as_deref(), Some("tail"));
        assert_eq!(queue.next_history(), Some(("tail", 1)));
        // 续页失败、再试及快照重置都需要保留已展开的深度。
        queue.history_pages = 2;
        assert_eq!(queue.next_history(), Some(("tail", 1)));
        assert!(queue.apply(TaskSnapshot {
            page: page(&["c", "b"]),
            changed: vec![],
            reset: true
        }));
        assert!(queue.history.is_empty());
        assert_eq!(queue.next_history(), Some(("cursor", 2)));
    }
}
