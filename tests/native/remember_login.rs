use super::*;
use crate::model::DesktopState;
use eframe::egui::Context;
use std::time::{Duration, Instant};

#[test]
fn remembered_password_survives_transient_failures() {
    assert!(!requires_new_token(UNAVAILABLE));
    assert!(!requires_new_token("Unable to reach the MusicFS server."));
    assert!(requires_new_token(
        "MusicFS authentication required (HTTP 401)."
    ));
    assert!(requires_new_token(MISSING));
    assert!(requires_new_token(INVALID_RECORD));
}

// 此测试只使用临时配置、随机项及测试专用的系统凭据库命名空间。
#[test]
#[ignore]
fn isolated_remember_password_and_stay_signed_in() {
    let endpoint = std::env::var("MUSICFS_TEST_ENDPOINT").unwrap();
    assert!(endpoint.starts_with("http://127.0.0.1:"));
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
            if !state.busy && state.cleanup.is_none() {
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
    assert!(state.prefs.password_only);
    let before = std::fs::read_to_string(&file).unwrap();
    assert!(!before.contains(token.as_str()));
    let session = &state.connection.as_ref().unwrap().server;
    for wrong_server in [true, false] {
        let mut info = session.info.clone();
        if wrong_server {
            info.instance_id = "different-test-instance".into();
        } else {
            info.user_name = "different-test-user".into();
        }
        let temp_slot = Uuid::new_v4().to_string();
        let _guard = NewLogin(Some(temp_slot.clone()));
        save(&temp_slot, binding(&info, &token).unwrap().as_bytes()).unwrap();
        let error = rt
            .block_on(restore(temp_slot, endpoint.clone()))
            .err()
            .expect("Mismatched saved login was accepted");
        assert!(requires_new_token(&error));
        assert!(error.contains(if wrong_server {
            "server identity has changed"
        } else {
            "account has changed"
        }));
    }
    assert!(rt
        .block_on(restore(id.clone(), "https://other.invalid".into()))
        .is_err());
    state.shutdown();
    let mut prompted = DesktopState::at_settings(rt.handle().clone(), Some(file.clone()));
    wait(&mut prompted);
    assert!(prompted.connection.is_none() && prompted.prefs.password_only);
    prompted.connect_saved(endpoint.clone(), true, &ctx);
    wait(&mut prompted);
    assert!(prompted.connection.is_some() && !prompted.prefs.password_only);
    assert_eq!(prompted.prefs.saved_login.as_deref(), Some(id.as_str()));
    prompted.shutdown();
    let mut restored = DesktopState::at_settings(rt.handle().clone(), Some(file.clone()));
    wait(&mut restored);
    let session = &restored
        .connection
        .as_ref()
        .expect("Saved login did not resume")
        .server;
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
    restored.forget();
    wait(&mut restored);
    assert!(restored.connection.is_none() && restored.prefs.saved_login.is_none());
    assert!(matches!(
        entry(&id, 0).unwrap().get_secret(),
        Err(Error::NoEntry)
    ));
    assert!(!std::fs::read_to_string(file).unwrap().contains(&id));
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
    assert!(read(&slot).unwrap().as_slice() == secret.as_bytes());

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
