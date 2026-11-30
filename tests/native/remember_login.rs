use super::*;
use crate::model::DesktopState;
use eframe::egui::Context;
use std::time::{Duration, Instant};

#[test]
fn remembered_token_remains_available_after_network_or_server_rejection() {
    assert!(!requires_new_token(UNAVAILABLE));
    assert!(!requires_new_token("Unable to reach the MusicFS server."));
    assert!(!requires_new_token(
        "MusicFS authentication required (HTTP 401)."
    ));
    assert!(requires_new_token(MISSING));
    assert!(requires_new_token(INVALID_RECORD));
    assert!(requires_new_token(INVALID_ID));
}

#[test]
fn reads_only_the_token_from_current_and_legacy_credential_records() {
    for record in [
        "fixture",
        "https://old.example\0obsolete-process\0fixture",
        "https://old.example\0obsolete-process\0old-user\0fixture",
    ] {
        assert_eq!(saved_token(record.as_bytes()).unwrap(), "fixture");
    }
    for malformed in [
        "",
        "https://old.example\0fixture",
        "server\0instance\0",
        "two words",
    ] {
        assert_eq!(
            saved_token(malformed.as_bytes()).unwrap_err(),
            INVALID_RECORD
        );
    }
}

// 此测试只使用临时配置、随机项及测试专用的系统凭据库命名空间。
#[test]
#[ignore]
fn isolated_remember_password_and_stay_signed_in() {
    let endpoint = std::env::var("MUSICFS_TEST_ENDPOINT").unwrap();
    let other_endpoint = std::env::var("MUSICFS_TEST_SECOND_ENDPOINT").unwrap();
    assert!(endpoint.starts_with("http://127.0.0.1:"));
    assert!(other_endpoint.starts_with("http://127.0.0.1:"));
    assert_ne!(endpoint, other_endpoint);
    let token = Zeroizing::new(std::env::var("MUSICFS_TEST_TOKEN").unwrap());
    let rt = tokio::runtime::Runtime::new().unwrap();
    // 保持临时目录的所有权直到测试结束。
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("preferences.json");
    let mut state = DesktopState::at_settings(rt.handle().clone(), Some(file.clone()));
    let ctx = Context::default();
    let wait = |state: &mut DesktopState| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            state.update(&ctx);
            if !state.busy && !state.cleanup_due && state.cleanup.is_none() {
                break;
            }
            assert!(Instant::now() < deadline, "Login did not resolve");
            std::thread::sleep(Duration::from_millis(15));
        }
    };
    state.connect(endpoint.clone(), token.to_string(), false, false, &ctx);
    wait(&mut state);
    assert!(state.connection.is_some());
    assert!(state.prefs.saved_login.is_none());
    state.disconnect(&ctx);
    wait(&mut state);
    state.connect(endpoint.clone(), token.to_string(), true, false, &ctx);
    wait(&mut state);
    assert!(state.error.is_none(), "{:?}", state.error);
    let id = state
        .prefs
        .saved_login
        .clone()
        .expect("Missing saved login");
    let _guard = NewLogin(Some(id.clone()));
    assert!(read(&id).unwrap().as_slice() == token.as_bytes());
    let first_instance = state
        .connection
        .as_ref()
        .unwrap()
        .server
        .info
        .instance_id
        .clone();
    assert!(state.prefs.password_only);
    let before = std::fs::read_to_string(&file).unwrap();
    assert!(!before.contains(token.as_str()));
    state.shutdown();
    // 旧三字段凭据记载上次运行的进程，服务器原址重启后仍应成功。
    let previous_instance = std::env::var("MUSICFS_TEST_PREVIOUS_INSTANCE_ID")
        .unwrap_or_else(|_| "previous-process".into());
    assert_ne!(previous_instance, first_instance);
    let previous_run = Zeroizing::new(format!(
        "{endpoint}\0{previous_instance}\0{}",
        token.as_str()
    ));
    save(&id, previous_run.as_bytes()).unwrap();
    let mut restarted = DesktopState::at_settings(rt.handle().clone(), Some(file.clone()));
    wait(&mut restarted);
    restarted.connect_saved(endpoint.clone(), false, &ctx);
    wait(&mut restarted);
    let session = &restarted.connection.as_ref().unwrap().server;
    assert_eq!(session.info.instance_id, first_instance);
    restarted.shutdown();
    let mut prompted = DesktopState::at_settings(rt.handle().clone(), Some(file.clone()));
    wait(&mut prompted);
    assert!(prompted.connection.is_none() && prompted.prefs.password_only);
    prompted.connect_saved(other_endpoint.clone(), true, &ctx);
    wait(&mut prompted);
    assert!(prompted.connection.is_some() && !prompted.prefs.password_only);
    assert_eq!(prompted.prefs.saved_login.as_deref(), Some(id.as_str()));
    assert_eq!(prompted.prefs.endpoint, other_endpoint);
    let second = &prompted.connection.as_ref().unwrap().server;
    assert_eq!(second.info.endpoint, other_endpoint);
    assert_ne!(second.info.instance_id, first_instance);
    prompted.shutdown();
    // 模拟旧版首次迁移：记录里仍是第一台服务器，启动时应使用当前选择的第二台。
    let legacy = Zeroizing::new(format!(
        "{endpoint}\0{first_instance}\0old-user\0{}",
        token.as_str()
    ));
    save(&id, legacy.as_bytes()).unwrap();
    let mut restored = DesktopState::at_settings(rt.handle().clone(), Some(file.clone()));
    wait(&mut restored);
    let session = &restored
        .connection
        .as_ref()
        .expect("Saved login did not resume")
        .server;
    assert_eq!(session.info.endpoint, other_endpoint);
    assert!(rt.block_on(session.tracks("", None)).is_ok());
    rt.block_on(session.logout()).unwrap();
    restored.expiry_check = Instant::now() - Duration::from_secs(2);
    wait(&mut restored);
    assert!(rt
        .block_on(
            restored
                .connection
                .as_ref()
                .unwrap()
                .server
                .tracks("", None)
        )
        .is_ok());
    restored.disconnect(&ctx);
    wait(&mut restored);
    assert!(restored.connection.is_none() && restored.prefs.password_only);
    assert_eq!(restored.prefs.saved_login.as_deref(), Some(id.as_str()));
    // 用户再次输入令牌并勾选记住，新记录写入后应清理旧记录。
    restored.connect(other_endpoint, token.to_string(), true, false, &ctx);
    wait(&mut restored);
    assert!(restored.connection.is_some() && restored.prefs.password_only);
    let replacement = restored
        .prefs
        .saved_login
        .clone()
        .expect("Missing replacement credential");
    let _replacement_guard = NewLogin(Some(replacement.clone()));
    assert_ne!(replacement, id);
    assert!(read(&replacement).unwrap().as_slice() == token.as_bytes());
    assert!(matches!(
        entry(&id, 0).unwrap().get_secret(),
        Err(Error::NoEntry)
    ));
    let persisted = DesktopState::at_settings(rt.handle().clone(), Some(file.clone()));
    assert_eq!(
        persisted.prefs.saved_login.as_deref(),
        Some(replacement.as_str())
    );
    assert!(persisted.prefs.forgotten_logins.is_empty());
    restored.disconnect(&ctx);
    wait(&mut restored);
    restored.forget();
    wait(&mut restored);
    assert!(restored.connection.is_none() && restored.prefs.saved_login.is_none());
    assert!(matches!(
        entry(&replacement, 0).unwrap().get_secret(),
        Err(Error::NoEntry)
    ));
    assert!(!std::fs::read_to_string(file)
        .unwrap()
        .contains(&replacement));
}

// 每条记录都使用专用测试命名空间中的随机标识，只读写本次创建的两段凭据。
#[cfg(windows)]
#[test]
#[ignore = "requires the current Windows user's credential store"]
fn windows_remembered_password_roundtrip() {
    use windows_sys::Win32::Security::Credentials::{
        CredFree, CredReadW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };
    let slot = Uuid::new_v4().to_string();
    let guard = NewLogin(Some(slot.clone()));
    let token = Zeroizing::new("x".repeat(PART + 73));
    let secret = Zeroizing::new(format!(
        "http://127.0.0.1:1\0test-instance\0test-user\0{}",
        token.as_str()
    ));
    save(&slot, secret.as_bytes()).unwrap();
    let record = read(&slot).unwrap();
    assert!(record.as_slice() == secret.as_bytes());
    assert!(saved_token(&record).unwrap() == token.as_str());

    let item = entry(&slot, 0).unwrap();
    let win = item
        .get_credential()
        .downcast_ref::<keyring::windows::WinCredential>()
        .unwrap();
    let name: Vec<_> = win.target_name.encode_utf16().chain([0]).collect();
    let mut data = std::ptr::null_mut();
    assert_ne!(
        unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut data) },
        0
    );
    let scope = unsafe { (*data).Persist };
    unsafe { CredFree(data.cast()) };
    assert_eq!(scope, CRED_PERSIST_LOCAL_MACHINE);

    drop(guard);
    for index in 0..2 {
        assert!(matches!(
            entry(&slot, index).unwrap().get_secret(),
            Err(Error::NoEntry)
        ));
    }
}
