//! Shared, length-delimited hashing for worker identities.

use sha2::{Digest, Sha256};

pub(super) struct Fingerprint(Sha256);

impl Fingerprint {
    pub(super) fn new(domain: &[u8]) -> Self {
        let mut result = Self(Sha256::new());
        result.bytes(domain);
        result
    }

    pub(super) fn field(&mut self, name: &[u8], bytes: &[u8]) {
        self.bytes(name);
        self.bytes(bytes);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_be_bytes());
        self.0.update(bytes);
    }

    pub(super) fn finish(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}

#[cfg(test)]
mod tests {
    use super::Fingerprint;

    #[test]
    fn compiled_inputs_follow_the_reference_bytes_and_each_changes_the_digest() {
        let inputs: [(&[u8], &[u8]); 4] = [
            (b"polars-gitlink", b"source-pin"),
            (b"cargo/PROFILE", b"measure"),
            (
                b"source/crates/dageist-polars/Cargo.toml",
                b"dtype-datetime",
            ),
            (
                b"source/crates/dageist-polars/src/catalog/builders.rs",
                b"builder",
            ),
        ];
        let digest = |fields: [(&[u8], &[u8]); 4]| {
            let mut fingerprint = Fingerprint::new(b"dageist.polars.compiled.v1");
            for (name, bytes) in fields {
                fingerprint.field(name, bytes);
            }
            fingerprint.finish()
        };
        let baseline = [
            0x27, 0x31, 0xdd, 0xa1, 0x93, 0x18, 0x34, 0xde, 0x6a, 0xe8, 0xc4, 0x9d, 0x48, 0xa6,
            0x3d, 0xd6, 0x8d, 0x6d, 0x84, 0x7b, 0x27, 0x2f, 0x3a, 0xf5, 0x8c, 0x6f, 0xa9, 0x12,
            0xce, 0x78, 0xf4, 0x14,
        ];
        assert_eq!(digest(inputs), baseline);
        for position in 0..inputs.len() {
            let mut changed = inputs;
            changed[position].1 = b"changed";
            assert_ne!(digest(changed), baseline);
        }
    }
}
