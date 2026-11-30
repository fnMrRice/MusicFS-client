use super::{Operations, Watch};
use crate::{browse::resource::Resource, i18n::tr, ui::Services};
use eframe::egui;
use musicfs_server_adapter::online_playlists::OnlineSource;
use uuid::Uuid;

pub(super) struct Import {
    instance: String,
    account: String,
    external: String,
    title: String,
    request_key: Uuid,
    receipt: Resource<String>,
    watch: Option<Watch>,
}

impl Import {
    fn matches(&self, source: &OnlineSource, external: &str) -> bool {
        self.instance == source.instance_id
            && source.import_account() == Some(self.account.as_str())
            && self.external == external
    }

    fn button(&self) -> (&'static str, bool) {
        if self.receipt.busy() {
            return (tr("正在提交…"), false);
        }
        let Some(watch) = &self.watch else {
            return (tr("导入歌单"), true);
        };
        if watch.job.error.is_some() {
            return (tr("重试查询"), true);
        }
        match watch.job.value.as_ref().map(|j| j.state.as_str()) {
            None | Some("queued") => (tr("排队中"), false),
            Some("running") => (tr("同步中"), false),
            Some("succeeded") => (tr("已完成"), true),
            Some("cancelled") => (tr("已取消"), true),
            _ => (tr("导入歌单"), true),
        }
    }

    fn poll(&mut self) -> (bool, Option<String>) {
        self.receipt.poll();
        if let Some(error) = self.receipt.error.take() {
            return (false, Some(error));
        }
        if let Some(job) = self.receipt.value.take() {
            self.watch = Some(Watch::new(job));
            return (true, None);
        }
        let Some(watch) = &mut self.watch else {
            return (false, None);
        };
        if watch.poll() && watch.terminal() {
            let failure = watch
                .job
                .value
                .as_ref()
                .filter(|j| j.state == "failed")
                .map(|j| j.error.as_ref().map(|e| e.code.clone()).unwrap_or_default());
            return (true, failure);
        }
        (false, None)
    }
}

impl Operations {
    pub(in crate::ui::playlists) fn import_button(
        &self,
        source: &OnlineSource,
        external: &str,
    ) -> (&'static str, bool) {
        self.imports
            .iter()
            .find(|p| p.matches(source, external))
            .map(Import::button)
            .unwrap_or_else(|| (tr("导入歌单"), source.import_account().is_some()))
    }

    pub(in crate::ui::playlists) fn import(
        &mut self,
        ui: &egui::Ui,
        svc: Services<'_>,
        source: &OnlineSource,
        external: &str,
        title: &str,
    ) {
        let Some(account) = source.import_account() else {
            return;
        };
        let entry = match self
            .imports
            .iter()
            .position(|p| p.matches(source, external))
        {
            Some(index) => &mut self.imports[index],
            None => {
                self.imports.push(Import {
                    instance: source.instance_id.clone(),
                    account: account.into(),
                    external: external.into(),
                    title: title.into(),
                    request_key: Uuid::new_v4(),
                    receipt: Resource::default(),
                    watch: None,
                });
                self.imports.last_mut().unwrap()
            }
        };
        if entry.receipt.busy() {
            return;
        }
        if let Some(watch) = &mut entry.watch {
            if !watch.terminal() {
                if watch.job.error.is_some() {
                    watch.check(ui.ctx(), svc, true);
                }
                return;
            }
            // 已确认的终态开启新导入。提交响应丢失时继续使用原幂等键。
            entry.request_key = Uuid::new_v4();
            entry.watch = None;
        }
        entry.title = title.into();
        let server = svc.server.clone();
        let source = source.clone();
        let external = external.to_owned();
        let key = entry.request_key.to_string();
        entry.receipt.start(ui.ctx(), svc.runtime, async move {
            server.import_playlist(&source, &external, &key).await
        });
    }

    pub(in crate::ui::playlists) fn poll_imports(
        &mut self,
        ctx: &egui::Context,
        svc: Services<'_>,
    ) -> (bool, Vec<(String, String)>) {
        let mut refresh = false;
        let mut failures = Vec::new();
        for entry in &mut self.imports {
            let (changed, error) = entry.poll();
            refresh |= changed;
            if let Some(error) = error {
                failures.push((entry.title.clone(), error));
            }
            if let Some(watch) = &mut entry.watch {
                watch.check(ctx, svc, false);
            }
        }
        (refresh, failures)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musicfs_server_adapter::online_playlists::{PlaylistError, SyncJob};
    use tokio::runtime::{Builder, Runtime};

    fn complete<T: Send + 'static>(
        rt: &Runtime,
        resource: &mut Resource<T>,
        value: Result<T, String>,
    ) {
        let (sent, received) = tokio::sync::oneshot::channel();
        resource.start(&egui::Context::default(), rt.handle(), async move {
            sent.send(()).unwrap();
            value
        });
        rt.block_on(received).unwrap();
    }

    fn entry() -> Import {
        Import {
            instance: "source".into(),
            account: "listener".into(),
            external: "playlist".into(),
            title: "Playlist".into(),
            request_key: Uuid::new_v4(),
            receipt: Resource::default(),
            watch: None,
        }
    }

    #[test]
    fn reports_submission_and_job_failures_once_and_keeps_poll_errors_retryable() {
        let rt = Builder::new_current_thread().build().unwrap();
        let mut import = entry();
        complete(&rt, &mut import.receipt, Err("Unavailable".into()));
        assert_eq!(import.button(), (tr("正在提交…"), false));
        assert_eq!(import.poll(), (false, Some("Unavailable".into())));
        assert_eq!(import.poll(), (false, None));
        assert_eq!(import.button(), (tr("导入歌单"), true));

        complete(&rt, &mut import.receipt, Ok("job".into()));
        assert_eq!(import.poll(), (true, None));
        assert_eq!(import.button(), (tr("排队中"), false));
        let job = |state: &str| SyncJob {
            job_id: "job".into(),
            state: state.into(),
            error: (state == "failed").then(|| PlaylistError {
                code: "SYNC_FAILED".into(),
            }),
        };
        complete(
            &rt,
            &mut import.watch.as_mut().unwrap().job,
            Ok(job("running")),
        );
        assert_eq!(import.poll(), (false, None));
        assert_eq!(import.button(), (tr("同步中"), false));
        complete(
            &rt,
            &mut import.watch.as_mut().unwrap().job,
            Err("Offline".into()),
        );
        assert_eq!(import.poll(), (false, None));
        assert_eq!(import.button(), (tr("重试查询"), true));
        complete(
            &rt,
            &mut import.watch.as_mut().unwrap().job,
            Ok(job("failed")),
        );
        assert_eq!(import.poll(), (true, Some("SYNC_FAILED".into())));
        assert_eq!(import.poll(), (false, None));
        assert_eq!(import.button(), (tr("导入歌单"), true));
    }

    #[test]
    fn import_button_tracks_the_source_account_and_playlist() {
        let mut ops = Operations::default();
        ops.imports.push(Import {
            watch: Some(Watch::new("job".into())),
            ..entry()
        });
        let source = |instance: &str, account: &str| -> OnlineSource {
            serde_json::from_value(
                serde_json::json!({"instanceId": instance, "accountId": account}),
            )
            .unwrap()
        };
        let current = source("source", "listener");
        assert_eq!(
            ops.import_button(&current, "playlist"),
            (tr("排队中"), false)
        );
        for (source, id) in [
            (current, "another"),
            (source("other", "listener"), "playlist"),
            (source("source", "other"), "playlist"),
        ] {
            assert_eq!(ops.import_button(&source, id), (tr("导入歌单"), true));
        }
    }
}
