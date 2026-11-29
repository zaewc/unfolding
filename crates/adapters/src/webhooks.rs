//! GitHub webhook intake: signature check and delivery bookkeeping (#32).
//!
//! `verify_signature` checks `X-Hub-Signature-256` (HMAC-SHA-256 of the raw body)
//! in constant time. `record` stores one row per delivery id; a redelivery
//! returns `false`. Only metadata is stored, never the payload.

use sha2::{Digest, Sha256};
use sqlx::PgPool;

const BLOCK: usize = 64;

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// `header` is the value of `X-Hub-Signature-256`, e.g. `sha256=<64 hex>`.
pub fn verify_signature(secret: &[u8], body: &[u8], header: &str) -> bool {
    let Some(claimed) = header.strip_prefix("sha256=").and_then(hex_decode) else {
        return false;
    };
    let expected = hmac_sha256(secret, body);
    claimed.len() == expected.len()
        && claimed
            .iter()
            .zip(expected)
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
}

/// The header value GitHub would send for `body`; used by tests and tooling.
pub fn sign(secret: &[u8], body: &[u8]) -> String {
    let digest: String = hmac_sha256(secret, body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("sha256={digest}")
}

/// What is kept about a delivery.
#[derive(Debug, Clone)]
pub struct Delivery {
    pub id: String,
    pub event: String,
    pub installation_id: Option<i64>,
    pub repository_id: Option<i64>,
    pub git_ref: Option<String>,
}

/// `true` when this delivery id is new, `false` for a redelivery.
pub async fn record(pool: &PgPool, delivery: &Delivery) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "INSERT INTO development_events
             (provider, delivery_id, event_type, installation_id, repository_id, git_ref)
         VALUES ('github', $1, $2, $3, $4, $5)
         ON CONFLICT (provider, delivery_id) DO NOTHING",
        delivery.id,
        delivery.event,
        delivery.installation_id,
        delivery.repository_id,
        delivery.git_ref,
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn sign_round_trips_through_verify() {
        assert!(verify_signature(b"k", b"{}", &sign(b"k", b"{}")));
    }

    #[test]
    fn hmac_matches_rfc_4231_vectors() {
        assert_eq!(
            hex(&hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // Case 6: a key longer than the block size is hashed first.
        assert_eq!(
            hex(&hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn signature_must_match_exactly() {
        let good = format!("sha256={}", hex(&hmac_sha256(b"secret", b"body")));
        assert!(verify_signature(b"secret", b"body", &good));
        assert!(!verify_signature(b"secret", b"bodY", &good));
        assert!(!verify_signature(b"other", b"body", &good));
        for bad in [
            "",
            "sha256=",
            "sha256=zz",
            "sha256=+0",
            &good[7..],
            &good.replace("sha256=", "sha1="),
            &good[..good.len() - 2],
            &format!("{good}00"),
        ] {
            assert!(!verify_signature(b"secret", b"body", bad), "{bad}");
        }
    }
}
