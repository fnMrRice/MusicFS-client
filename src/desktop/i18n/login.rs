use super::{tr, translate, Ordering, CURRENT};
use std::borrow::Cow;

pub fn login_error(message: &str) -> Cow<'_, str> {
    localized_error(message, CURRENT.load(Ordering::Relaxed))
        .unwrap_or_else(|| tr("登录失败，请重试。").into())
}

pub fn known_login_error(message: &str) -> Option<Cow<'_, str>> {
    localized_notice(message, CURRENT.load(Ordering::Relaxed))
}

fn localized_notice(message: &str, language: usize) -> Option<Cow<'static, str>> {
    if let Some(reason) = message.strip_prefix("Signed in for this session only. ") {
        let key = error_key(reason).unwrap_or("无法保存登录信息。");
        let notice = translate("仅本次登录有效。{0}", language);
        return Some(notice.replace("{0}", translate(key, language)).into());
    }
    error_key(message).map(|key| translate(key, language).into())
}

// 只向登录页插入已翻译的原因和数字状态码，其他页面仍能显示各自的服务端错误。
fn localized_error(message: &str, language: usize) -> Option<Cow<'static, str>> {
    if let Some(reply) = message.strip_prefix("MusicFS returned ") {
        let (_, status) = reply.strip_suffix(").")?.rsplit_once(" (HTTP ")?;
        if status.len() != 3 || !status.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let key = match status {
            "403" => "服务器拒绝了访问请求（HTTP {0}）。请联系管理员。",
            "429" => "请求过于频繁（HTTP {0}），请稍后重试。",
            _ => "服务器返回错误（HTTP {0}），请检查服务器状态后重试。",
        };
        return Some(translate(key, language).replace("{0}", status).into());
    }
    localized_notice(message, language)
}

fn error_key(message: &str) -> Option<&'static str> {
    Some(match message {
        "The saved MusicFS server identity has changed. Sign in manually." => {
            "服务器身份与上次登录时不同。请确认服务器地址后手动登录。"
        }
        "The saved MusicFS account has changed. Sign in manually." => {
            "上次登录的账号已变更，请手动登录。"
        }
        "Saved login belongs to another server. Sign in manually." => {
            "已保存的登录信息属于其他服务器，请手动登录。"
        }
        "Saved login is unavailable. Sign in manually." => "找不到已保存的登录信息，请手动登录。",
        "Invalid saved login." | "Invalid saved login identifier." => {
            "已保存的登录信息无效，请手动登录。"
        }
        "Invalid saved server or account identity." => "无法保存服务器或账号的身份信息。",
        "The system credential store is unavailable or locked." => "系统凭据库不可用或已锁定。",
        "The login exceeds the system credential storage limit." => "登录信息超出系统凭据库的容量限制。",
        "Could not remove a saved login from the system credential store. Cleanup will retry on startup." => {
            "无法从系统凭据库删除登录信息，下次启动时会重试。"
        }
        "Desktop preferences storage is unavailable." => "无法访问桌面客户端设置的存储位置。",
        s if s.starts_with("Could not save desktop preferences: ") => "无法保存桌面客户端设置。",
        "Enter a valid MusicFS server URL." | "Invalid MusicFS URL." => "请输入有效的 MusicFS 服务器地址。",
        "Use HTTPS or a loopback HTTP MusicFS server address." => {
            "请使用 HTTPS 服务器地址。连接本机时也可以使用 HTTP。"
        }
        "Enter a valid MusicFS access token." => "请输入有效的登录令牌。",
        "MusicFS authentication required (HTTP 401)." => "身份验证失败（HTTP 401），请检查登录令牌。",
        "Unable to reach the MusicFS server." => "无法连接服务器，请检查地址和网络连接。",
        "Unable to initialize the MusicFS connection." | "Could not initialize the public image client." => {
            "无法初始化 MusicFS 连接，请重试。"
        }
        "This endpoint is not a ready MusicFS v1 server." => {
            "此地址没有就绪的 MusicFS v1 服务，请检查地址或稍后重试。"
        }
        "MusicFS response is too large." => "服务器响应过大，无法读取。",
        "Failed to read the MusicFS response." => "读取服务器响应失败，请重试。",
        "Invalid MusicFS response." => "服务器返回了无效响应，请检查服务器地址。",
        "Unable to sign in to MusicFS." => "登录失败，请检查网络连接后重试。",
        "MusicFS did not establish a valid session." => "服务器未能建立有效会话，请重新登录。",
        "Your MusicFS session expired. Sign in again." => "登录已过期，请重新登录。",
        "MusicFS session closed." => "登录会话已结束，请重新登录。",
        "Unable to revoke the MusicFS session." => "无法在服务器上结束本次会话。",
        "Background task stopped." => "后台任务已中断，请重试。",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_server_identity_and_remember_password_follow_the_language() {
        let reason = "The saved MusicFS server identity has changed. Sign in manually.";
        let expected = [
            ("手动登录", "记住密码"),
            ("sign in manually", "Remember password"),
            ("手動登入", "記住密碼"),
            ("手動でログイン", "パスワードを記憶する"),
        ];
        for (lang, (hint, label)) in expected.into_iter().enumerate() {
            assert!(localized_error(reason, lang).unwrap().contains(hint));
            assert_eq!(translate("记住密码", lang), label);
        }
    }

    #[test]
    fn dynamic_details_only_expose_localized_reasons_and_numeric_status() {
        for language in 0..4 {
            let reason = "The system credential store is unavailable or locked.";
            let detail = localized_error(reason, language).unwrap();
            let notice = format!("Signed in for this session only. {reason}");
            let translated = localized_error(&notice, language).unwrap();
            assert!(translated.contains(detail.as_ref()) && translated != detail);
            let http = localized_error("MusicFS returned SECRET (HTTP 503).", language).unwrap();
            assert!(http.contains("503") && !http.contains("SECRET"));
            for problem in [
                "Signed in for this session only. SECRET",
                "Could not save desktop preferences: SECRET",
            ] {
                assert!(!localized_error(problem, language)
                    .unwrap()
                    .contains("SECRET"));
            }
        }
        assert!(localized_error("MusicFS returned CODE (HTTP SECRET).", 0).is_none());
        assert!(!login_error("SECRET").contains("SECRET"));
    }
}
