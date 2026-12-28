use musicfs_server_adapter::{ServerSession, StreamLease};
use std::{future::Future, time::Duration};
use tokio::{runtime::Handle, task::JoinHandle};

const INTERVAL: Duration = Duration::from_secs(10 * 60);
const RETRY: Duration = Duration::from_secs(60);

// 续期绑定播放会话，暂停或定位不更换任务。释放会话时取消等待或仍在进行的请求。
pub(super) struct Renewal(JoinHandle<()>);

impl Drop for Renewal {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) fn start(runtime: &Handle, server: ServerSession, lease: StreamLease) -> Renewal {
    Renewal(runtime.spawn(async move {
        renew(|| server.keepalive_playback(&lease)).await;
    }))
}

async fn renew<F: Future<Output = Result<(), String>>>(mut request: impl FnMut() -> F) {
    let mut delay = INTERVAL;
    loop {
        tokio::time::sleep(delay).await;
        // 上次请求结束后才安排下一次，唤醒后不会集中补发休眠期间的续期。
        delay = match request().await {
            Ok(()) => INTERVAL,
            Err(error) => {
                log::warn!("Could not renew playback session: {error}");
                RETRY
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::{task::yield_now, time::advance};

    async fn tick(seconds: u64) {
        advance(Duration::from_secs(seconds)).await;
        yield_now().await;
    }

    #[tokio::test(start_paused = true)]
    async fn playback_keepalive_retries_and_stops_with_the_session() {
        let count = Arc::new(AtomicUsize::new(0));
        let calls = count.clone();
        let renewal = Renewal(tokio::spawn(renew(move || {
            let n = calls.fetch_add(1, Ordering::SeqCst);
            std::future::ready(if n == 1 {
                Err("Interrupted".into())
            } else {
                Ok(())
            })
        })));
        yield_now().await;
        for (seconds, expected) in [
            (599, 0),
            (1, 1),
            (600, 2),
            (59, 2),
            (1, 3),
            (599, 3),
            (1, 4),
            (3600, 5),
        ] {
            tick(seconds).await;
            assert_eq!(count.load(Ordering::SeqCst), expected);
        }
        drop(renewal);
        tick(3600).await;
        assert_eq!(count.load(Ordering::SeqCst), 5);
    }

    #[tokio::test(start_paused = true)]
    async fn playback_keepalive_cancels_an_in_flight_request_without_a_second_timer() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let renewal = Renewal(tokio::spawn(renew(move || {
            tx.send(()).unwrap();
            std::future::pending()
        })));
        yield_now().await;
        tick(600).await;
        rx.try_recv().unwrap();
        tick(3600).await;
        assert!(rx.is_empty());
        drop(renewal);
        yield_now().await;
        assert!(rx.is_closed());
    }
}
