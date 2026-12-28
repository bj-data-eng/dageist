//! The categories of the `Categorical` and `Enum` dtypes.
//!
//! Polars tells two `Categorical` dtypes apart by the name, the namespace and the physical dtype
//! of their categories, and two `Enum` dtypes by their categories in order. It finds no supertype
//! of two dtypes that differ in them.

use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::limits::{MAX_WALKED_CATEGORIES, MAX_WALKED_CATEGORY_BYTES};
use crate::types::Dtype;

/// The unsigned integer that holds the codes of a `Categorical` or an `Enum`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CategoricalPhysical {
    /// `UInt8`.
    UInt8,
    /// `UInt16`.
    UInt16,
    /// `UInt32`.
    UInt32,
}

impl CategoricalPhysical {
    /// The physical dtype Polars gives an `Enum` of `count` categories: the smallest that holds
    /// each code.
    #[must_use]
    pub const fn of_count(count: usize) -> Self {
        if count <= u8::MAX as usize {
            Self::UInt8
        } else if count <= u16::MAX as usize {
            Self::UInt16
        } else {
            Self::UInt32
        }
    }

    /// The dtype of the codes.
    #[must_use]
    pub const fn dtype(self) -> Dtype {
        match self {
            Self::UInt8 => Dtype::UInt8,
            Self::UInt16 => Dtype::UInt16,
            Self::UInt32 => Dtype::UInt32,
        }
    }
}

/// The categories of a `Categorical`, as Polars' `Categories` names them. Polars' global
/// categories have an empty name and namespace and a physical dtype of `UInt32`.
// The categories are held behind one pointer, so that a `Dtype` is no larger for them than for
// its other parameters. The global categories are `None`, and `new` gives `None` for their name,
// namespace and physical dtype, so that equal categories are held in one way.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Categories(Option<Arc<Named>>);

#[derive(Debug, PartialEq, Eq, Hash)]
struct Named {
    name: String,
    namespace: String,
    physical: CategoricalPhysical,
}

impl Categories {
    /// The categories named `name` in `namespace`.
    pub fn new(
        name: impl Into<String>,
        namespace: impl Into<String>,
        physical: CategoricalPhysical,
    ) -> Self {
        let name = name.into();
        let namespace = namespace.into();
        let global =
            name.is_empty() && namespace.is_empty() && physical == CategoricalPhysical::UInt32;
        Self((!global).then(|| {
            Arc::new(Named {
                name,
                namespace,
                physical,
            })
        }))
    }

    /// Polars' global categories, which `pl.Categorical` without an argument has.
    #[must_use]
    pub const fn global() -> Self {
        Self(None)
    }

    /// Whether these are the global categories.
    #[must_use]
    pub const fn is_global(&self) -> bool {
        self.0.is_none()
    }

    /// The name of the categories.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.as_deref().map_or("", |named| &named.name)
    }

    /// The namespace of the categories.
    #[must_use]
    pub fn namespace(&self) -> &str {
        self.0.as_deref().map_or("", |named| &named.namespace)
    }

    /// The dtype of the codes.
    #[must_use]
    pub fn physical(&self) -> CategoricalPhysical {
        self.0
            .as_deref()
            .map_or(CategoricalPhysical::UInt32, |named| named.physical)
    }
}

/// The categories of an `Enum`, in order.
///
/// The engine lists the categories of a column up to [`MAX_WALKED_CATEGORIES`] categories of
/// [`MAX_WALKED_CATEGORY_BYTES`] bytes in all, and gives the count and a digest of a column of
/// more, so that a message stays small. Two `Enum`s have the same categories where the counts
/// and the digests are equal, listed or not.
#[derive(Debug, Clone)]
pub struct EnumCategories(Held);

#[derive(Debug, Clone)]
enum Held {
    Listed(Arc<[String]>),
    // The digest is behind a pointer for the same reason as the categories of a `Categorical`.
    Unlisted { count: usize, digest: Box<[u8; 32]> },
}

impl EnumCategories {
    /// The categories `categories`, listed.
    #[must_use]
    pub fn listed_of(categories: Vec<String>) -> Self {
        Self(Held::Listed(categories.into()))
    }

    /// The categories of a column that has too many to list: their count, and the digest that
    /// [`digest_of`](Self::digest_of) gives of them.
    #[must_use]
    pub fn unlisted(count: usize, digest: [u8; 32]) -> Self {
        Self(Held::Unlisted {
            count,
            digest: Box::new(digest),
        })
    }

    /// The categories of a column, listed where they are within the bounds of a message and by
    /// their count and digest otherwise.
    #[must_use]
    pub fn of_column<'a>(categories: impl ExactSizeIterator<Item = &'a str> + Clone) -> Self {
        let count = categories.len();
        if is_within_the_bounds(count, categories.clone()) {
            Self::listed_of(categories.map(str::to_owned).collect())
        } else {
            Self::unlisted(count, Self::digest_of(categories))
        }
    }

    /// The digest of the categories `categories`: each by the length of its bytes and its
    /// bytes, in order.
    #[must_use]
    pub fn digest_of<'a>(categories: impl Iterator<Item = &'a str>) -> [u8; 32] {
        let mut digest = Sha256::new();
        for category in categories {
            digest.update((category.len() as u64).to_le_bytes());
            digest.update(category.as_bytes());
        }
        digest.finalize().into()
    }

    /// How many categories there are.
    #[must_use]
    pub fn count(&self) -> usize {
        match &self.0 {
            Held::Listed(categories) => categories.len(),
            Held::Unlisted { count, .. } => *count,
        }
    }

    /// The dtype of the codes.
    #[must_use]
    pub fn physical(&self) -> CategoricalPhysical {
        CategoricalPhysical::of_count(self.count())
    }

    /// The categories, where they are listed.
    #[must_use]
    pub fn listed(&self) -> Option<&[String]> {
        match &self.0 {
            Held::Listed(categories) => Some(categories),
            Held::Unlisted { .. } => None,
        }
    }

    /// The categories, where the walk judges a literal by them: listed, and within the bounds of
    /// a column's. A literal beside more is left to Polars, whether they are listed or not, so
    /// that a dtype a document names is judged as the dtype a column has.
    #[must_use]
    pub fn walked(&self) -> Option<&[String]> {
        self.listed().filter(|categories| {
            is_within_the_bounds(categories.len(), categories.iter().map(String::as_str))
        })
    }

    /// The count and the digest, where the categories are not listed.
    #[must_use]
    pub const fn count_and_digest(&self) -> Option<(usize, [u8; 32])> {
        match &self.0 {
            Held::Listed(_) => None,
            Held::Unlisted { count, digest } => Some((*count, **digest)),
        }
    }

    fn digest(&self) -> [u8; 32] {
        match &self.0 {
            Held::Listed(categories) => Self::digest_of(categories.iter().map(String::as_str)),
            Held::Unlisted { digest, .. } => **digest,
        }
    }
}

fn is_within_the_bounds<'a>(count: usize, categories: impl Iterator<Item = &'a str>) -> bool {
    count <= MAX_WALKED_CATEGORIES
        && categories.map(str::len).sum::<usize>() <= MAX_WALKED_CATEGORY_BYTES
}

impl PartialEq for EnumCategories {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Held::Listed(one), Held::Listed(two)) => one == two,
            _ => self.count() == other.count() && self.digest() == other.digest(),
        }
    }
}

impl Eq for EnumCategories {}

#[cfg(test)]
mod tests {
    use super::{CategoricalPhysical, Categories, EnumCategories};
    use crate::limits::{MAX_WALKED_CATEGORIES, MAX_WALKED_CATEGORY_BYTES};

    fn numbered(count: usize) -> Vec<String> {
        (0..count).map(|at| at.to_string()).collect()
    }

    fn of_column(categories: &[String]) -> EnumCategories {
        EnumCategories::of_column(categories.iter().map(String::as_str))
    }

    #[test]
    fn the_physical_dtype_is_the_smallest_that_holds_each_code() {
        for (count, physical) in [
            (0, CategoricalPhysical::UInt8),
            (255, CategoricalPhysical::UInt8),
            (256, CategoricalPhysical::UInt16),
            (65_535, CategoricalPhysical::UInt16),
            (65_536, CategoricalPhysical::UInt32),
        ] {
            assert_eq!(CategoricalPhysical::of_count(count), physical, "{count}");
        }
    }

    #[test]
    fn the_global_categories_are_one_however_they_are_built() {
        let global = Categories::new("", "", CategoricalPhysical::UInt32);
        assert_eq!(global, Categories::global());
        assert!(global.is_global());
        assert_eq!(global.name(), "");
        assert_eq!(global.namespace(), "");
        assert_eq!(global.physical(), CategoricalPhysical::UInt32);
        for (name, namespace, physical) in [
            ("n", "", CategoricalPhysical::UInt32),
            ("", "s", CategoricalPhysical::UInt32),
            ("", "", CategoricalPhysical::UInt8),
        ] {
            let other = Categories::new(name, namespace, physical);
            assert!(!other.is_global(), "{name:?} {namespace:?} {physical:?}");
            assert_ne!(other, Categories::global());
            assert_eq!(other.name(), name);
            assert_eq!(other.namespace(), namespace);
            assert_eq!(other.physical(), physical);
        }
    }

    #[test]
    fn a_column_lists_its_categories_up_to_the_bounds() {
        let most = numbered(MAX_WALKED_CATEGORIES);
        assert_eq!(of_column(&most).walked(), Some(most.as_slice()));
        let one_more = numbered(MAX_WALKED_CATEGORIES + 1);
        assert_eq!(of_column(&one_more).listed(), None);
        assert_eq!(of_column(&one_more).count(), MAX_WALKED_CATEGORIES + 1);
        // The bytes of the categories bound them too.
        let long = vec!["a".repeat(MAX_WALKED_CATEGORY_BYTES)];
        assert_eq!(of_column(&long).walked(), Some(long.as_slice()));
        let longer = vec!["a".repeat(MAX_WALKED_CATEGORY_BYTES), "b".to_owned()];
        assert_eq!(of_column(&longer).listed(), None);
        // A dtype a document names lists all of them, and the walk reads none past the bounds.
        let named = EnumCategories::listed_of(one_more.clone());
        assert_eq!(named.listed(), Some(one_more.as_slice()));
        assert_eq!(named.walked(), None);
    }

    #[test]
    fn categories_are_the_same_listed_or_not() {
        let categories = numbered(MAX_WALKED_CATEGORIES + 1);
        let listed = EnumCategories::listed_of(categories.clone());
        assert_eq!(listed, of_column(&categories));
        let mut reversed = categories.clone();
        reversed.reverse();
        assert_ne!(of_column(&categories), of_column(&reversed));
        // The digest tells where one category ends.
        let split = |words: &[&str]| {
            EnumCategories::unlisted(2, EnumCategories::digest_of(words.iter().copied()))
        };
        assert_ne!(split(&["ab", "c"]), split(&["a", "bc"]));
    }
}
