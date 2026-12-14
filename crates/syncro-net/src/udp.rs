use std::net::SocketAddr;
use std::sync::Arc;
use syncro_crypto::{AEAD_TAG_LEN, ChannelTag, SessionCipher};
use syncro_protocol::InputEvent;
use tokio::net::UdpSocket;
use crate::error::NetError;

/// Size of the unencrypted sequence prefix on each UDP datagram.
pub const UDP_SEQUENCE_LEN: usize = 8;

/// Upper bound buffer size for receiving encrypted motion datagrams.
const UDP_RECV_BUF_LEN: usize = 256;

/// Low-latency UDP channel carrying AEAD-encrypted relative pointer motion events.
///
/// Each datagram uses the layout `[sequence: u64 BE][AEAD ciphertext]`, allowing
/// packets to be decrypted independently even when delivered out of order.
pub struct EncryptedUdpChannel {
    socket: UdpSocket,
    remote_addr: SocketAddr,
    cipher: Arc<SessionCipher>,
    send_channel: ChannelTag,
    recv_channel: ChannelTag,
    next_send_seq: u64,
}

impl EncryptedUdpChannel {
    /// Creates an encrypted UDP channel from an already-bound socket.
    pub fn new(
        socket: UdpSocket,
        remote_addr: SocketAddr,
        cipher: Arc<SessionCipher>,
        send_channel: ChannelTag,
        recv_channel: ChannelTag,
    ) -> Self {
        Self {
            socket,
            remote_addr,
            cipher,
            send_channel,
            recv_channel,
            next_send_seq: 1,
        }
    }

    /// Returns the local socket address bound by this channel.
    pub fn local_addr(&self) -> Result<SocketAddr, NetError> {
        Ok(self.socket.local_addr()?)
    }

    /// Returns the remote peer UDP address.
    pub const fn remote_addr(&self) -> SocketAddr {
        self.remote_addr
    }

    /// Encrypts and sends a single pointer motion event over UDP.
    ///
    /// Returns [`NetError::UnexpectedUdpEvent`] for discrete events (keys, clicks,
    /// scroll, sync) that must use the reliable TCP channel.
    pub async fn send_motion(&mut self, event: InputEvent) -> Result<u64, NetError> {
        if !event.is_unreliable_eligible() {
            return Err(NetError::UnexpectedUdpEvent);
        }

        let seq = self.next_send_seq;
        let mut plaintext = Vec::with_capacity(9);
        event.encode(&mut plaintext);

        let ciphertext = self.cipher.encrypt(self.send_channel, seq, &plaintext)?;
        let total_len = UDP_SEQUENCE_LEN + ciphertext.len();
        let mut datagram = [0u8; UDP_RECV_BUF_LEN];
        datagram[..UDP_SEQUENCE_LEN].copy_from_slice(&seq.to_be_bytes());
        datagram[UDP_SEQUENCE_LEN..total_len].copy_from_slice(&ciphertext);

        self.socket
            .send_to(&datagram[..total_len], self.remote_addr)
            .await?;
        self.next_send_seq = seq.wrapping_add(1);
        Ok(seq)
    }

    /// Receives, authenticates, and decodes the next pointer motion datagram.
    ///
    /// Returns `(sequence, event)`.
    pub async fn recv_motion(&self) -> Result<(u64, InputEvent), NetError> {
        let mut buf = [0u8; UDP_RECV_BUF_LEN];
        let (received, _) = self.socket.recv_from(&mut buf).await?;
        self.decode_motion_datagram(&buf[..received])
    }

    /// Non-blocking attempt to receive another already-queued motion datagram.
    ///
    /// Returns `Ok(None)` when no more datagrams are immediately available.
    pub fn try_recv_motion(&self) -> Result<Option<(u64, InputEvent)>, NetError> {
        let mut buf = [0u8; UDP_RECV_BUF_LEN];
        match self.socket.try_recv_from(&mut buf) {
            Ok((received, _)) => self.decode_motion_datagram(&buf[..received]).map(Some),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
            Err(err) => Err(NetError::Io(err)),
        }
    }

    fn decode_motion_datagram(&self, bytes: &[u8]) -> Result<(u64, InputEvent), NetError> {
        let min_len = UDP_SEQUENCE_LEN + AEAD_TAG_LEN + 1;
        if bytes.len() < min_len {
            return Err(NetError::TruncatedDatagram {
                expected: min_len,
                actual: bytes.len(),
            });
        }

        let mut seq_bytes = [0u8; UDP_SEQUENCE_LEN];
        seq_bytes.copy_from_slice(&bytes[..UDP_SEQUENCE_LEN]);
        let seq = u64::from_be_bytes(seq_bytes);

        let plaintext = self
            .cipher
            .decrypt(self.recv_channel, seq, &bytes[UDP_SEQUENCE_LEN..])?;
        let event = InputEvent::decode(&plaintext)?;
        if !event.is_unreliable_eligible() {
            return Err(NetError::UnexpectedUdpEvent);
        }
        Ok((seq, event))
    }
}
