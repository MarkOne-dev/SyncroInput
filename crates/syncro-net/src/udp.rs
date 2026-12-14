use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;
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
/// 64-packet sliding window tracking authenticated UDP sequence numbers to reject replays.
#[derive(Debug, Default)]
struct ReplayWindow {
    max_seq: u64,
    bitmap: u64,
}

impl ReplayWindow {
    /// Returns `true` if `seq` has not been seen and is within the acceptable window.
    fn check(&self, seq: u64) -> bool {
        if seq == 0 {
            return false;
        }
        if seq > self.max_seq {
            return true;
        }
        let delta = self.max_seq - seq;
        if delta >= 64 {
            return false;
        }
        (self.bitmap & (1u64 << delta)) == 0
    }

    /// Marks an already-authenticated `seq` as received.
    fn record(&mut self, seq: u64) {
        if seq == 0 {
            return;
        }
        if seq > self.max_seq {
            let shift = seq - self.max_seq;
            self.bitmap = if shift >= 64 {
                1
            } else {
                (self.bitmap << shift) | 1
            };
            self.max_seq = seq;
        } else {
            let delta = self.max_seq - seq;
            if delta < 64 {
                self.bitmap |= 1u64 << delta;
            }
        }
    }
}

/// Low-latency UDP channel carrying AEAD-encrypted relative pointer motion events.
///
/// Each datagram uses the layout `[sequence: u64 BE][AEAD ciphertext]`, allowing
/// packets to be decrypted independently even when delivered out of order, while
/// a 64-packet sliding window rejects replayed or stale datagrams.
pub struct EncryptedUdpChannel {
    socket: UdpSocket,
    remote_addr: SocketAddr,
    cipher: Arc<SessionCipher>,
    send_channel: ChannelTag,
    recv_channel: ChannelTag,
    next_send_seq: u64,
    send_plain_buf: Vec<u8>,
    replay_window: Mutex<ReplayWindow>,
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
            send_plain_buf: Vec::with_capacity(16),
            replay_window: Mutex::new(ReplayWindow::default()),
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
        self.send_plain_buf.clear();
        event.encode(&mut self.send_plain_buf);

        let ciphertext = self
            .cipher
            .encrypt(self.send_channel, seq, &self.send_plain_buf)?;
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

        {
            let guard = self
                .replay_window
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !guard.check(seq) {
                return Err(NetError::ReplayDetected { seq });
            }
        }

        // Decrypt and authenticate before advancing the replay window so forged
        // packets with huge sequence numbers cannot DoS legitimate traffic.
        let plaintext = self
            .cipher
            .decrypt(self.recv_channel, seq, &bytes[UDP_SEQUENCE_LEN..])?;
        let event = InputEvent::decode(&plaintext)?;
        if !event.is_unreliable_eligible() {
            return Err(NetError::UnexpectedUdpEvent);
        }

        {
            let mut guard = self
                .replay_window
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.record(seq);
        }
        Ok((seq, event))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_window_allows_out_of_order_and_rejects_duplicates_or_stale() {
        let mut w = ReplayWindow::default();
        assert!(!w.check(0));
        assert!(w.check(1));
        w.record(1);
        assert!(!w.check(1));

        assert!(w.check(10));
        w.record(10);
        // Out-of-order within window is still accepted once.
        assert!(w.check(5));
        w.record(5);
        assert!(!w.check(5));

        // Advance well beyond window size (64).
        w.record(100);
        assert!(!w.check(36));
        assert!(w.check(37));
    }
}
