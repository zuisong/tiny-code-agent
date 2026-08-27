use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProtocolError {
    #[error("frame truncated: expected {expected} bytes, got {actual}")]
    Truncated { expected: usize, actual: usize },
    #[error("frame too large: {len} bytes")]
    TooLarge { len: usize },
}

/// Maximum frame payload size — 16 MiB
pub const MAX_FRAME_SIZE: usize = 16 * 1024 * 1024;

/// Encode payload with u32 BE length prefix
pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    if payload.len() > MAX_FRAME_SIZE {
        return Err(ProtocolError::TooLarge { len: payload.len() });
    }
    let mut buf = Vec::with_capacity(4 + payload.len());
    buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    buf.extend_from_slice(payload);
    Ok(buf)
}

/// Decode one frame from buffer — returns (payload, consumed_bytes)
/// If buffer contains truncated frame, returns Truncated error.
pub fn decode_frame(buf: &[u8]) -> Result<(&[u8], usize), ProtocolError> {
    if buf.len() < 4 {
        return Err(ProtocolError::Truncated {
            expected: 4,
            actual: buf.len(),
        });
    }
    let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    if len > MAX_FRAME_SIZE {
        return Err(ProtocolError::TooLarge { len });
    }
    if buf.len() < 4 + len {
        return Err(ProtocolError::Truncated {
            expected: 4 + len,
            actual: buf.len(),
        });
    }
    Ok((&buf[4..4 + len], 4 + len))
}

/// Try to decode all frames in buffer, returning payloads
pub fn decode_frames(mut buf: &[u8]) -> Result<Vec<Vec<u8>>, ProtocolError> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        let (payload, consumed) = decode_frame(buf)?;
        out.push(payload.to_vec());
        buf = &buf[consumed..];
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_single_frame() {
        let payload = b"hello world";
        let framed = encode_frame(payload).unwrap();
        let (decoded, consumed) = decode_frame(&framed).unwrap();
        assert_eq!(decoded, payload);
        assert_eq!(consumed, framed.len());
    }

    #[test]
    fn truncated_returns_error() {
        let payload = b"hello";
        let mut framed = encode_frame(payload).unwrap();
        framed.truncate(3); // less than header
        let err = decode_frame(&framed).unwrap_err();
        assert!(matches!(err, ProtocolError::Truncated { .. }));

        let payload2 = b"hello world test";
        let framed2 = encode_frame(payload2).unwrap();
        let mut truncated = framed2.clone();
        truncated.truncate(6); // header + partial payload
        let err2 = decode_frame(&truncated).unwrap_err();
        assert!(matches!(err2, ProtocolError::Truncated { .. }));
    }

    #[test]
    fn multiple_frames() {
        let a = encode_frame(b"foo").unwrap();
        let b = encode_frame(b"barbaz").unwrap();
        let mut combined = Vec::new();
        combined.extend_from_slice(&a);
        combined.extend_from_slice(&b);
        let frames = decode_frames(&combined).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0], b"foo");
        assert_eq!(frames[1], b"barbaz");
    }
}
