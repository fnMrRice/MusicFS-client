use super::{auto_scan, submit};
use crate::ui::http_fixture;
use musicfs_server_adapter::ServerSession;
use serde_json::json;
use std::sync::{Arc, Mutex};

const PROVIDERS: &str = "GET /api/v1/provider-instances";
const SCAN: &str = "POST /api/v1/provider-instances/custom/scan-jobs";

async fn fixture() -> (ServerSession, Arc<Mutex<Vec<String>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    let session = http_fixture::session_with_response(move |method, url| {
        let mut log = log.lock().unwrap();
        log.push(format!("{method} {}", url.path()));
        let (status, body) = match log.last().unwrap().as_str() {
            PROVIDERS => {
                // 同一实例第一次保存时仅能读取目录，第二次保存后增加扫描能力。
                let can_scan = log.iter().filter(|r| r.as_str() == PROVIDERS).count() > 1;
                let capabilities = if can_scan {
                    vec!["library.scan"]
                } else {
                    vec![]
                };
                (
                    "200 OK",
                    json!({"items":[
                        {"id":"offline","availability":"offline","capabilities":["library.scan"],
                         "configuration":{"schemaRevision":"r1"},"roots":[{"id":"root"}]},
                        {"id":"custom","availability":"online","capabilities":capabilities,
                         "configuration":{"schemaRevision":"r2"},"roots":[{"id":"root"}]}
                    ]}),
                )
            }
            SCAN => ("202 Accepted", json!({"jobId":"job-1"})),
            _ => ("404 Not Found", json!({})),
        };
        (status, "application/json", body.to_string().into_bytes())
    })
    .await;
    (session, requests)
}

#[tokio::test]
async fn auto_scan_rechecks_capabilities_after_each_save() {
    let (session, requests) = fixture().await;
    assert_eq!(
        auto_scan(&session, "custom", "save-one").await.unwrap(),
        None
    );
    assert_eq!(requests.lock().unwrap().as_slice(), [PROVIDERS]);
    let job = auto_scan(&session, "custom", "save-two").await.unwrap();
    assert_eq!(job.as_deref(), Some("job-1"));
    assert_eq!(
        requests.lock().unwrap().as_slice(),
        [PROVIDERS, PROVIDERS, SCAN]
    );
}

#[tokio::test]
async fn explicit_refresh_without_scan_and_offline_auto_scan_report_errors() {
    let (session, requests) = fixture().await;
    assert!(submit(&session, "custom", Some("root"), "refresh-root")
        .await
        .is_err());
    assert!(auto_scan(&session, "offline", "save-offline")
        .await
        .is_err());
    assert_eq!(requests.lock().unwrap().as_slice(), [PROVIDERS, PROVIDERS]);
}
