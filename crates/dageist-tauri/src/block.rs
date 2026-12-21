//! The frame that a block of a table travels in.
//!
//! The engine writes a block as the bytes of an Arrow IPC stream. Every cell is the string that
//! Polars writes for the value, such as `2026-03-02`, `1d 7h 25m` or `[1, 2]`. A null is a missing
//! cell. The view shows these strings as they are.
//!
//! The view also shows the number of each row and a report of the block. The host writes both as
//! strings, with the functions of [`crate::figures`]. The view measures the time that it waited
//! for a block and writes that one figure itself. The dtype of a value is outside the block, so
//! each column says whether it is numeric, and the view aligns the column by that.
//!
//! A frame puts the number of each row and the report in front of the Arrow bytes:
//!
//! 1. Four bytes give the length of the header as a big-endian unsigned 32-bit integer.
//! 2. The header is UTF-8 JSON, an object of the fields of [`Header`] and no other field.
//! 3. The Arrow IPC stream follows, to the end of the frame.
//!
//! The stream holds the columns that the request names, in the order of the request. If the
//! request names no column, the stream holds every column. Each column is a string column.
//!
//! In the header, `numbers` has one entry for each row that the block holds, and none for a row
//! beyond the end of the table. An entry counts from 1 and has a comma between groups of three
//! digits, such as `1,234`. The `report` is one line, such as
//! `140 rows × 17 columns · 38.2 KB · built in 6.2 ms`. The report gives the rows, the columns,
//! the size of the Arrow bytes and the time that the engine took to write them.
//!
//! The view reads a frame with `decodeBlock` in `ui/packages/host/src/decode-block.ts`, which
//! refuses a frame that is not a block of the columns asked for. The table commands in
//! [`crate::sample_table`] answer with this frame, and the bridge answers a block with
//! [`CONTENT_TYPE`].

use std::time::Duration;

use dageist_engine_contract::Block;
use serde::Serialize;

use crate::failure::ErrorView;
use crate::figures::{count, elapsed, quantity, size};

/// The content type of a frame, which the bridge answers a block with.
pub(crate) const CONTENT_TYPE: &str = "application/vnd.dageist.block";

/// What a frame says of its block.
#[derive(Debug, Serialize)]
struct Header {
    /// The number of each row of the block, counting from 1, as a string.
    numbers: Vec<String>,
    /// The block in a line: its rows and columns, the size of its Arrow bytes
    /// and the time the engine took to build them.
    report: String,
}

/// The frame of `block`, whose first row is the row at `offset` of the table and
/// which the engine took `built` to write.
pub(crate) fn frame(offset: usize, block: &Block, built: Duration) -> Result<Vec<u8>, ErrorView> {
    let arrow = block.ipc();
    let header = Header {
        numbers: (0..block.rows()).map(|at| count(offset + at + 1)).collect(),
        report: format!(
            "{} × {} · {} · built in {}",
            quantity(block.rows(), "row", "rows"),
            quantity(block.columns(), "column", "columns"),
            size(arrow.len()),
            elapsed(built),
        ),
    };
    let header = serde_json::to_vec(&header)
        .map_err(|error| ErrorView::new(format!("writing the block's header: {error}")))?;
    let length = u32::try_from(header.len())
        .map_err(|_too_long| ErrorView::new("the block's header is too long"))?;
    let mut frame = Vec::with_capacity(4 + header.len() + arrow.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&header);
    frame.extend_from_slice(arrow);
    Ok(frame)
}
