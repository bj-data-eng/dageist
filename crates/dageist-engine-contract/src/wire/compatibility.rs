//! The canonical compatibility identity of a complete engine manifest.

use std::fmt;

use sha2::{Digest, Sha256};

const PREFIX: &[u8] = b"dageist.engine.compatibility.v1";

/// A group of compatibility inputs shared between an engine and its client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatibilityDomain {
    /// Versioned frame and message definitions.
    Wire,
    /// Shared engine models and operations.
    Contract,
    /// Catalogue entries and parameter metadata.
    Catalogue,
    /// Rules used to admit and report operations.
    Rules,
    /// Measured outcome tables.
    Tables,
}

impl CompatibilityDomain {
    const ALL_BY_TAG: [Self; 5] = [
        Self::Catalogue,
        Self::Contract,
        Self::Rules,
        Self::Tables,
        Self::Wire,
    ];

    const fn tag(self) -> &'static str {
        match self {
            Self::Wire => "wire",
            Self::Contract => "contract",
            Self::Catalogue => "catalogue",
            Self::Rules => "rules",
            Self::Tables => "tables",
        }
    }
}

/// One named compatibility input. The name and contents are borrowed.
#[derive(Debug)]
pub struct CompatibilityEntry<'a> {
    domain: CompatibilityDomain,
    name: &'a str,
    contents: &'a [u8],
}

impl<'a> CompatibilityEntry<'a> {
    /// Records a domain, stable UTF-8 name and exact contents.
    ///
    /// Empty contents are valid. Names are used byte for byte.
    ///
    /// # Errors
    ///
    /// Returns [ManifestError::EmptyName] when the name is empty.
    pub fn new(
        domain: CompatibilityDomain,
        name: &'a str,
        contents: &'a [u8],
    ) -> Result<Self, ManifestError> {
        if name.is_empty() {
            return Err(ManifestError::EmptyName { domain });
        }
        Ok(Self {
            domain,
            name,
            contents,
        })
    }

    fn key(&self) -> (&'static str, &'a str) {
        (self.domain.tag(), self.name)
    }
}

/// Why a compatibility input or manifest could not be accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// An input name has no bytes.
    EmptyName {
        /// The domain of the invalid input.
        domain: CompatibilityDomain,
    },
    /// Multiple inputs have the same domain and name.
    DuplicateEntry {
        /// The domain of the repeated input.
        domain: CompatibilityDomain,
        /// The exact repeated name.
        name: String,
    },
    /// The manifest has no inputs for a required domain.
    MissingDomain {
        /// The first absent domain in tag order.
        domain: CompatibilityDomain,
    },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName { domain } => {
                write!(
                    formatter,
                    "a compatibility input in {} has no name",
                    domain.tag()
                )
            }
            Self::DuplicateEntry { domain, name } => write!(
                formatter,
                "the compatibility manifest repeats {name:?} in {}",
                domain.tag()
            ),
            Self::MissingDomain { domain } => {
                write!(
                    formatter,
                    "the compatibility manifest has no {} inputs",
                    domain.tag()
                )
            }
        }
    }
}

impl std::error::Error for ManifestError {}

/// The SHA-256 identity of a versioned engine compatibility manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CompatibilityDigest([u8; 32]);

impl CompatibilityDigest {
    /// Hashes a complete manifest in lexical UTF-8 domain-tag and name order.
    ///
    /// The version prefix and the tag, name, and contents of each entry are
    /// each preceded by their byte length as a big-endian u64.
    ///
    /// # Errors
    ///
    /// Returns the first repeated tag and name in lexical order. If there is no
    /// duplicate, returns the first missing domain in lexical tag order.
    pub fn calculate(entries: &[CompatibilityEntry<'_>]) -> Result<Self, ManifestError> {
        let mut ordered: Vec<_> = entries.iter().collect();
        ordered.sort_unstable_by_key(|entry| entry.key());

        if let Some(pair) = ordered
            .windows(2)
            .find(|pair| pair[0].key() == pair[1].key())
        {
            return Err(ManifestError::DuplicateEntry {
                domain: pair[0].domain,
                name: pair[0].name.to_owned(),
            });
        }
        for domain in CompatibilityDomain::ALL_BY_TAG {
            if ordered
                .binary_search_by_key(&domain.tag(), |entry| entry.domain.tag())
                .is_err()
            {
                return Err(ManifestError::MissingDomain { domain });
            }
        }

        let mut digest = Sha256::new();
        hash_field(&mut digest, PREFIX);
        for entry in ordered {
            hash_field(&mut digest, entry.domain.tag().as_bytes());
            hash_field(&mut digest, entry.name.as_bytes());
            hash_field(&mut digest, entry.contents);
        }
        Ok(Self::from_bytes(digest.finalize().into()))
    }

    /// Constructs an identity from its existing 32 digest bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The digest bytes in transport order.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

fn hash_field(digest: &mut Sha256, bytes: &[u8]) {
    digest.update((bytes.len() as u64).to_be_bytes());
    digest.update(bytes);
}
