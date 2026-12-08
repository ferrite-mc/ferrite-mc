//! Measures sequential server-list pings (one connection at a time) against `serve`:
//! TCP connect, handshake + `status_request`, read `status_response`, `ping_request`,
//! read `pong_response`, close. This mirrors the `c=1` SLP benchmark.

// Match the real server (`main.rs` uses mimalloc) so the in-process listener is measured with
// the same allocator that ships.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use ferrite_net::{ServerConfig, serve};
use ferrite_protocol::{
    Decode, FrameDecoder, FrameEncoder, Packet, VarInt, encode_packet,
    packets::{
        handshake::{Intent, Intention},
        status::{PingRequest, PongResponse, StatusRequest, StatusResponse},
    },
};
use std::time::{Duration, Instant};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn read_frame(stream: &mut TcpStream, decoder: &mut FrameDecoder) -> Vec<u8> {
    loop {
        if let Some(frame) = decoder.next_frame().unwrap() {
            return frame;
        }
        let mut buffer = [0u8; 4096];
        let read = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buffer))
            .await
            .expect("timed out waiting for a status packet")
            .unwrap();
        assert_ne!(read, 0, "server closed the connection");
        decoder.feed(&buffer[..read]);
    }
}

async fn ping(addr: std::net::SocketAddr) {
    let pipeline = std::env::var("SLP_PIPELINE").as_deref() == Ok("1");
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.set_nodelay(true).unwrap();
    let encoder = FrameEncoder::default();
    let mut decoder = FrameDecoder::default();
    let mut wire = Vec::with_capacity(256);
    for body in [
        {
            let mut body = Vec::new();
            encode_packet(
                &Intention {
                    protocol_version: ferrite_protocol::PROTOCOL_VERSION,
                    server_address: "localhost".into(),
                    server_port: addr.port(),
                    intent: Intent::Status,
                },
                &mut body,
            );
            body
        },
        {
            let mut body = Vec::new();
            encode_packet(&StatusRequest, &mut body);
            body
        },
    ] {
        encoder.encode(&body, &mut wire);
    }
    if pipeline {
        let mut body = Vec::new();
        encode_packet(
            &PingRequest {
                payload: 0x1122_3344_5566_7788,
            },
            &mut body,
        );
        encoder.encode(&body, &mut wire);
    }
    stream.write_all(&wire).await.unwrap();

    let frame = read_frame(&mut stream, &mut decoder).await;
    let mut body = frame.as_slice();
    assert_eq!(VarInt::decode(&mut body).unwrap().0, StatusResponse::ID);
    StatusResponse::decode(&mut body).unwrap();

    if !pipeline {
        let mut body = Vec::new();
        encode_packet(
            &PingRequest {
                payload: 0x1122_3344_5566_7788,
            },
            &mut body,
        );
        let mut wire = Vec::new();
        encoder.encode(&body, &mut wire);
        stream.write_all(&wire).await.unwrap();
    }
    let frame = read_frame(&mut stream, &mut decoder).await;
    let mut body = frame.as_slice();
    assert_eq!(VarInt::decode(&mut body).unwrap().0, PongResponse::ID);
    assert_eq!(
        PongResponse::decode(&mut body).unwrap().payload,
        0x1122_3344_5566_7788
    );
}

#[tokio::main]
async fn main() {
    let n = std::env::args()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(2_000);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(serve(
        listener,
        ServerConfig {
            online_mode: false,
            max_connections: None,
            connection_rate_limit: None,
            limit_loopback_connections: true,
            ..Default::default()
        },
    ));
    ping(addr).await;
    let started = Instant::now();
    for _ in 0..n {
        ping(addr).await;
    }
    let elapsed = started.elapsed().as_secs_f64();
    println!(
        "SLP c=1: n={n}, elapsed={elapsed:.3} s, throughput={:.1}/s, mean={:.1} us",
        n as f64 / elapsed,
        elapsed * 1_000_000.0 / n as f64
    );
    server.abort();
}
