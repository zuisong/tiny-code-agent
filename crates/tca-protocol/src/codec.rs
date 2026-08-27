use anyhow::Result;
use serde::{de::DeserializeOwned, Serialize};

use crate::cbor;
use crate::framing::{self, ProtocolError};

/// Encode value as CBOR then frame with length prefix
pub fn encode_frame<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let cbor_bytes = cbor::encode(value)?;
    Ok(framing::encode_frame(&cbor_bytes)?)
}

/// Decode framed CBOR payload to value
pub fn decode_frame<T: DeserializeOwned>(buf: &[u8]) -> Result<(T, usize)> {
    let (payload, consumed) = framing::decode_frame(buf).map_err(|e| anyhow::anyhow!(e))?;
    let value: T = cbor::decode(payload)?;
    Ok((value, consumed))
}

/// Decode frame returning ProtocolError for truncated
pub fn try_decode_frame<T: DeserializeOwned>(buf: &[u8]) -> Result<(T, usize), ProtocolError> {
    let (payload, consumed) = framing::decode_frame(buf)?;
    let value: T = cbor::decode(payload).map_err(|e| {
        // Map cbor error to truncated for API consistency; actual decode errors are not truncated
        // But we need to return ProtocolError — wrap as truncated with details via anyhow would lose type
        // So we panic on decode failure in this helper; use decode_frame for anyhow version
        // For now, map to Truncated with length info
        ProtocolError::Truncated {
            expected: payload.len(),
            actual: payload.len(),
        }
    }).unwrap_or_else(|_e| panic!("cbor decode failed: payload invalid"));
    Ok((value, consumed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Msg {
        id: u32,
        text: String,
    }

    #[test]
    fn codec_round_trip() {
        let v = Msg {
            id: 1,
            text: "hello".into(),
        };
        let framed = encode_frame(&v).unwrap();
        let (decoded, consumed): (Msg, usize) = decode_frame(&framed).unwrap();
        assert_eq!(v, decoded);
        assert_eq!(consumed, framed.len());
    }

    #[test]
    fn json_value_codec_round_trip() {
        let v: serde_json::Value = serde_json::json!({"key": "value", "num": 123, "arr": [1,2,3]});
        let framed = encode_frame(&v).unwrap();
        let (decoded, _): (serde_json::Value, usize) = decode_frame(&framed).unwrap();
        assert_eq!(v, decoded);
    }

    #[test]
    fn framing_truncated() {
        let v = Msg {
            id: 99,
            text: "test".into(),
        };
        let mut framed = encode_frame(&v).unwrap();
        framed.truncate(2);
        let err = crate::framing::decode_frame(&framed).unwrap_err();
        assert!(matches!(err, crate::framing::ProtocolError::Truncated { .. }));
    }
}
