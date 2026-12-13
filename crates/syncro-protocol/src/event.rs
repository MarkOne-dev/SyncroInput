use crate::error::ProtocolError;

const KIND_KEY: u8 = 0x01;
const KIND_MOUSE_BUTTON: u8 = 0x02;
const KIND_MOUSE_MOTION: u8 = 0x03;
const KIND_SCROLL: u8 = 0x04;
const KIND_HIGH_RES_SCROLL: u8 = 0x05;
const KIND_SYNC: u8 = 0x06;

/// Press state for keyboard keys and pointer buttons.
///
/// Matches Linux `evdev` `EV_KEY` values (`0 = released`, `1 = pressed`, `2 = repeat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum KeyState {
    /// Key or button was released.
    Released = 0,
    /// Key or button was pressed.
    Pressed = 1,
    /// Key auto-repeat event.
    Repeat = 2,
}

impl TryFrom<u8> for KeyState {
    type Error = ProtocolError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Released),
            1 => Ok(Self::Pressed),
            2 => Ok(Self::Repeat),
            found => Err(ProtocolError::InvalidKeyState { found }),
        }
    }
}

/// Compact representation of a hardware input event transmitted between peers.
///
/// `MouseMotion` is intended for the low-latency UDP channel, while discrete
/// state transitions (`Key`, `MouseButton`, `Scroll`, `HighResScroll`, `Sync`)
/// travel over the reliable TCP control channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// Keyboard key transition using Linux `evdev` key code.
    Key {
        /// Linux `EV_KEY` key code.
        code: u16,
        /// New key state.
        state: KeyState,
    },
    /// Pointer button transition using Linux `evdev` button code.
    MouseButton {
        /// Linux `EV_KEY` button code (e.g., `BTN_LEFT`).
        code: u16,
        /// New button state.
        state: KeyState,
    },
    /// Relative pointer movement delta (`REL_X`, `REL_Y`).
    MouseMotion {
        /// Horizontal delta.
        dx: i32,
        /// Vertical delta.
        dy: i32,
    },
    /// Standard scroll wheel delta (`REL_HWHEEL`, `REL_WHEEL`).
    Scroll {
        /// Horizontal scroll delta.
        delta_x: i32,
        /// Vertical scroll delta.
        delta_y: i32,
    },
    /// High-resolution scroll wheel delta (`REL_HWHEEL_HI_RES`, `REL_WHEEL_HI_RES`).
    HighResScroll {
        /// Horizontal high-resolution scroll delta.
        delta_x: i32,
        /// Vertical high-resolution scroll delta.
        delta_y: i32,
    },
    /// Synchronization barrier corresponding to `EV_SYN` / `SYN_REPORT`.
    Sync,
}

impl InputEvent {
    /// Encodes the event into `out` in compact big-endian wire format.
    pub fn encode(&self, out: &mut Vec<u8>) {
        match *self {
            Self::Key { code, state } => {
                out.push(KIND_KEY);
                out.extend_from_slice(&code.to_be_bytes());
                out.push(state as u8);
            }
            Self::MouseButton { code, state } => {
                out.push(KIND_MOUSE_BUTTON);
                out.extend_from_slice(&code.to_be_bytes());
                out.push(state as u8);
            }
            Self::MouseMotion { dx, dy } => {
                out.push(KIND_MOUSE_MOTION);
                out.extend_from_slice(&dx.to_be_bytes());
                out.extend_from_slice(&dy.to_be_bytes());
            }
            Self::Scroll { delta_x, delta_y } => {
                out.push(KIND_SCROLL);
                out.extend_from_slice(&delta_x.to_be_bytes());
                out.extend_from_slice(&delta_y.to_be_bytes());
            }
            Self::HighResScroll { delta_x, delta_y } => {
                out.push(KIND_HIGH_RES_SCROLL);
                out.extend_from_slice(&delta_x.to_be_bytes());
                out.extend_from_slice(&delta_y.to_be_bytes());
            }
            Self::Sync => {
                out.push(KIND_SYNC);
            }
        }
    }

    /// Decodes an [`InputEvent`] from an exact payload slice.
    pub fn decode(src: &[u8]) -> Result<Self, ProtocolError> {
        let Some((&kind, rest)) = src.split_first() else {
            return Err(ProtocolError::UnexpectedEof {
                expected: 1,
                actual: 0,
            });
        };

        match kind {
            KIND_KEY => {
                let (code, state) = decode_key_payload(rest)?;
                Ok(Self::Key { code, state })
            }
            KIND_MOUSE_BUTTON => {
                let (code, state) = decode_key_payload(rest)?;
                Ok(Self::MouseButton { code, state })
            }
            KIND_MOUSE_MOTION => {
                let (dx, dy) = decode_pair_i32(rest)?;
                Ok(Self::MouseMotion { dx, dy })
            }
            KIND_SCROLL => {
                let (delta_x, delta_y) = decode_pair_i32(rest)?;
                Ok(Self::Scroll { delta_x, delta_y })
            }
            KIND_HIGH_RES_SCROLL => {
                let (delta_x, delta_y) = decode_pair_i32(rest)?;
                Ok(Self::HighResScroll { delta_x, delta_y })
            }
            KIND_SYNC => {
                if !rest.is_empty() {
                    return Err(ProtocolError::TrailingBytes { count: rest.len() });
                }
                Ok(Self::Sync)
            }
            found => Err(ProtocolError::UnknownInputEventKind { found }),
        }
    }

    /// Returns whether this event can safely travel over the unreliable UDP channel.
    pub const fn is_unreliable_eligible(&self) -> bool {
        matches!(self, Self::MouseMotion { .. })
    }
}

fn decode_key_payload(rest: &[u8]) -> Result<(u16, KeyState), ProtocolError> {
    if rest.len() < 3 {
        return Err(ProtocolError::UnexpectedEof {
            expected: 3,
            actual: rest.len(),
        });
    }
    if rest.len() > 3 {
        return Err(ProtocolError::TrailingBytes {
            count: rest.len() - 3,
        });
    }
    let code = u16::from_be_bytes([rest[0], rest[1]]);
    let state = KeyState::try_from(rest[2])?;
    Ok((code, state))
}

fn decode_pair_i32(rest: &[u8]) -> Result<(i32, i32), ProtocolError> {
    if rest.len() < 8 {
        return Err(ProtocolError::UnexpectedEof {
            expected: 8,
            actual: rest.len(),
        });
    }
    if rest.len() > 8 {
        return Err(ProtocolError::TrailingBytes {
            count: rest.len() - 8,
        });
    }
    let a = i32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
    let b = i32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]);
    Ok((a, b))
}
