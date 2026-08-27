use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Serialize};

/// Encode value to CBOR bytes using ciborium
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    ciborium::into_writer(value, &mut buf).context("cbor encode failed")?;
    Ok(buf)
}

/// Decode CBOR bytes to value
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    ciborium::from_reader(bytes).context("cbor decode failed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Sample {
        a: String,
        b: i32,
    }

    #[test]
    fn round_trip() {
        let v = Sample {
            a: "hello".into(),
            b: 42,
        };
        let bytes = encode(&v).unwrap();
        let decoded: Sample = decode(&bytes).unwrap();
        assert_eq!(v, decoded);
    }

    #[test]
    fn json_value_round_trip() {
        let v: serde_json::Value = serde_json::json!({"key": "value", "num": 123});
        let bytes = encode(&v).unwrap();
        let decoded: serde_json::Value = decode(&bytes).unwrap();
        assert_eq!(v, decoded);
    }
}
