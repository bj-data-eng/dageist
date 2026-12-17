//! Typed engine handles and the implementor access needed to use their backend payloads.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use crate::Dtype;

/// The identity of a logical engine that issues handles.
///
/// Clones share an identity. Each newly constructed owner has a distinct identity.
#[derive(Clone)]
pub struct HandleOwner(Arc<()>);

impl HandleOwner {
    /// Creates a new logical owner.
    #[must_use]
    pub fn new() -> Self {
        Self(Arc::new(()))
    }
}

impl Default for HandleOwner {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for HandleOwner {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HandleOwner")
    }
}

/// Why an engine could not access a handle's payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleError {
    /// A different logical engine issued the handle.
    ForeignOwner,
    /// The issuing engine did not store the expected payload type.
    WrongRepresentation,
}

impl fmt::Display for HandleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ForeignOwner => "the handle belongs to another engine",
            Self::WrongRepresentation => "the handle has an unexpected backend representation",
        })
    }
}

impl std::error::Error for HandleError {}

#[derive(Clone)]
struct Payload {
    owner: HandleOwner,
    value: Arc<dyn Any + Send + Sync>,
}

impl Payload {
    fn new<T: Any + Send + Sync>(owner: &HandleOwner, value: T) -> Self {
        Self {
            owner: owner.clone(),
            value: Arc::new(value),
        }
    }

    fn get<T: Any + Send + Sync>(&self, owner: &HandleOwner) -> Result<&T, HandleError> {
        if !Arc::ptr_eq(&self.owner.0, &owner.0) {
            return Err(HandleError::ForeignOwner);
        }
        self.value
            .downcast_ref()
            .ok_or(HandleError::WrongRepresentation)
    }
}

impl fmt::Debug for Payload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Payload")
    }
}

macro_rules! handle {
    ($(#[$description:meta])* $name:ident) => {
        $(#[$description])*
        #[derive(Debug, Clone)]
        pub struct $name(Payload);

        impl $name {
            /// Issues a handle with this engine's payload.
            #[must_use]
            pub fn with_payload<T: Any + Send + Sync>(owner: &HandleOwner, payload: T) -> Self {
                Self(Payload::new(owner, payload))
            }

            /// Borrows the expected payload after checking the issuer and its representation.
            ///
            /// # Errors
            ///
            /// When the issuer differs or the payload has a different type.
            pub fn payload<T: Any + Send + Sync>(&self, owner: &HandleOwner) -> Result<&T, HandleError> {
                self.0.get(owner)
            }
        }
    };
}

handle!(
    /// A lazy frame that an engine can plan and execute.
    Frame
);
handle!(
    /// An engine's opaque identity for one generation of cacheable frames.
    ///
    /// Clones compare equal. Issuing a generation creates a distinct identity even when
    /// its backend payload has the same value.
    FrameCacheGeneration
);
handle!(
    /// A cached frame that must be restored before an engine operation can use it.
    ParkedFrame
);

impl PartialEq for FrameCacheGeneration {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0.value, &other.0.value)
    }
}

impl Eq for FrameCacheGeneration {}

handle!(
    /// A materialized window of whole keys.
    Table
);
handle!(
    /// A table stored in Parquet files and read in blocks.
    ParquetTable
);

/// Bounded materialized rows used for document reports and previews.
#[derive(Debug, Clone)]
pub struct WorkingRows {
    payload: Payload,
    estimated_bytes: usize,
}

impl WorkingRows {
    /// Issues a handle and records the estimated bytes of its visible row buffers.
    #[must_use]
    pub fn with_payload<T: Any + Send + Sync>(
        owner: &HandleOwner,
        payload: T,
        estimated_bytes: usize,
    ) -> Self {
        Self {
            payload: Payload::new(owner, payload),
            estimated_bytes,
        }
    }

    /// Borrows the expected payload after checking the issuer and its representation.
    ///
    /// # Errors
    ///
    /// When the issuer differs or the payload has a different type.
    pub fn payload<T: Any + Send + Sync>(&self, owner: &HandleOwner) -> Result<&T, HandleError> {
        self.payload.get(owner)
    }

    /// The estimated bytes of the visible row buffers, which may share a larger allocation.
    #[must_use]
    pub const fn estimated_bytes(&self) -> usize {
        self.estimated_bytes
    }
}

/// The materialized values of a connected column.
#[derive(Debug, Clone)]
pub struct ConnectedColumn {
    payload: Payload,
    dtype: Dtype,
}

impl ConnectedColumn {
    /// Issues a handle with the dtype of the column's values.
    #[must_use]
    pub fn with_payload<T: Any + Send + Sync>(
        owner: &HandleOwner,
        payload: T,
        dtype: Dtype,
    ) -> Self {
        Self {
            payload: Payload::new(owner, payload),
            dtype,
        }
    }

    /// Borrows the expected payload after checking the issuer and its representation.
    ///
    /// # Errors
    ///
    /// When the issuer differs or the payload has a different type.
    pub fn payload<T: Any + Send + Sync>(&self, owner: &HandleOwner) -> Result<&T, HandleError> {
        self.payload.get(owner)
    }

    /// The dtype of the column's values.
    #[must_use]
    pub const fn dtype(&self) -> &Dtype {
        &self.dtype
    }
}

/// A table open for metadata and block reads.
#[derive(Debug, Clone, Copy)]
pub enum TableRef<'a> {
    /// A materialized window of whole keys.
    WorkingWindow(&'a Table),
    /// A table stored in Parquet files and read in blocks.
    Stored(&'a ParquetTable),
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn handles_check_the_issuer_before_the_payload_representation() {
        let issuing = HandleOwner::new();
        let same = issuing.clone();
        let other = HandleOwner::new();
        let another = HandleOwner::default();
        let frame = Frame::with_payload(&issuing, 41_u32);

        assert_eq!(frame.payload::<u32>(&same), Ok(&41));
        assert_eq!(frame.payload::<u32>(&other), Err(HandleError::ForeignOwner));
        assert_eq!(
            frame.payload::<String>(&another),
            Err(HandleError::ForeignOwner)
        );
        assert_eq!(
            frame.payload::<String>(&issuing),
            Err(HandleError::WrongRepresentation)
        );
    }

    #[test]
    fn frame_cache_generations_compare_by_issued_identity() {
        let owner = HandleOwner::new();
        let other = HandleOwner::new();
        let generation = FrameCacheGeneration::with_payload(&owner, 7_u32);

        assert_eq!(generation, generation.clone());
        assert_ne!(
            generation,
            FrameCacheGeneration::with_payload(&owner, 7_u32)
        );
        assert_ne!(
            generation,
            FrameCacheGeneration::with_payload(&other, 7_u32)
        );
        assert_eq!(generation.payload::<u32>(&owner), Ok(&7));
        assert_eq!(
            generation.payload::<u32>(&other),
            Err(HandleError::ForeignOwner)
        );
    }

    #[test]
    fn neutral_metadata_is_available_without_opening_a_payload() {
        let owner = HandleOwner::default();
        let rows = WorkingRows::with_payload(&owner, vec![10_u16, 20], 4);
        let dtype = Dtype::List(Box::new(Dtype::Int8));
        let column = ConnectedColumn::with_payload(&owner, "backend column", dtype.clone());

        assert_eq!(rows.clone().estimated_bytes(), 4);
        assert_eq!(column.clone().dtype(), &dtype);
        assert_eq!(
            rows.payload::<Vec<u16>>(&owner).map(Vec::as_slice),
            Ok(&[10, 20][..])
        );
        assert_eq!(column.payload::<&str>(&owner), Ok(&"backend column"));
    }

    #[test]
    fn cloning_a_handle_shares_one_payload_until_the_last_handle_is_dropped() {
        struct Lease(Arc<AtomicUsize>);

        impl Drop for Lease {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        let owner = HandleOwner::new();
        let drops = Arc::new(AtomicUsize::new(0));
        let table = Table::with_payload(&owner, Lease(Arc::clone(&drops)));
        let copy = table.clone();
        assert!(std::ptr::eq(
            table.payload::<Lease>(&owner).expect("the first lease"),
            copy.payload::<Lease>(&owner).expect("the shared lease"),
        ));

        drop(table);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        drop(copy);
        assert_eq!(drops.load(Ordering::Relaxed), 1);
    }
}
