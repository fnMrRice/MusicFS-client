use super::DesktopSystem;
use tokio::runtime::Handle;

impl DesktopSystem {
    pub(crate) fn notify(&self, _runtime: &Handle, title: &str, body: &str) {
        #[cfg(windows)]
        if let Some(shell) = &self.shell {
            if let Err(error) = shell.notify(title, body) {
                eprintln!("MusicFS desktop notification failed: {error}");
            }
        }
        #[cfg(target_os = "linux")]
        {
            let (title, body) = (title.to_owned(), body.to_owned());
            _runtime.spawn(async move {
                if let Err(error) = freedesktop_notification(&title, &body).await {
                    eprintln!("MusicFS desktop notification failed: {error}");
                }
            });
        }
        #[cfg(target_os = "macos")]
        {
            let (title, body) = (format!("MusicFS · {title}"), body.to_owned());
            _runtime.spawn_blocking(move || {
                // 固定脚本只从参数读取文本，独立运行的客户端也能通过通知中心投递。
                let script = "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run";
                match std::process::Command::new("/usr/bin/osascript")
                    .args(["-e", script, &title, &body])
                    .status()
                {
                    Ok(status) if status.success() => {}
                    Ok(status) => eprintln!("MusicFS desktop notification failed: {status}"),
                    Err(error) => eprintln!("MusicFS desktop notification failed: {error}"),
                }
            });
        }
    }
}

#[cfg(target_os = "linux")]
async fn freedesktop_notification(title: &str, body: &str) -> mpris_server::zbus::Result<()> {
    use mpris_server::zbus::{zvariant::Value, Connection, Proxy};
    use std::collections::HashMap;

    let connection = Connection::session().await?;
    let proxy = Proxy::new(
        &connection,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await?;
    // 通知正文可包含标记，把平台歌单名和服务端错误按纯文本显示。
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let actions: &[&str] = &[];
    let hints = HashMap::<&str, Value<'_>>::new();
    let _: u32 = proxy
        .call(
            "Notify",
            &("MusicFS", 0_u32, "", title, body, actions, hints, -1_i32),
        )
        .await?;
    Ok(())
}
