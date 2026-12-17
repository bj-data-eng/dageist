//! The holidays a business-day call is given: a list of dates, whatever the call follows.

use super::{Operand, Walker};
use dageist_catalog::Entry;
use dageist_catalog::allowed::{Inner, Representative, dtype_name};
use dageist_engine_contract::Dtype;

impl Walker<'_> {
    /// What Polars says of the holidays among `arguments`, where `entry` takes them and they are
    /// not a list of dates, in its words, or `None` where they are one or the walk does not know
    /// what they are: Polars refuses any other dtype at schema resolution, a numeric literal
    /// without an explicit dtype, a null and a dtype with no class of the tables among them,
    /// whatever the rows and whatever the call follows, where the tables, which hold the dtypes of
    /// the receiver and of the holidays together, do not cover a receiver that is a numeric literal
    /// without an explicit dtype.
    pub(super) fn holidays_refused(
        &self,
        entry: &Entry,
        arguments: &[(String, Operand)],
    ) -> Option<String> {
        if !entry
            .parameters()
            .iter()
            .any(|parameter| parameter.name() == "holidays")
        {
            return None;
        }
        let (_, holidays) = arguments.iter().find(|(name, _)| name == "holidays")?;
        let got = if holidays.literal_without_dtype.is_some() || holidays.dynamic {
            "a literal without an explicit dtype".to_owned()
        } else if let Some(at) = holidays.full {
            let dtype = &self.fulls[at.0];
            if *dtype == Dtype::List(Box::new(Dtype::Date)) {
                return None;
            }
            dtype_name(dtype)
        } else {
            match holidays.dtype? {
                Representative::List(Inner::Date) => return None,
                class => self
                    .dtype_given(holidays)
                    .map_or_else(|| class.class_name(), |dtype| dtype_name(&dtype)),
            }
        };
        Some(format!(
            "dtype of holidays list must be List(Date), got {got} instead"
        ))
    }
}
