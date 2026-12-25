//! The checks of a step that puts several tables together, `concat` or `union`.

use super::arguments::option_words;
use super::{Walker, schema_of_the_table};
use crate::document::model::admitted_entry;
use dageist_catalog::allowed::{forbids_concat, forbids_conversion};
use dageist_engine_contract::{EngineError, Schema, Segment, Value};

impl Walker<'_> {
    /// `concat` and `union` put the table of the step before the tables of `items`, and the rules
    /// judge the columns of them all. With no table in `items` Python gives the table of the
    /// step back, and no rule reads the tables. `strict` is a form the catalogue omits, refused
    /// whatever the tables.
    pub(super) fn tables_put_together(&mut self) -> Result<(), EngineError> {
        if !matches!(self.step.entry_id(), "polars.concat" | "polars.union") {
            return Ok(());
        }
        self.strict_is_omitted();
        let Some(Value::List(items)) = self.step.argument("items") else {
            return Ok(());
        };
        let parameter = Segment::Parameter("items".to_owned());
        let mut others = Vec::with_capacity(items.len());
        for item in items {
            let Some(schema) = schema_of_the_table(Some(item), self.inputs)? else {
                self.path = vec![parameter];
                self.blind("the schema of a connected table is not known");
                self.path.clear();
                return Ok(());
            };
            others.push(schema);
        }
        let how = match self.step.argument("how") {
            Some(Value::Choice(word)) => word.as_str(),
            _ => "vertical",
        };
        let tables: Vec<&Schema> = std::iter::once(self.source).chain(&others).collect();
        let Some(found) = forbids_concat(how, &tables) else {
            return Ok(());
        };
        // The table of the step is no item of `items`.
        let mut location = vec![parameter];
        location.extend(found.table.checked_sub(1).map(Segment::Item));
        match found.column {
            Some(column) => self.refuse_rule_of_a_column(location, found.refused, &column),
            None => self.refuse_rule(location, found.refused),
        }
        Ok(())
    }

    fn strict_is_omitted(&mut self) {
        let (words, _) = option_words(self.step, admitted_entry(self.step));
        let words: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        let entry = self.step.entry_id();
        if let Some(refused) = forbids_conversion(entry, &[], &[], &[], &words, &[], None) {
            self.refuse_rule(vec![Segment::Parameter("strict".to_owned())], refused);
        }
    }
}
