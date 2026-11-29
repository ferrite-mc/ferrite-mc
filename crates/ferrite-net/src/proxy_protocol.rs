//! [PATCH NOTE: HAPROXY-PROXY-PROTOCOL]
//! Runtime parser for HAProxy PROXY Protocol v1 (text) and v2 (binary) headers so servers
//! behind TCPShield, Cloudflare Spectrum, or HAProxy recover the real client `SocketAddr`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

const V2_SIG: [u8; 12] = [
    0x0D, 0x0A, 0x0D, 0x0A, 0x00, 0x0D, 0x0A, 0x51, 0x55, 0x49, 0x54, 0x0A,
];

/// Reads a PROXY Protocol v1 or v2 header from `stream` and returns the real client address,
/// or falls back to `fallback_peer` for `LOCAL` / `UNKNOWN` health-check connections.
pub async fn read_proxy_header(
    stream: &mut TcpStream,
    fallback_peer: SocketAddr,
) -> std::io::Result<SocketAddr> {
    let mut head = [0u8; 16];
    stream.read_exact(&mut head[..6]).await?;

    if &head[..6] == b"PROXY " {
        // PROXY v1 text line terminated by \r\n (max 107 bytes total).
        let mut line = Vec::with_capacity(108);
        line.extend_from_slice(&head[..6]);
        while line.len() < 108 {
            let mut b = [0u8; 1];
            stream.read_exact(&mut b).await?;
            line.push(b[0]);
            if line.ends_with(b"\r\n") {
                break;
            }
        }
        let text = std::str::from_utf8(&line)
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid PROXY v1 UTF-8")
            })?
            .trim_end_matches("\r\n");
        let parts: Vec<&str> = text.split(' ').collect();
        if parts.len() >= 6
            && (parts[1] == "TCP4" || parts[1] == "TCP6")
            && let (Ok(ip), Ok(port)) = (parts[2].parse::<IpAddr>(), parts[4].parse::<u16>())
        {
            return Ok(SocketAddr::new(ip, port));
        }
        return Ok(fallback_peer);
    }

    // Read remaining 10 bytes of 16-byte PROXY v2 fixed header.
    stream.read_exact(&mut head[6..16]).await?;
    if head[..12] != V2_SIG {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "expected HAProxy PROXY protocol v1/v2 header",
        ));
    }
    let ver_cmd = head[12];
    if (ver_cmd >> 4) != 2 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "unsupported PROXY v2 version",
        ));
    }
    let fam_proto = head[13];
    let addr_len = u16::from_be_bytes([head[14], head[15]]) as usize;
    let mut addr_buf = vec![0u8; addr_len];
    if addr_len > 0 {
        stream.read_exact(&mut addr_buf).await?;
    }
    // Command 0 = LOCAL (health check), Command 1 = PROXY
    if (ver_cmd & 0x0F) == 0 {
        return Ok(fallback_peer);
    }
    match fam_proto >> 4 {
        1 if addr_buf.len() >= 12 => {
            let ip = Ipv4Addr::new(addr_buf[0], addr_buf[1], addr_buf[2], addr_buf[3]);
            let port = u16::from_be_bytes([addr_buf[8], addr_buf[9]]);
            Ok(SocketAddr::new(IpAddr::V4(ip), port))
        }
        2 if addr_buf.len() >= 36 => {
            let octets: [u8; 16] = addr_buf[0..16].try_into().unwrap();
            let ip = Ipv6Addr::from(octets);
            let port = u16::from_be_bytes([addr_buf[32], addr_buf[33]]);
            Ok(SocketAddr::new(IpAddr::V6(ip), port))
        }
        _ => Ok(fallback_peer),
    }
}
