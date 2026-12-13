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
pub struct EncryptedTcpChannel {
    stream: TcpStream,
    peer_addr: SocketAddr,
    cipher: Arc<SessionCipher>,
    send_channel: ChannelTag,
    recv_channel: ChannelTag,
    next_send_seq: u64,
    next_recv_seq: u64,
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
    pub async fn recv(&mut self) -> Result<(FrameHeader, Message), NetError> {
        let mut len_buf = [0u8; 4];
        read_exact(&mut self.stream, &mut len_buf).await?;
        let record_len = u32::from_be_bytes(len_buf) as usize;
        if record_len > MAX_ENCRYPTED_RECORD_LEN {
            return Err(NetError::Protocol(
                syncro_protocol::ProtocolError::PayloadTooLarge {
                    len: record_len,
                    max: MAX_ENCRYPTED_RECORD_LEN,
                },
            ));
        }

        let mut ciphertext = vec![0u8; record_len];
        read_exact(&mut self.stream, &mut ciphertext).await?;

        let seq = self.next_recv_seq;
        let plaintext = self.cipher.decrypt(self.recv_channel, seq, &ciphertext)?;
        let (header, message) = Message::decode_frame(&plaintext)?;
        self.next_recv_seq = seq.wrapping_add(1);
        Ok((header, message))
    }
}
