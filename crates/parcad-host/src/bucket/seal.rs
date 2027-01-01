//! What leaves for storage is closed here with a key only the server's operator holds: whoever
//! runs the storage sees account ids, sizes and times, and neither names nor contents.

use base64::Engine;
use ring::{aead, hmac};

/// What a closed object begins with; another layout begins otherwise.
const FORMAT: &[u8] = b"pcb1";

pub(super) struct Seal {
    names: hmac::Key,
    contents: aead::LessSafeKey,
}

impl std::fmt::Debug for Seal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Seal")
    }
}

impl Seal {
    /// `key` is 32 random bytes in base64: `openssl rand -base64 32`.
    pub(super) fn new(key: &str) -> Result<Seal, String> {
        let key = base64::engine::general_purpose::STANDARD
            .decode(key.trim())
            .ok()
            .filter(|key| key.len() == 32)
            .ok_or("PARCAD_BUCKET_SEAL is not 32 bytes in base64: make one with `openssl rand -base64 32`")?;
        let whole = hmac::Key::new(hmac::HMAC_SHA256, &key);
        let part = |of: &[u8]| hmac::sign(&whole, of);
        let contents = aead::UnboundKey::new(&aead::CHACHA20_POLY1305, part(b"parcad contents").as_ref()).map_err(|_| "the seal's key did not take")?;
        Ok(Seal {
            names: hmac::Key::new(hmac::HMAC_SHA256, part(b"parcad names").as_ref()),
            contents: aead::LessSafeKey::new(contents),
        })
    }

    /// What `bytes` are called in `place`: the same bytes have one name there, which says nothing of them.
    pub(super) fn name(&self, place: &str, bytes: &[u8]) -> String {
        let mut of = hmac::Context::with_key(&self.names);
        of.update(place.as_bytes());
        of.update(&[0]);
        of.update(bytes);
        of.sign().as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// `bytes` closed for the object `at`, and for no other: one put in another's place does not open.
    pub(super) fn close(&self, at: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let mut closed = zstd::bulk::compress(bytes, 3).map_err(|e| format!("packing {at}: {e}"))?;
        let mut nonce = [0; aead::NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|e| format!("closing {at}: no random bytes: {e}"))?;
        self.contents
            .seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(at.as_bytes()), &mut closed)
            .map_err(|_| format!("closing {at} failed"))?;
        Ok([FORMAT, &nonce, &closed].concat())
    }

    pub(super) fn open(&self, at: &str, closed: &[u8]) -> Result<Vec<u8>, String> {
        let spoiled = || format!("{at} in storage does not open: it was changed there, or closed with another PARCAD_BUCKET_SEAL");
        let (nonce, bytes) = closed.strip_prefix(FORMAT).and_then(|rest| rest.split_at_checked(aead::NONCE_LEN)).ok_or_else(spoiled)?;
        let nonce = aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| spoiled())?;
        let mut bytes = bytes.to_vec();
        let packed = self.contents.open_in_place(nonce, aead::Aad::from(at.as_bytes()), &mut bytes).map_err(|_| spoiled())?;
        zstd::stream::decode_all(&*packed).map_err(|e| format!("unpacking {at}: {e}"))
    }
}
