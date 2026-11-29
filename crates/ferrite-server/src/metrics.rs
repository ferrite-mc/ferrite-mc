//! Live TPS/MSPT numbers for the dashboard and an optional Prometheus `/metrics` endpoint.
//!
//! The running world publishes its [`Profiler`](crate::game::profile::Profiler) here; readers
//! never touch the game loop.

use crate::game::profile::Profiler;
use std::sync::{Arc, Mutex, Weak};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

static CURRENT: Mutex<Option<Weak<Profiler>>> = Mutex::new(None);

/// Makes `profiler` the source of the published metrics (the latest world wins).
pub fn publish(profiler: &Arc<Profiler>) {
    if let Ok(mut current) = CURRENT.lock() {
        *current = Some(Arc::downgrade(profiler));
    }
}

fn current() -> Option<Arc<Profiler>> {
    CURRENT.lock().ok()?.as_ref()?.upgrade()
}

/// `(tps over 5s, mean mspt over 10s)` of the running world, for the dashboard chip.
pub fn snapshot() -> Option<(f64, f64)> {
    let profiler = current()?;
    let monitor = profiler.monitor();
    Some((monitor.tps().last_5s, monitor.mspt().last_10s.avg))
}

/// The Prometheus text of the running world, or `None` when no world is up.
pub fn render() -> Option<String> {
    Some(ferrite_profiler::prometheus::render_metrics(
        current()?.monitor(),
    ))
}

/// The HTTP response for a raw request head: `/metrics` serves the gauges, other paths 404.
fn respond(request: &str) -> String {
    let mut parts = request.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let path = path.split('?').next().unwrap_or("");
    let (status, body) = if method != "GET" {
        ("405 Method Not Allowed", String::new())
    } else if path != "/metrics" {
        ("404 Not Found", String::new())
    } else if let Some(text) = render() {
        ("200 OK", text)
    } else {
        ("503 Service Unavailable", String::new())
    };
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; version=0.0.4; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Serves `/metrics` on `listener` until the returned task is aborted.
pub fn serve(listener: TcpListener) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                continue;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let read =
                    tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut buf))
                        .await;
                let Ok(Ok(n)) = read else {
                    return;
                };
                let head = String::from_utf8_lossy(&buf[..n]);
                let _ = stream.write_all(respond(&head).as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_get_metrics_is_served() {
        assert!(respond("POST /metrics HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 405"));
        assert!(respond("GET /other HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
    }

    #[tokio::test]
    async fn metrics_endpoint_serves_the_published_gauges_over_tcp() {
        let profiler = Arc::new(Profiler::new());
        publish(&profiler);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = serve(listener);
        let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
        client
            .write_all(b"GET /metrics HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .unwrap();
        let mut out = String::new();
        client.read_to_string(&mut out).await.unwrap();
        task.abort();
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(out.contains("ferrite_tps{window=\"1m\"}"), "{out}");
        assert!(snapshot().is_some());
    }
}
