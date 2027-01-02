//! O(1)-validated IBSL v1 table reader and writer traits for compiled app code (LLP 1279 D1, D4).
//!
//! Exact validates and seals each table once when it is made; a call checks only header framing,
//! schema hash, row stride, and section bounds via [`exact_slab::Header::open`].

use crate::abi;
use core::marker::PhantomData;
pub use exact_slab::{is_null, read_bool, read_f64, RowSink};

pub const ERR_PANIC: i32 = -1;
pub const ERR_INVALID: i32 = -2;
pub const ERR_TABLE: i32 = -3;
pub const ERR_UTF8: i32 = -4;

/// Generated for every flat Contract record type in `exact_types`.
///
/// # Safety
/// Implementors must ensure `ROW_STRIDE`, `SCHEMA_ID`, `HAS_NULL_MASK`, `row`, `str_bytes`,
/// and `write_row` match the IBSL v1 layout produced by Exact for this record type.
pub unsafe trait Row: Sized {
    const NAME: &'static str;
    const SCHEMA_ID: u64;
    const ROW_STRIDE: usize;
    const HAS_NULL_MASK: bool;

    type Ref<'a>;

    /// # Safety
    /// `row_bytes` must be `Self::ROW_STRIDE` bytes from a valid IBSL v1 table whose string `pool`
    /// is valid UTF-8 and whose string spans lie on UTF-8 boundaries in `pool`.
    unsafe fn row<'a>(row_bytes: &'a [u8], pool: &'a [u8]) -> Self::Ref<'a>;

    /// Copies one borrowed row view into an owned `Self` record.
    fn to_owned(row: Self::Ref<'_>) -> Self;

    /// UTF-8 byte length of every non-null string column in this row.
    fn str_bytes(&self) -> usize;

    /// Writes this row's columns into an IBSL v1 row sink.
    fn write_row<S: RowSink>(&self, sink: &mut S) -> Result<(), &'static str>;
}

/// Zero-copy typed view of an IBSL v1 table borrowing its backing slice for the call or turn.
///
/// ```compile_fail
/// use exact_app::slab::{Row, RowSink, Rows};
/// use std::cell::RefCell;
///
/// struct Order;
/// unsafe impl Row for Order {
///     const NAME: &'static str = "Order";
///     const SCHEMA_ID: u64 = 1;
///     const ROW_STRIDE: usize = 8;
///     const HAS_NULL_MASK: bool = false;
///     type Ref<'a> = f64;
///     unsafe fn row<'a>(row_bytes: &'a [u8], _: &'a [u8]) -> f64 {
///         exact_app::slab::read_f64(row_bytes, 0)
///     }
///     fn to_owned(_: f64) -> Self { Order }
///     fn str_bytes(&self) -> usize { 0 }
///     fn write_row<S: RowSink>(&self, _: &mut S) -> Result<(), &'static str> { Ok(()) }
/// }
///
/// thread_local! {
///     static KEPT: RefCell<Option<Rows<'static, Order>>> = const { RefCell::new(None) };
/// }
///
/// fn stash(orders: Rows<'_, Order>) {
///     KEPT.with(|slot| *slot.borrow_mut() = Some(orders));
/// }
/// ```
///
/// Safe code cannot construct `&str` from unchecked bytes via `Rows::open` or `read_str`:
///
/// ```compile_fail
/// let _ = exact_app::slab::read_str(&[0, 0, 0, 0, 2, 0, 0, 0], &[0xff, 0xfe], 0);
/// ```
///
/// ```compile_fail
/// use exact_app::slab::{Row, RowSink, Rows};
/// struct S;
/// unsafe impl Row for S {
///     const NAME: &'static str = "S";
///     const SCHEMA_ID: u64 = 1;
///     const ROW_STRIDE: usize = 8;
///     const HAS_NULL_MASK: bool = false;
///     type Ref<'a> = ();
///     unsafe fn row<'a>(_: &'a [u8], _: &'a [u8]) {}
///     fn to_owned(_: ()) -> Self { S }
///     fn str_bytes(&self) -> usize { 0 }
///     fn write_row<S: RowSink>(&self, _: &mut S) -> Result<(), &'static str> { Ok(()) }
/// }
/// let _ = Rows::<S>::open(&[]);
/// ```
pub struct Rows<'a, R: Row> {
    rows: &'a [u8],
    pool: &'a [u8],
    row_count: usize,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Row> Clone for Rows<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: Row> Copy for Rows<'_, R> {}

impl<'a, R: Row> Rows<'a, R> {
    /// # Safety
    /// `bytes` must have been produced by Exact's IBSL v1 encoder so its string pool is valid
    /// UTF-8 and every non-null string column span lies on UTF-8 boundaries in the pool.
    pub unsafe fn open(bytes: &'a [u8]) -> Result<Self, &'static str> {
        let h = exact_slab::Header::open(bytes, R::SCHEMA_ID, R::ROW_STRIDE, R::HAS_NULL_MASK)?;
        Ok(Self {
            rows: &bytes[h.rows_offset..h.pool_offset],
            pool: &bytes[h.pool_offset..h.pool_end],
            row_count: h.row_count,
            _marker: PhantomData,
        })
    }

    /// # Safety
    /// `rows` must have length `row_count * R::ROW_STRIDE`, `pool` must be valid UTF-8, and
    /// every non-null string span in `rows` must lie on UTF-8 boundaries in `pool`.
    #[inline]
    pub(crate) unsafe fn from_parts(rows: &'a [u8], pool: &'a [u8], row_count: usize) -> Self {
        Self {
            rows,
            pool,
            row_count,
            _marker: PhantomData,
        }
    }

    /// # Safety
    /// `view.bytes` must reference readable immutable IBSL v1 bytes produced by Exact's encoder
    /// for lifetime `'a`.
    #[inline]
    pub unsafe fn open_direct(view: &'a abi::View) -> Result<Self, i32> {
        if view.bytes.length < exact_slab::SLAB_HEADER_BYTES || view.bytes.data.is_null() {
            return Err(ERR_TABLE);
        }
        let slice = unsafe { core::slice::from_raw_parts(view.bytes.data, view.bytes.length) };
        unsafe { Self::open(slice) }.map_err(|_| ERR_TABLE)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.row_count
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.row_count == 0
    }

    #[inline]
    pub fn get(&self, index: usize) -> Option<R::Ref<'a>> {
        if index >= self.row_count {
            return None;
        }
        let start = index * R::ROW_STRIDE;
        // SAFETY: `self` was opened from a host-encoded IBSL table with verified row bounds.
        Some(unsafe { R::row(&self.rows[start..start + R::ROW_STRIDE], self.pool) })
    }

    #[inline]
    pub fn iter(&self) -> RowsIter<'a, R> {
        RowsIter {
            rows: *self,
            index: 0,
        }
    }
}

pub struct RowsIter<'a, R: Row> {
    rows: Rows<'a, R>,
    index: usize,
}

impl<'a, R: Row> Iterator for RowsIter<'a, R> {
    type Item = R::Ref<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let item = self.rows.get(self.index)?;
        self.index += 1;
        Some(item)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.rows.row_count - self.index;
        (rem, Some(rem))
    }
}

impl<R: Row> ExactSizeIterator for RowsIter<'_, R> {}

impl<'a, R: Row> IntoIterator for Rows<'a, R> {
    type Item = R::Ref<'a>;
    type IntoIter = RowsIter<'a, R>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, R: Row> IntoIterator for &Rows<'a, R> {
    type Item = R::Ref<'a>;
    type IntoIter = RowsIter<'a, R>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// # Safety
/// `bytes` must reference readable memory for `bytes.length` bytes for lifetime `'a`.
#[inline]
pub unsafe fn read_str_arg<'a>(bytes: &'a abi::Bytes) -> Result<&'a str, i32> {
    let slice = unsafe { read_bytes_arg(bytes) }?;
    core::str::from_utf8(slice).map_err(|_| ERR_UTF8)
}

/// # Safety
/// The byte range must remain readable throughout the direct call.
pub unsafe fn read_bytes_arg(bytes: &abi::Bytes) -> Result<&[u8], i32> {
    if bytes.length == 0 {
        return Ok(&[]);
    }
    if bytes.data.is_null() {
        return Err(ERR_INVALID);
    }
    Ok(unsafe { core::slice::from_raw_parts(bytes.data, bytes.length) })
}

/// Converts an owned UTF-8 `String` into an `abi::View` owned by Exact until `drop_view`.
#[inline]
pub fn string_into_direct_view(text: String) -> abi::View {
    bytes_into_direct_view(text.into_bytes())
}

pub fn bytes_into_direct_view(text: Vec<u8>) -> abi::View {
    if text.is_empty() {
        return abi::View {
            handle: 0,
            bytes: abi::Bytes {
                data: core::ptr::null(),
                length: 0,
            },
        };
    }
    let buf = std::sync::Arc::new(crate::table::SlabBuf::from_raw_bytes(text));
    crate::table::into_raw_view(buf)
}

/// # Safety
/// `pool` must be valid UTF-8 and the `(start, len)` span at `row[offset..offset + 8]` must lie
/// on UTF-8 character boundaries in `pool`.
#[inline]
pub unsafe fn read_str<'a>(row: &[u8], pool: &'a [u8], offset: usize) -> &'a str {
    let (start, end) =
        exact_slab::read_str_range(row, offset).expect("table string range overflow");
    let slice = pool
        .get(start..end)
        .expect("table string range out of bounds");
    // SAFETY: caller guarantees `pool` is valid UTF-8 and `(start, end)` are char boundaries.
    unsafe { core::str::from_utf8_unchecked(slice) }
}

#[cfg(test)]
#[path = "slab_tests.rs"]
mod tests;
