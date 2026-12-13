use std::net::SocketAddr;
use std::sync::Arc;
use syncro_crypto::{ChannelTag, SessionCipher};
use syncro_protocol::{FRAME_HEADER_LEN, FrameHeader, MAX_PAYLOAD_LEN, Message};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use crate::error::NetError;

/// Maximum encrypted TCP record length (header + max payload + AEAD tag slack).
const MAX_ENCRYPTED_RECORD_LEN: usize = FRAME_HEADER_LEN + MAX_PAYLOAD_LEN + 64;

/// Sends a raw unencrypted protocol frame over `stream` (used during initial handshake).
pub(crate) async fn write_raw_frame(
    stream: &mut TcpStream,
    sequence: u64,
    message: &Message,
) -> Result<(), NetError> {
    let frame = message.encode_frame(sequence)?;
    stream.write_all(&frame).await?;
    stream.flush().await?;
    Ok(())
}

/// Reads a raw unencrypted protocol frame from `stream` (used during initial handshake).
pub(crate) async fn read_raw_frame(stream: &mut TcpStream) -> Result<(FrameHeader, Message), NetError> {
    let mut header_buf = [0u8; FRAME_HEADER_LEN];
    match stream.read_exact(&mut header_buf).await {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(NetError::ConnectionClosed);
        }
        Err(err) => return Err(NetError::Io(err)),
    }

    let header = FrameHeader::decode(&header_buf)?;
    let mut payload = vec![0u8; header.payload_len as usize];
    if !payload.is_empty() {
        stream.read_exact(&mut payload).await?;
    }
    let message = Message::decode_payload(header.message_type, &payload)?;
    Ok((header, message))
}

/// Writes a fixed-size byte slice to `stream` and flushes immediately.
pub(crate) async fn write_exact(stream: &mut TcpStream, bytes: &[u8]) -> Result<(), NetError> {
    stream.write_all(bytes).await?;
    stream.flush().await?;
    Ok(())
}

/// Reads an exact number of bytes from `stream`, mapping EOF to [`NetError::ConnectionClosed`].
pub(crate) async fn read_exact(stream: &mut TcpStream, buf: &mut [u8]) -> Result<(), NetError> {
    match stream.read_exact(buf).await {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
            Err(NetError::ConnectionClosed)
        }
        Err(err) => Err(NetError::Io(err)),
    }
}

/// Reliable `TCP_NODELAY` channel carrying AEAD-encrypted protocol frames.
///
/// [`EncryptedTcpChannel::recv`] is cancel-safe and may be used directly inside
/// `tokio::select!` without losing partially read frame bytes.
pub struct EncryptedTcpChannel {
    stream: TcpStream,
    peer_addr: SocketAddr,
    cipher: Arc<SessionCipher>,
    send_channel: ChannelTag,
    recv_channel: ChannelTag,
    next_send_seq: u64,
    next_recv_seq: u64,
    recv_len_buf: [u8; 4],
    recv_len_pos: usize,
    recv_body_buf: Vec<u8>,
    recv_body_pos: usize,
}

impl EncryptedTcpChannel {
    /// Wraps an authenticated `TcpStream`, enforcing `TCP_NODELAY`.
    pub(crate) fn new(
        stream: TcpStream,
        peer_addr: SocketAddr,
        cipher: Arc<SessionCipher>,
        send_channel: ChannelTag,
        recv_channel: ChannelTag,
    ) -> Result<Self, NetError> {
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            peer_addr,
            cipher,
            send_channel,
            recv_channel,
            next_send_seq: 1,
            next_recv_seq: 1,
            recv_len_buf: [0u8; 4],
            recv_len_pos: 0,
            recv_body_buf: Vec::new(),
            recv_body_pos: 0,
        })
    }

    /// Returns the remote socket address of the connected peer.
    pub const fn peer_addr(&self) -> SocketAddr {
        self.peer_addr
    }

    /// Encrypts and transmits a single [`Message`] over the TCP stream.
    ///
    /// Record format: `[ciphertext_len: u32 BE][AEAD ciphertext of encoded frame]`.
    pub async fn send(&mut self, message: &Message) -> Result<u64, NetError> {
        let seq = self.next_send_seq;
        let plaintext = message.encode_frame(seq)?;
        let ciphertext = self.cipher.encrypt(self.send_channel, seq, &plaintext)?;
        let len = u32::try_from(ciphertext.len()).map_err(|_| {
            NetError::Protocol(syncro_protocol::ProtocolError::PayloadTooLarge {
                len: ciphertext.len(),
                max: MAX_ENCRYPTED_RECORD_LEN,
            })
        })?;

        self.stream.write_all(&len.to_be_bytes()).await?;
        self.stream.write_all(&ciphertext).await?;
        self.stream.flush().await?;
        self.next_send_seq = seq.wrapping_add(1);
        Ok(seq)
    }

    /// Receives, decrypts, and decodes the next [`Message`] from the TCP stream.
    ///
    /// This method is cancel-safe: partial reads are buffered on `self` so that
    /// dropping the returned future inside `tokio::select!` never corrupts the
    /// encrypted record framing.
    pub async fn recv(&mut self) -> Result<(FrameHeader, Message), NetError> {
        while self.recv_len_pos < 4 {
            let n = self
                .stream
                .read(&mut self.recv_len_buf[self.recv_len_pos..])
                .await?;
            if n == 0 {
                return Err(NetError::ConnectionClosed);
            }
            self.recv_len_pos += n;
        }

        if self.recv_body_buf.is_empty() {
            let record_len = u32::from_be_bytes(self.recv_len_buf) as usize;
            if record_len == 0 || record_len > MAX_ENCRYPTED_RECORD_LEN {
                self.recv_len_pos = 0;
                return Err(NetError::Protocol(
                    syncro_protocol::ProtocolError::PayloadTooLarge {
                        len: record_len,
                        max: MAX_ENCRYPTED_RECORD_LEN,
                    },
                ));
            }
            self.recv_body_buf = vec![0u8; record_len];
            self.recv_body_pos = 0;
        }

        while self.recv_body_pos < self.recv_body_buf.len() {
            let n = self
                .stream
                .read(&mut self.recv_body_buf[self.recv_body_pos..])
                .await?;
            if n == 0 {
                return Err(NetError::ConnectionClosed);
            }
            self.recv_body_pos += n;
        }

        let ciphertext = std::mem::take(&mut self.recv_body_buf);
        self.recv_len_pos = 0;
        self.recv_body_pos = 0;

        let seq = self.next_recv_seq;
        let plaintext = self.cipher.decrypt(self.recv_channel, seq, &ciphertext)?;
        let (header, message) = Message::decode_frame(&plaintext)?;
        self.next_recv_seq = seq.wrapping_add(1);
        Ok((header, message))
    }
}
