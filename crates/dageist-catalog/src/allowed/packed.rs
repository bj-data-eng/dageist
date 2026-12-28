//! The packed copy of the tables that the library embeds: its layout, and reading it where it
//! lies.
//!
//! The build script writes it with `pack`. The library reads it with [`Packed`], which copies no
//! section of it.
//!
//! The bytes are a count of sections, the offset and the length of each, and the sections. Every
//! number is little-endian. A string is written once, and the other sections name it by its
//! index. So is an outcome, which a cell of a row names in two bytes. A row holds a cell for each
//! receiver or argument, or for each context, so that a lookup reads one cell of one row. Equal
//! rows, cells and lists of options are written once.

use super::context::Context;
use super::dtype::Representative;
use super::text_form;

/// The columns of a row of the dtype table: no class, and then every class.
pub(crate) const CLASS_COLUMNS: usize = 1 + Representative::ALL.len();

/// The cell of a row that holds nothing.
pub(crate) const NOTHING: u16 = u16::MAX;

/// The column of a class in a row of the dtype table, and the number by which an option group
/// names its receiver.
pub(crate) fn column(class: Option<Representative>) -> usize {
    text_form::class_order(class)
}

pub(crate) const STRINGS: usize = 0;
pub(crate) const OUTCOMES: usize = 1;
pub(crate) const DTYPE_ROWS: usize = 2;
pub(crate) const DTYPE_BLOCKS: usize = 3;
pub(crate) const CONTEXT_CELLS: usize = 4;
pub(crate) const CONTEXT_ROWS: usize = 5;
pub(crate) const CONTEXT_BLOCKS: usize = 6;
pub(crate) const OPTION_LISTS: usize = 7;
pub(crate) const OPTION_GROUPS: usize = 8;
pub(crate) const COUNT_CELLS: usize = 9;
pub(crate) const SECTIONS: usize = 10;

fn u16_at(bytes: &[u8], index: usize) -> u16 {
    let at = 2 * index;
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], offset: usize) -> usize {
    let mut four = [0; 4];
    four.copy_from_slice(&bytes[offset..offset + 4]);
    usize::try_from(u32::from_le_bytes(four)).expect("an index fits in memory")
}

/// A block of the dtype table: the combinations of one entry and parameter.
pub(crate) struct DtypeBlock<'a> {
    pub entry: &'a str,
    pub parameter: &'a str,
    rows: &'a [u8],
}

impl DtypeBlock<'_> {
    /// The row of the receiver in the column `receiver`, if the block has one.
    pub(crate) fn row(&self, receiver: usize) -> Option<usize> {
        let row = u16_at(self.rows, receiver);
        (row != NOTHING).then_some(usize::from(row))
    }
}

/// The cell of the context table for an entry in a context.
pub(crate) struct ContextEnds {
    /// The names of the rules that govern it, `,` between two, or `-`.
    pub rules: usize,
    pub continues: usize,
    pub ends: usize,
}

/// The packed copy of the tables, read where it lies.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Packed<'a> {
    sections: [&'a [u8]; SECTIONS],
}

impl<'a> Packed<'a> {
    /// The tables that `bytes` hold.
    ///
    /// # Panics
    ///
    /// Where `bytes` are not what [`pack`] gives.
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        assert_eq!(u32_at(bytes, 0), SECTIONS, "the sections of the tables");
        let sections = std::array::from_fn(|section| {
            let offset = u32_at(bytes, 4 + 8 * section);
            let length = u32_at(bytes, 8 + 8 * section);
            &bytes[offset..offset + length]
        });
        Self { sections }
    }

    /// The string of the index `index`.
    pub(crate) fn string(&self, index: usize) -> &'a str {
        let strings = self.sections[STRINGS];
        let count = u32_at(strings, 0);
        let end = |index: usize| u32_at(strings, 4 + 4 * index);
        let start = if index == 0 { 0 } else { end(index - 1) };
        let held = &strings[4 + 4 * count..];
        std::str::from_utf8(&held[start..end(index)]).expect("the strings are text")
    }

    /// How many distinct outcomes the tables hold.
    pub(crate) fn outcomes(&self) -> usize {
        self.sections[OUTCOMES].len() / 4
    }

    /// The text of the outcome `outcome`.
    pub(crate) fn outcome(&self, outcome: usize) -> &'a str {
        self.string(u32_at(self.sections[OUTCOMES], 4 * outcome))
    }

    /// How many blocks the dtype table has.
    pub(crate) fn dtype_blocks(&self) -> usize {
        self.sections[DTYPE_BLOCKS].len() / (8 + 2 * CLASS_COLUMNS)
    }

    pub(crate) fn dtype_block(&self, block: usize) -> DtypeBlock<'a> {
        let size = 8 + 2 * CLASS_COLUMNS;
        let held = &self.sections[DTYPE_BLOCKS][block * size..(block + 1) * size];
        DtypeBlock {
            entry: self.string(u32_at(held, 0)),
            parameter: self.string(u32_at(held, 4)),
            rows: &held[8..],
        }
    }

    /// The outcome of the row `row` of the dtype table in the column `argument`, if it has one.
    pub(crate) fn dtype_cell(&self, row: usize, argument: usize) -> Option<usize> {
        let cell = u16_at(self.sections[DTYPE_ROWS], row * CLASS_COLUMNS + argument);
        (cell != NOTHING).then_some(usize::from(cell))
    }

    /// How many blocks the context table has: one for each entry in a form.
    pub(crate) fn context_blocks(&self) -> usize {
        self.sections[CONTEXT_BLOCKS].len() / 8
    }

    /// The entry, with its form, of the block `block` and the row that holds its cells.
    pub(crate) fn context_block(&self, block: usize) -> (&'a str, usize) {
        let held = self.sections[CONTEXT_BLOCKS];
        (
            self.string(u32_at(held, 8 * block)),
            u32_at(held, 8 * block + 4),
        )
    }

    /// How many distinct cells the context table holds.
    pub(crate) fn context_cells(&self) -> usize {
        self.sections[CONTEXT_CELLS].len() / 8
    }

    /// The cell of the row `row` of the context table for the context of the index `context`, if
    /// it has one.
    pub(crate) fn context_cell(&self, row: usize, context: usize) -> Option<usize> {
        let index = row * Context::all().len() + context;
        let cell = u16_at(self.sections[CONTEXT_ROWS], index);
        (cell != NOTHING).then_some(usize::from(cell))
    }

    pub(crate) fn context_ends(&self, cell: usize) -> ContextEnds {
        let held = &self.sections[CONTEXT_CELLS][8 * cell..8 * cell + 8];
        ContextEnds {
            rules: u32_at(held, 0),
            continues: usize::from(u16_at(held, 2)),
            ends: usize::from(u16_at(held, 3)),
        }
    }

    /// How many groups the option table has: one for each entry and receiver.
    pub(crate) fn option_groups(&self) -> usize {
        self.sections[OPTION_GROUPS].len() / 12
    }

    /// The entry of the group `group`, the column of its receiver and its list of options.
    pub(crate) fn option_group(&self, group: usize) -> (&'a str, usize, usize) {
        let held = self.sections[OPTION_GROUPS];
        (
            self.string(u32_at(held, 12 * group)),
            u32_at(held, 12 * group + 4),
            u32_at(held, 12 * group + 8),
        )
    }

    /// The settings of the list `list`, each as the string of its options and its outcome.
    pub(crate) fn option_list(&self, list: usize) -> impl Iterator<Item = (&'a str, usize)> {
        let held = self.sections[OPTION_LISTS];
        let count = u32_at(held, 0);
        let start = |list: usize| u32_at(held, 4 + 4 * list);
        let options = &held[4 + 4 * (count + 1)..];
        let packed = *self;
        (start(list)..start(list + 1)).map(move |at| {
            let option = &options[6 * at..6 * at + 6];
            (
                packed.string(u32_at(option, 0)),
                usize::from(u16_at(option, 2)),
            )
        })
    }

    /// Each combination of the table of counts: the index of its context and of its result
    /// length, and its outcome.
    pub(crate) fn counts(&self) -> impl Iterator<Item = (usize, usize, usize)> {
        let held = self.sections[COUNT_CELLS];
        (0..held.len() / 8).map(move |at| {
            let cell = &held[8 * at..8 * at + 8];
            (
                usize::from(u16_at(cell, 0)),
                usize::from(u16_at(cell, 1)),
                u32_at(cell, 4),
            )
        })
    }
}
