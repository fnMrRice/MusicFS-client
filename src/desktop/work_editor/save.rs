use crate::{
    i18n::tr,
    task::Task,
    ui::{style, Services},
};
use eframe::egui;
use musicfs_server_adapter::{
    cd_album::{CdAlbumInput, CdLocation},
    Work,
};
use uuid::Uuid;

enum Step {
    Work(Work),
    Preview(String),
    Imported,
}

pub(super) struct Save {
    pub error: Option<String>,
    pub rejected: bool,
    pub created: Option<Work>,
    task: Option<Task<Step>>,
    input: CdAlbumInput,
    kind: String,
    existing: Option<(String, u64)>,
    location: Option<CdLocation>,
    preview: Option<String>,
    write_key: String,
    import_key: String,
}

impl Save {
    pub fn new(
        kind: &str,
        input: CdAlbumInput,
        original: Option<&Work>,
        location: Option<CdLocation>,
    ) -> Self {
        Self {
            kind: kind.into(),
            input,
            existing: original.map(|work| (work.work_id.clone(), work.revision)),
            location,
            created: None,
            preview: None,
            task: None,
            error: None,
            rejected: false,
            write_key: Uuid::new_v4().to_string(),
            import_key: Uuid::new_v4().to_string(),
        }
    }

    pub fn busy(&self) -> bool {
        self.task.is_some()
    }

    pub fn status(&mut self, ui: &mut egui::Ui, svc: Services<'_>) -> (bool, Option<String>) {
        if self.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if self.created.is_some() {
                    tr("正在导入目录…")
                } else {
                    tr("正在保存…")
                });
            });
            return (false, None);
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        let conflict =
            self.existing.is_some() && self.error.as_ref().is_some_and(|v| v.contains("HTTP 409"));
        if self.created.is_some() {
            ui.label(tr(
                "专辑已创建，目录导入尚未完成。可以重试导入，或打开专辑查看。",
            ));
        } else if conflict {
            ui.label(tr("作品资料已被修改。请刷新最新资料后重新编辑。"));
        } else {
            ui.label(tr("保存结果待确认，请重试或关闭后刷新。"));
        }
        if !conflict
            && style::button(
                ui,
                if self.created.is_some() {
                    tr("重试导入")
                } else {
                    tr("重试确认保存")
                },
            )
            .clicked()
        {
            self.run(ui.ctx(), svc);
        }
        if !self.busy()
            && style::button(
                ui,
                if self.created.is_some() {
                    tr("查看专辑")
                } else if conflict {
                    tr("刷新资料")
                } else {
                    tr("关闭")
                },
            )
            .clicked()
        {
            return (
                true,
                self.created
                    .as_ref()
                    .map(|work| work.work_id.clone())
                    .or_else(|| self.existing.as_ref().map(|(id, _)| id.clone())),
            );
        }
        (false, None)
    }

    pub fn run(&mut self, ctx: &egui::Context, svc: Services<'_>) {
        if self.busy() {
            return;
        }
        self.error = None;
        let server = svc.server.clone();
        if let Some(work) = &self.created {
            let id = work.work_id.clone();
            if let Some(preview) = self.preview.clone() {
                let key = self.import_key.clone();
                self.task = Some(Task::spawn(svc.runtime, ctx, async move {
                    server.confirm_cd(&id, &preview, &key).await?;
                    Ok(Step::Imported)
                }));
            } else if let Some(location) = self.location.clone() {
                self.task = Some(Task::spawn(svc.runtime, ctx, async move {
                    Ok(Step::Preview(
                        server.preview_cd(&id, &location).await?.preview_id,
                    ))
                }));
            }
        } else {
            let (input, kind, key, existing) = (
                self.input.clone(),
                self.kind.clone(),
                self.write_key.clone(),
                self.existing.clone(),
            );
            self.task = Some(Task::spawn(svc.runtime, ctx, async move {
                let work = match existing {
                    Some((id, revision)) => {
                        server
                            .update_work(&kind, &id, revision, &input, &key)
                            .await?
                    }
                    None => server.create_work(&kind, &input, &key).await?,
                };
                Ok(Step::Work(work))
            }));
        }
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        svc: Services<'_>,
        recent_tags: &mut Vec<String>,
    ) -> Option<String> {
        let result = self.task.as_mut()?.poll()?;
        self.task = None;
        match result {
            Ok(Step::Work(work)) => {
                remember_tags(recent_tags, &self.input.tags);
                let done = self.location.is_none();
                self.created = Some(work);
                if done {
                    return self.created.as_ref().map(|work| work.work_id.clone());
                }
            }
            Ok(Step::Preview(id)) => self.preview = Some(id),
            Ok(Step::Imported) => return self.created.as_ref().map(|work| work.work_id.clone()),
            Err(error) => {
                let rejected = error.contains("HTTP 4");
                if self.created.is_some() && rejected {
                    self.preview = None;
                    self.import_key = Uuid::new_v4().to_string();
                }
                self.rejected = self.created.is_none()
                    && rejected
                    && (self.existing.is_none() || !error.contains("HTTP 409"));
                self.error = Some(error);
                return None;
            }
        }
        self.run(ctx, svc);
        None
    }
}

fn remember_tags(recent: &mut Vec<String>, saved: &[String]) {
    const LIMIT: usize = 8;
    // 提交前标签已去重，同次保存的标签沿用输入顺序。
    recent.retain(|tag| !saved.contains(tag));
    recent.splice(..0, saved.iter().take(LIMIT).cloned());
    recent.truncate(LIMIT);
}

#[cfg(test)]
mod tests {
    use super::remember_tags;

    #[test]
    fn recent_tags_promote_reused_tags_and_keep_the_first_eight_in_input_order() {
        let mut recent = vec!["Rock".into(), "Live".into(), "Pop".into()];
        remember_tags(&mut recent, &["Pop".into(), "Jazz".into(), "Live".into()]);
        assert_eq!(recent, ["Pop", "Jazz", "Live", "Rock"]);
        let batch = (1..=10).map(|i| i.to_string()).collect::<Vec<_>>();
        remember_tags(&mut recent, &batch);
        remember_tags(&mut recent, &[]);
        assert_eq!(recent.as_slice(), &batch[..8]);
    }
}
