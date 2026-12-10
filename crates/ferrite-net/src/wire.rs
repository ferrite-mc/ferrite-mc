use crate::cfb8::Cfb8;
use std::{
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{
    TcpStream,
    tcp::{OwnedReadHalf, OwnedWriteHalf},
};

pub struct Wire {
    stream: TcpStream,
    read: Option<Box<Cfb8>>,
    write: Option<Box<Cfb8>>,
    /// Ciphertext for the packet currently being written. `poll_write` only
    /// hands us an immutable slice, so the buffer is encrypted in place here
    /// and handed to the socket in one call. Reused between writes.
    scratch: Vec<u8>,
}
impl Wire {
    pub fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            read: None,
            write: None,
            scratch: Vec::new(),
        }
    }
    pub fn enable_encryption(&mut self, key: &[u8; 16]) {
        self.read = Some(Box::new(Cfb8::new(key)));
        self.write = Some(Box::new(Cfb8::new(key)));
    }
    /// Split into independent read and write halves. Each direction keeps its own CFB8 state,
    /// exactly as the single-stream implementation did.
    pub fn into_split(self) -> (WireReader, WireWriter) {
        let (read, write) = self.stream.into_split();
        (
            WireReader {
                stream: read,
                cipher: self.read,
            },
            WireWriter {
                stream: write,
                cipher: self.write,
            },
        )
    }
}
/// Read half of a [`Wire`]. Decryption stays inside `poll_read`, so the reader never has to
/// buffer or copy a whole frame just to decrypt it.
pub struct WireReader {
    stream: OwnedReadHalf,
    cipher: Option<Box<Cfb8>>,
}
/// Write half of a [`Wire`]. Encryption is applied once, in place, to a whole batch of frames
/// immediately before it is handed to the socket.
pub struct WireWriter {
    stream: OwnedWriteHalf,
    cipher: Option<Box<Cfb8>>,
}
/// The write half used by the connection writer. `write_loop` is generic over this trait so
/// tests can stall a batch write and exercise queue overflow without real socket buffers.
pub(crate) trait BatchWriter {
    fn write_batch<'a>(
        &'a mut self,
        batch: &'a mut [u8],
    ) -> impl std::future::Future<Output = std::io::Result<()>> + 'a;

    fn write_raw_batch<'a>(
        &'a mut self,
        batch: &'a [u8],
    ) -> impl std::future::Future<Output = std::io::Result<()>> + 'a {
        async move {
            let mut copy = batch.to_vec();
            self.write_batch(&mut copy).await
        }
    }

    /// Writes pre-framed slices of an unencrypted connection; the default copies them into one
    /// buffer, [`WireWriter`] sends them with a vectored write instead.
    fn write_vectored_slices<'a>(
        &'a mut self,
        slices: &'a [&'a [u8]],
    ) -> impl std::future::Future<Output = std::io::Result<()>> + 'a {
        async move {
            let total: usize = slices.iter().map(|s| s.len()).sum();
            let mut copy = Vec::with_capacity(total);
            for s in slices {
                copy.extend_from_slice(s);
            }
            self.write_batch(&mut copy).await
        }
    }

    /// Attempts a non-blocking vectored write of `slices`.
    /// Returns `Ok(None)` when all slices are written, or `Ok(Some((index, offset)))`
    /// where the socket would block.
    fn try_write_vectored_slices(
        &mut self,
        _slices: &[&[u8]],
    ) -> std::io::Result<Option<(usize, usize)>> {
        Ok(Some((0, 0)))
    }

    /// Attempts a non-blocking write of pre-encrypted/plaintext `batch`,
    /// returning the number of leading bytes written.
    fn try_write_raw_batch(&mut self, _batch: &[u8]) -> std::io::Result<usize> {
        Ok(0)
    }

    fn has_cipher(&self) -> bool {
        false
    }

    fn take_cipher(&mut self) -> Option<Box<Cfb8>> {
        None
    }

    fn restore_cipher(&mut self, _cipher: Option<Box<Cfb8>>) {}

    async fn shutdown_write(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl BatchWriter for WireWriter {
    fn write_batch<'a>(
        &'a mut self,
        batch: &'a mut [u8],
    ) -> impl std::future::Future<Output = std::io::Result<()>> + 'a {
        WireWriter::write_batch(self, batch)
    }

    fn write_raw_batch<'a>(
        &'a mut self,
        batch: &'a [u8],
    ) -> impl std::future::Future<Output = std::io::Result<()>> + 'a {
        WireWriter::write_raw_batch(self, batch)
    }

    fn write_vectored_slices<'a>(
        &'a mut self,
        slices: &'a [&'a [u8]],
    ) -> impl std::future::Future<Output = std::io::Result<()>> + 'a {
        WireWriter::write_vectored_slices(self, slices)
    }

    fn try_write_vectored_slices(
        &mut self,
        slices: &[&[u8]],
    ) -> std::io::Result<Option<(usize, usize)>> {
        WireWriter::try_write_vectored_slices(self, slices)
    }

    fn try_write_raw_batch(&mut self, batch: &[u8]) -> std::io::Result<usize> {
        WireWriter::try_write_raw_batch(self, batch)
    }

    fn has_cipher(&self) -> bool {
        self.cipher.is_some()
    }

    fn take_cipher(&mut self) -> Option<Box<Cfb8>> {
        self.cipher.take()
    }

    fn restore_cipher(&mut self, cipher: Option<Box<Cfb8>>) {
        self.cipher = cipher;
    }

    async fn shutdown_write(&mut self) -> std::io::Result<()> {
        self.stream.shutdown().await
    }
}
impl WireWriter {
    /// Writes pre-framed slices straight to the socket with `write_vectored` (`writev`), without
    /// copying them into a scratch buffer. Only valid while the connection is not encrypted.
    pub async fn write_vectored_slices(&mut self, slices: &[&[u8]]) -> std::io::Result<()> {
        debug_assert!(self.cipher.is_none());
        let mut index = 0usize;
        let mut offset = 0usize;
        while index < slices.len() {
            let mut io_slices = [std::io::IoSlice::new(&[]); 64];
            let mut count = 0usize;
            while index + count < slices.len() && count < io_slices.len() {
                let slice = if count == 0 {
                    &slices[index][offset..]
                } else {
                    slices[index + count]
                };
                io_slices[count] = std::io::IoSlice::new(slice);
                count += 1;
            }
            let written = self.stream.write_vectored(&io_slices[..count]).await?;
            if written == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "write_vectored wrote 0 bytes",
                ));
            }
            let mut remaining = written;
            while remaining > 0 && index < slices.len() {
                let available = slices[index].len() - offset;
                if remaining >= available {
                    remaining -= available;
                    index += 1;
                    offset = 0;
                } else {
                    offset += remaining;
                    remaining = 0;
                }
            }
        }
        Ok(())
    }

    /// Encrypt `batch` in place (single CFB8 pass) and write it as one unit.
    pub async fn write_batch(&mut self, batch: &mut [u8]) -> std::io::Result<()> {
        if let Some(cipher) = &mut self.cipher {
            cipher.encrypt(batch);
        }
        self.write_raw_batch(batch).await
    }

    /// Non-blocking vectored write fast-path for unencrypted pre-framed slices.
    pub fn try_write_vectored_slices(
        &mut self,
        slices: &[&[u8]],
    ) -> std::io::Result<Option<(usize, usize)>> {
        debug_assert!(self.cipher.is_none());
        let mut index = 0usize;
        let mut offset = 0usize;
        while index < slices.len() {
            let mut io_slices = [std::io::IoSlice::new(&[]); 64];
            let mut count = 0usize;
            while index + count < slices.len() && count < io_slices.len() {
                let slice = if count == 0 {
                    &slices[index][offset..]
                } else {
                    slices[index + count]
                };
                io_slices[count] = std::io::IoSlice::new(slice);
                count += 1;
            }
            match self.stream.try_write_vectored(&io_slices[..count]) {
                Ok(0) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::WriteZero,
                        "try_write_vectored wrote 0 bytes",
                    ));
                }
                Ok(written) => {
                    let mut remaining = written;
                    while remaining > 0 && index < slices.len() {
                        let available = slices[index].len() - offset;
                        if remaining >= available {
                            remaining -= available;
                            index += 1;
                            offset = 0;
                        } else {
                            offset += remaining;
                            remaining = 0;
                        }
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    return Ok(Some((index, offset)));
                }
                Err(err) => return Err(err),
            }
        }
        Ok(None)
    }

    /// Non-blocking write fast-path for an already-encrypted (or plaintext) batch.
    pub fn try_write_raw_batch(&mut self, batch: &[u8]) -> std::io::Result<usize> {
        if batch.is_empty() {
            return Ok(0);
        }
        match self.stream.try_write(batch) {
            Ok(0) => Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "try_write wrote 0 bytes",
            )),
            Ok(n) => Ok(n),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => Ok(0),
            Err(err) => Err(err),
        }
    }

    /// Write an already-encrypted (or plaintext) batch to the socket.
    pub async fn write_raw_batch(&mut self, batch: &[u8]) -> std::io::Result<()> {
        self.stream.write_all(batch).await
    }
}
impl AsyncRead for WireReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        match Pin::new(&mut self.stream).poll_read(cx, buf) {
            Poll::Ready(Ok(())) => {
                if let Some(cipher) = &mut self.cipher {
                    cipher.decrypt(&mut buf.filled_mut()[before..]);
                }
                Poll::Ready(Ok(()))
            }
            v => v,
        }
    }
}
impl AsyncRead for Wire {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        match Pin::new(&mut self.stream).poll_read(cx, buf) {
            Poll::Ready(Ok(())) => {
                if let Some(cipher) = &mut self.read {
                    cipher.decrypt(&mut buf.filled_mut()[before..]);
                }
                Poll::Ready(Ok(()))
            }
            v => v,
        }
    }
}
impl AsyncWrite for Wire {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.as_mut().get_mut();
        if this.write.is_none() {
            return Pin::new(&mut this.stream).poll_write(cx, data);
        }
        // Re-check instead of `unwrap`: the field can only be set while the connection is
        // writing, but a panic here would take the whole connection task down with it.
        let Some(cipher) = this.write.as_mut() else {
            return Poll::Ready(Err(std::io::Error::other("write cipher vanished")));
        };
        // CFB8 has no rewind, so keep the state around until we know how many
        // bytes the socket took: a short write has to be replayed from here.
        let saved = cipher.state();
        let mut scratch = std::mem::take(&mut this.scratch);
        scratch.clear();
        scratch.extend_from_slice(data);
        cipher.encrypt(&mut scratch);
        let result = Pin::new(&mut this.stream).poll_write(cx, &scratch);
        match result {
            // Common case: the whole packet went out after a single pass over
            // the data (the old path encrypted it twice).
            Poll::Ready(Ok(written)) if written == data.len() => {
                this.scratch = scratch;
                Poll::Ready(Ok(written))
            }
            Poll::Ready(Ok(written)) => {
                // Short write: rewind and advance by exactly the bytes the
                // socket accepted, reusing `scratch` to avoid a heap allocation.
                cipher.restore(saved);
                scratch.truncate(written);
                scratch.copy_from_slice(&data[..written]);
                cipher.encrypt(&mut scratch);
                this.scratch = scratch;
                Poll::Ready(Ok(written))
            }
            Poll::Ready(Err(error)) => {
                cipher.restore(saved);
                this.scratch = scratch;
                Poll::Ready(Err(error))
            }
            Poll::Pending => {
                // Nothing was written, so nothing may be consumed.
                cipher.restore(saved);
                this.scratch = scratch;
                Poll::Pending
            }
        }
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfb8::Cfb8;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn test_key() -> [u8; 16] {
        std::array::from_fn(|_| rand::random())
    }

    /// Frames queued behind the socket are encrypted as one batch by the writer half.
    #[tokio::test]
    async fn split_halves_encrypt_and_decrypt_a_batch() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let client = TcpStream::connect(address).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        let key = test_key();
        let mut client = Wire::new(client);
        client.enable_encryption(&key);
        let (mut client_read, mut client_write) = client.into_split();
        let mut server = Wire::new(server);
        server.enable_encryption(&key);
        let (mut server_read, mut server_write) = server.into_split();
        let plain = b"two frames in one write\x00\x01\x02".to_vec();
        let mut batch = plain.clone();
        client_write.write_batch(&mut batch).await.unwrap();
        assert_ne!(batch, plain, "bytes must be encrypted on the wire");
        let mut buffer = vec![0u8; plain.len()];
        client_read_bypass(&mut server_read, &mut buffer).await;
        assert_eq!(buffer, plain);
        let mut reply = b"pong".to_vec();
        server_write.write_batch(&mut reply).await.unwrap();
        let mut buffer = [0u8; 4];
        client_read_bypass(&mut client_read, &mut buffer).await;
        assert_eq!(&buffer, b"pong");
    }

    async fn client_read_bypass<R: AsyncRead + Unpin>(reader: &mut R, buffer: &mut [u8]) {
        reader.read_exact(buffer).await.unwrap();
    }

    /// A 3 MiB payload forces the socket buffers full, so the writer goes
    /// through `Pending` and short writes instead of the happy path only.
    #[tokio::test]
    async fn encrypted_stream_roundtrips_under_backpressure() {
        tokio::time::timeout(std::time::Duration::from_secs(60), async {
            let key = test_key();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let plaintext: Vec<u8> = (0..3 * 1024 * 1024).map(|i| (i * 7 + 3) as u8).collect();
            let expected = plaintext.clone();

            let writer = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut wire = Wire::new(stream);
                wire.enable_encryption(&key);
                for chunk in plaintext.chunks(65_521) {
                    wire.write_all(chunk).await.unwrap();
                }
                wire.flush().await.unwrap();
            });

            let mut reader = tokio::net::TcpStream::connect(address).await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            let mut cipher = Cfb8::new(&key);
            let mut received = Vec::with_capacity(expected.len());
            let mut buffer = vec![0u8; 8192];
            while received.len() < expected.len() {
                let read = reader.read(&mut buffer).await.unwrap();
                assert_ne!(read, 0, "connection closed early");
                cipher.decrypt(&mut buffer[..read]);
                received.extend_from_slice(&buffer[..read]);
            }
            writer.await.unwrap();
            assert_eq!(received, expected);
        })
        .await
        .expect("encrypted transfer timed out");
    }

    /// More frames than one `writev` call carries (and large ones that are written partially)
    /// arrive in order and unmodified.
    #[tokio::test]
    async fn vectored_write_sends_every_slice_in_order() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut client = TcpStream::connect(address).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        let (_, mut writer) = Wire::new(server).into_split();
        let frames: Vec<Vec<u8>> = (0..150usize)
            .map(|i| vec![i as u8; if i % 10 == 0 { 70_000 } else { 13 + i }])
            .collect();
        let expected: Vec<u8> = frames.iter().flatten().copied().collect();
        let reader = tokio::spawn(async move {
            let mut got = vec![0u8; expected.len()];
            client.read_exact(&mut got).await.unwrap();
            (got, expected)
        });
        let slices: Vec<&[u8]> = frames.iter().map(Vec::as_slice).collect();
        writer.write_vectored_slices(&slices).await.unwrap();
        let (got, expected) = tokio::time::timeout(std::time::Duration::from_secs(5), reader)
            .await
            .expect("vectored transfer timed out")
            .unwrap();
        assert!(
            got == expected,
            "vectored write reordered or corrupted bytes"
        );
    }
}
