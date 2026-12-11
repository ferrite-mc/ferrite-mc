//! [PATCH NOTE: SOURCE-RCON-AND-QUERY]
//! RFC-compliant Source RCON TCP server (default port 25575) for remote panel/CLI management
//! (e.g., Pterodactyl, mcrcon) plus basic GameSpy4 UDP Query responder.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

const PACKET_RESPONSE_VALUE: i32 = 0;
const PACKET_EXEC_COMMAND: i32 = 2;
const PACKET_AUTH_RESPONSE: i32 = 2;
const PACKET_AUTH: i32 = 3;
const MAX_RCON_PACKET_LEN: usize = 16 * 1024;
/// Largest body vanilla puts in one RCON response packet.
const MAX_RESPONSE_BODY: usize = 4096;
const MAX_RCON_CONNECTIONS: usize = 16;
const RCON_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const RCON_AUTH_FAIL_BACKOFF: Duration = Duration::from_millis(250);

/// Configuration for the Source RCON listener.
#[derive(Debug, Clone)]
pub struct RconConfig {
    pub bind_address: String,
    pub password: String,
}

/// Callback executing a console command string and returning its plain-text output.
pub type RconCommandHandler = Arc<dyn Fn(String) -> String + Send + Sync>;

/// Spawns a Source RCON TCP server until the returned handle is aborted.
pub async fn spawn_rcon_server(
    config: RconConfig,
    handler: RconCommandHandler,
) -> std::io::Result<tokio::task::JoinHandle<()>> {
    let listener = TcpListener::bind(&config.bind_address).await?;
    let password = Arc::new(config.password);
    let permits = Arc::new(Semaphore::new(MAX_RCON_CONNECTIONS));
    tracing::info!(address = %listener.local_addr()?, "Source RCON listener started");
    Ok(tokio::spawn(async move {
        loop {
            let Ok((stream, peer)) = listener.accept().await else {
                continue;
            };
            let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
                tracing::warn!(%peer, "RCON connection rejected: max concurrent limit reached");
                drop(stream);
                continue;
            };
            let pass = Arc::clone(&password);
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                let _permit = permit;
                if let Err(err) = handle_client(stream, &pass, h).await {
                    tracing::debug!(%peer, %err, "RCON client disconnected");
                }
            });
        }
    }))
}

async fn read_packet(stream: &mut TcpStream) -> std::io::Result<(i32, i32, String)> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = i32::from_le_bytes(len_buf);
    if len < 10 || (len as usize) > MAX_RCON_PACKET_LEN {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid RCON packet length",
        ));
    }
    let mut payload = vec![0u8; len as usize];
    stream.read_exact(&mut payload).await?;
    let req_id = i32::from_le_bytes(payload[0..4].try_into().unwrap());
    let kind = i32::from_le_bytes(payload[4..8].try_into().unwrap());
    let body_end = payload.len().saturating_sub(2);
    let body = String::from_utf8_lossy(&payload[8..body_end]).into_owned();
    Ok((req_id, kind, body))
}

async fn write_packet(
    stream: &mut TcpStream,
    req_id: i32,
    kind: i32,
    body: &str,
) -> std::io::Result<()> {
    let body_bytes = body.as_bytes();
    let len = (4 + 4 + body_bytes.len() + 2) as i32;
    let mut buf = Vec::with_capacity(len as usize + 4);
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&req_id.to_le_bytes());
    buf.extend_from_slice(&kind.to_le_bytes());
    buf.extend_from_slice(body_bytes);
    buf.extend_from_slice(&[0u8, 0u8]);
    stream.write_all(&buf).await
}

/// Splits a reply into bodies of at most [`MAX_RESPONSE_BODY`] bytes without cutting a UTF-8
/// character (vanilla `RconClient.sendCmdResponse` sends long replies as several packets). An
/// empty reply is still one empty packet.
pub(crate) fn split_response(reply: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = reply;
    while rest.len() > MAX_RESPONSE_BODY {
        let mut at = MAX_RESPONSE_BODY;
        while !rest.is_char_boundary(at) {
            at -= 1;
        }
        let (head, tail) = rest.split_at(at);
        parts.push(head);
        rest = tail;
    }
    parts.push(rest);
    parts
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn handle_client(
    mut stream: TcpStream,
    password: &str,
    handler: RconCommandHandler,
) -> std::io::Result<()> {
    let mut authed = false;
    loop {
        let (req_id, kind, body) =
            tokio::time::timeout(RCON_IDLE_TIMEOUT, read_packet(&mut stream))
                .await
                .map_err(|_| {
                    std::io::Error::new(std::io::ErrorKind::TimedOut, "RCON idle timeout")
                })??;
        match kind {
            PACKET_AUTH => {
                if !password.is_empty() && constant_time_eq(body.as_bytes(), password.as_bytes()) {
                    authed = true;
                    write_packet(&mut stream, req_id, PACKET_AUTH_RESPONSE, "").await?;
                } else {
                    tokio::time::sleep(RCON_AUTH_FAIL_BACKOFF).await;
                    write_packet(&mut stream, -1, PACKET_AUTH_RESPONSE, "").await?;
                    return Ok(());
                }
            }
            PACKET_EXEC_COMMAND => {
                if !authed {
                    write_packet(&mut stream, -1, PACKET_AUTH_RESPONSE, "").await?;
                    return Ok(());
                }
                let h = Arc::clone(&handler);
                let reply = tokio::task::spawn_blocking(move || h(body))
                    .await
                    .unwrap_or_else(|e| format!("RCON handler error: {e}"));
                for part in split_response(&reply) {
                    write_packet(&mut stream, req_id, PACKET_RESPONSE_VALUE, part).await?;
                }
            }
            _ => {
                write_packet(&mut stream, req_id, PACKET_RESPONSE_VALUE, "").await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_replies_split_at_4096_bytes_on_char_boundaries() {
        assert_eq!(split_response(""), vec![""]);
        assert_eq!(split_response("short"), vec!["short"]);
        let exact = "a".repeat(MAX_RESPONSE_BODY);
        assert_eq!(split_response(&exact), vec![exact.as_str()]);
        let long = format!("{}{}", "a".repeat(MAX_RESPONSE_BODY - 1), "\u{ac00}bc");
        let parts = split_response(&long);
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|part| part.len() <= MAX_RESPONSE_BODY));
        assert_eq!(parts.concat(), long);
    }
}
