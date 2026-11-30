//! cgats::data: the dataset layer of `src/cmscgats.c`. Unit: cgats-dataset.
//!
//! The DATA_FORMAT labels live in `Table::data_format` and the DATA grid in `Table::data`. The grid holds
//! `(n_samples + 1) * (n_patches + 1)` cells, row by row, the size C allocates. A cell is `None` (C `NULL`) until it
//! is set. Labels and cells are C strings: a value keeps the bytes before its first NUL, as `AllocString` does.
//!
//! Lookups by patch and sample name, the `LABEL` table selection, enumeration and the real-valued setters, which use
//! the stream's `DoubleFormatter`, are here. `CookPointers` belongs to cgats-parser. Until that unit lands, a by-name
//! `SetData` on a table with no grid yet reaches the stub in [`It8::cook_pointers`].
//!
//! FIDELITY: a double is formatted with the C `snprintf` layout (`cfmt`). A cell gets 254 bytes, as `snprintf(Buff,
//! 255, ...)` leaves them.

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use super::keylist::is_available_on_list;
use super::numeric::parse_float_number;
use super::strings::{atoi, satoi, string_ptr};
use super::types::{It8, Table, DEFAULT_DBL_FORMAT, MAXID, MAXSTR};
use crate::cfmt::{truncate_snprintf, DblFormat};
use crate::error::strcasecmp;

/// C: `satob`. The binary text of `atoi(v)` read as an unsigned 32-bit value, with no leading zeros. `None` (C `NULL`)
/// and zero both give `"0"`. Negative values give their 32-bit two's complement. C returns a pointer to a static
/// buffer, so this returns the bytes.
pub fn satob(v: Option<&[u8]>) -> Vec<u8> {
    let Some(v) = v else {
        return b"0".to_vec();
    };
    // C: `x = atoi(v)` is the raw `atoi`, not `satoi`. Negative values wrap to unsigned.
    let mut x = atoi(v) as u32;
    if x == 0 {
        return b"0".to_vec();
    }
    let mut digits = Vec::new();
    while x != 0 {
        digits.push(b'0' + (x % 2) as u8);
        x /= 2;
    }
    digits.reverse();
    digits
}

/// C: `isspace` in the C locale.
fn is_c_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// One `%<max>s` conversion of `sscanf`: skip white space, then take up to `max` non-white bytes. `None` when no byte
/// is taken (a matching failure or end of input).
fn scan_word(s: &[u8], i: &mut usize, max: usize) -> Option<Vec<u8>> {
    while *i < s.len() && is_c_space(s[*i]) {
        *i += 1;
    }
    let start = *i;
    while *i < s.len() && *i - start < max && !is_c_space(s[*i]) {
        *i += 1;
    }
    if *i == start {
        None
    } else {
        Some(s[start..*i].to_vec())
    }
}

/// One `%u` conversion of `sscanf`: skip white space, an optional sign, then decimal digits. Overflow gives
/// `ULONG_MAX` (no negation), and the result keeps the low 32 bits, as glibc stores an `unsigned int`.
fn scan_uint(s: &[u8], i: &mut usize) -> Option<u32> {
    while *i < s.len() && is_c_space(s[*i]) {
        *i += 1;
    }
    let mut neg = false;
    match s.get(*i) {
        Some(b'-') => {
            neg = true;
            *i += 1;
        }
        Some(b'+') => *i += 1,
        _ => {}
    }
    let start = *i;
    let mut v: u64 = 0;
    let mut overflow = false;
    while let Some(&c) = s.get(*i) {
        if !c.is_ascii_digit() {
            break;
        }
        match v.checked_mul(10).and_then(|x| x.checked_add((c - b'0') as u64)) {
            Some(x) => v = x,
            None => overflow = true,
        }
        *i += 1;
    }
    if *i == start {
        return None;
    }
    let val = if overflow {
        u64::MAX
    } else if neg {
        v.wrapping_neg()
    } else {
        v
    };
    Some(val as u32)
}

/// C: `sscanf(cLabelFld, "%255s %u %255s", Label, &nTable, Type)` with all three fields required. Returns the
/// label, the table number and the type, or `None` when a field does not convert.
fn scan_label(cell: &[u8]) -> Option<(Vec<u8>, u32, Vec<u8>)> {
    let s = string_ptr(cell);
    let mut i = 0usize;
    let label = scan_word(s, &mut i, 255)?;
    let n = scan_uint(s, &mut i)?;
    let ty = scan_word(s, &mut i, 255)?;
    Some((label, n, ty))
}

/// The literal text of a formatter with no conversion. `%%` is a percent sign. A lone `%` is not literal, so this
/// returns `None` for it.
fn literal_format(fmt: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(fmt.len());
    let mut i = 0usize;
    while i < fmt.len() {
        if fmt[i] == b'%' {
            if fmt.get(i + 1) == Some(&b'%') {
                out.push(b'%');
                i += 2;
                continue;
            }
            return None;
        }
        out.push(fmt[i]);
        i += 1;
    }
    Some(out)
}

/// C: `snprintf(buf, n, formatter, v)` for a formatter that is a C string. Output is cut to `n - 1` bytes. A formatter
/// with one floating conversion is formatted, and one with no conversion prints its literal text, which C also
/// accepts. Any other formatter is undefined behaviour in C, and falls back to `%.10g` as in the lexer's `get_val`
/// (DIVERGENCE(cgats-lexer)).
pub fn format_with_formatter(formatter: &[u8], v: f64, n: usize) -> Vec<u8> {
    if let Some(sp) = core::str::from_utf8(formatter).ok().and_then(DblFormat::parse) {
        return sp.format(v, n);
    }
    if let Some(mut lit) = literal_format(formatter) {
        truncate_snprintf(&mut lit, n);
        return lit;
    }
    DblFormat::default_format().format(v, n)
}

impl It8 {
    /// C: `GetTable` for the `&self` paths: the current table, or `Tab[0]` for an out-of-range index.
    fn table_ro(&self) -> &Table {
        self.tables.get(self.n_table as usize).unwrap_or(&self.tables[0])
    }

    /// C: `AllocateDataSet`. Sizes the grid from `NUMBER_OF_FIELDS` and `NUMBER_OF_SETS`, and keeps an allocated grid.
    /// `n_samples` and `n_patches` are set from the properties even when the limits fail, as in C.
    pub fn allocate_data_set(&mut self) -> bool {
        let t = self.get_table();
        if self.tables[t].data.is_some() {
            return true;
        }
        let n_samples = satoi(self.get_property(b"NUMBER_OF_FIELDS"));
        let n_patches = satoi(self.get_property(b"NUMBER_OF_SETS"));
        self.tables[t].n_samples = n_samples;
        self.tables[t].n_patches = n_patches;

        if n_samples < 0
            || n_samples > 0x7ffe
            || n_patches < 0
            || n_patches > 0x7ffe
            || (n_patches as i64) * (n_samples as i64) > 200000
        {
            self.syn_error(b"AllocateDataSet: too much data");
            return false;
        }
        let len = (n_samples as usize + 1) * (n_patches as usize + 1);
        self.tables[t].data = Some(vec![None; len]);
        true
    }

    /// C: `SetDataFormat` (and the public `cmsIT8SetDataFormat`). Sets the label of column `n`. A `NULL` label stores
    /// `NULL` and returns `false`, as `AllocString(NULL)` does. C asserts `n >= 0` in the public wrapper. Here a
    /// negative `n` takes the same error path as an out-of-range one (DIVERGENCE(cgats-dataset)).
    pub fn set_data_format(&mut self, n: i32, label: Option<&[u8]>) -> bool {
        let t = self.get_table();
        if self.tables[t].data_format.is_none() && !self.allocate_data_format() {
            return false;
        }
        let n_samples = self.tables[t].n_samples;
        if n < 0 || n >= n_samples {
            return self.syn_error(b"Invalid or more than NUMBER_OF_FIELDS fields.");
        }
        let stored = label.map(|l| string_ptr(l).to_vec());
        let ok = stored.is_some();
        if let Some(cell) = self.tables[t].data_format.as_mut().and_then(|df| df.get_mut(n as usize)) {
            *cell = stored;
        }
        ok
    }

    /// C: `GetData`. The cell at `(row, col)`. `None` for an index outside the table, an unallocated grid, or an
    /// empty cell.
    ///
    /// DIVERGENCE(cgats-dataset): C indexes `Data` with the current `nSamples`. That can be larger than the size the
    /// grid was allocated with, when `NUMBER_OF_FIELDS` was added after the grid. C then reads past the array. Here
    /// the lookup gives `None`.
    pub fn get_data_row_col(&self, row: i32, col: i32) -> Option<&[u8]> {
        let t = self.table_ro();
        if row < 0 || row >= t.n_patches || col < 0 || col >= t.n_samples {
            return None;
        }
        let idx = row as usize * t.n_samples as usize + col as usize;
        t.data.as_ref()?.get(idx)?.as_deref()
    }

    /// C: `SetData`. Stores the bytes of `val` up to the first NUL at `(row, col)`. The grid is allocated on first use.
    /// `None` (C `NULL`) returns `false` and stores nothing, because `AllocString(NULL)` is `NULL`.
    ///
    /// DIVERGENCE(cgats-dataset): when the grid is smaller than `nSamples * nPatches`, as in the case described at
    /// [`It8::get_data_row_col`], C writes past the array. Here the call is a `SynError` and returns `false`.
    pub fn set_data_row_col(&mut self, row: i32, col: i32, val: Option<&[u8]>) -> bool {
        let t = self.get_table();
        if self.tables[t].data.is_none() && !self.allocate_data_set() {
            return false;
        }
        if self.tables[t].data.is_none() {
            return false;
        }
        let (n_patches, n_samples) = (self.tables[t].n_patches, self.tables[t].n_samples);
        if row >= n_patches || row < 0 {
            let m = format!("Patch {} out of range, there are {} patches", row, n_patches);
            return self.syn_error(m.as_bytes());
        }
        if col >= n_samples || col < 0 {
            let m = format!("Sample {} out of range, there are {} samples", col, n_samples);
            return self.syn_error(m.as_bytes());
        }
        let Some(val) = val else {
            return false;
        };
        let stored = string_ptr(val).to_vec();
        let idx = row as usize * n_samples as usize + col as usize;
        let done = match self.tables[t].data.as_mut().and_then(|d| d.get_mut(idx)) {
            Some(cell) => {
                *cell = Some(stored);
                true
            }
            None => false,
        };
        if done {
            return true;
        }
        let m = format!("Patch {} sample {} is outside the allocated data", row, col);
        self.syn_error(m.as_bytes())
    }

    /// C: `LocatePatch`. The first row whose sample-ID cell equals `c_patch`, ignoring ASCII case. `-1` when none does.
    pub fn locate_patch(&self, c_patch: &[u8]) -> i32 {
        let t = self.table_ro();
        for i in 0..t.n_patches {
            if let Some(data) = self.get_data_row_col(i, t.sample_id) {
                if strcasecmp(data, c_patch) == 0 {
                    return i;
                }
            }
        }
        -1
    }

    /// C: `LocateEmptyPatch`. The first row whose sample-ID cell is `NULL`. `-1` when none is.
    pub fn locate_empty_patch(&self) -> i32 {
        let t = self.table_ro();
        for i in 0..t.n_patches {
            if self.get_data_row_col(i, t.sample_id).is_none() {
                return i;
            }
        }
        -1
    }

    /// C: `LocateSample`. The first column whose label equals `c_sample`, ignoring ASCII case. `-1` when none does.
    pub fn locate_sample(&self, c_sample: &[u8]) -> i32 {
        let t = self.table_ro();
        for i in 0..t.n_samples {
            if let Some(fld) = self.get_data_format(i) {
                if strcasecmp(fld, c_sample) == 0 {
                    return i;
                }
            }
        }
        -1
    }

    /// C: `cmsIT8FindDataFormat`. The column of label `c_sample`, or `-1`.
    pub fn find_data_format(&self, c_sample: &[u8]) -> i32 {
        self.locate_sample(c_sample)
    }

    /// C: `cmsIT8GetData`. The cell of patch `c_patch` in column `c_sample`.
    pub fn get_data(&self, c_patch: &[u8], c_sample: &[u8]) -> Option<&[u8]> {
        let i_field = self.locate_sample(c_sample);
        if i_field < 0 {
            return None;
        }
        let i_set = self.locate_patch(c_patch);
        if i_set < 0 {
            return None;
        }
        self.get_data_row_col(i_set, i_field)
    }

    /// C: `cmsIT8SetData`. Stores `val` in the cell of patch `c_patch` and column `c_sample`. The `SAMPLE_ID` column
    /// takes the first empty row as the new patch. On a table with no grid yet, the formats and grid are allocated
    /// and `CookPointers` runs first.
    pub fn set_data(&mut self, c_patch: &[u8], c_sample: &[u8], val: Option<&[u8]>) -> bool {
        let t = self.get_table();
        let i_field = self.locate_sample(c_sample);
        if i_field < 0 {
            return false;
        }
        if self.tables[t].n_patches == 0 {
            if !self.allocate_data_format() {
                return false;
            }
            if !self.allocate_data_set() {
                return false;
            }
            self.cook_pointers();
        }
        let (i_set, i_field) = if strcasecmp(c_sample, b"SAMPLE_ID") == 0 {
            let i_set = self.locate_empty_patch();
            if i_set < 0 {
                let mut m = b"Couldn't add more patches '".to_vec();
                m.extend_from_slice(c_patch);
                m.extend_from_slice(b"'\n");
                return self.syn_error(&m);
            }
            (i_set, self.tables[t].sample_id)
        } else {
            let i_set = self.locate_patch(c_patch);
            if i_set < 0 {
                return false;
            }
            (i_set, i_field)
        };
        self.set_data_row_col(i_set, i_field, val)
    }

    /// C: `cmsIT8GetDataRowColDbl`. The cell parsed by `ParseFloatNumber`, or `0.0` when the cell is `NULL`.
    pub fn get_data_row_col_dbl(&self, row: i32, col: i32) -> f64 {
        parse_float_number(self.get_data_row_col(row, col))
    }

    /// C: `cmsIT8SetDataRowColDbl`. Formats `val` with the `DoubleFormatter` into 254 bytes, then stores it.
    pub fn set_data_row_col_dbl(&mut self, row: i32, col: i32, val: f64) -> bool {
        let buf = self.format_dbl(val, 255);
        self.set_data_row_col(row, col, Some(string_ptr(&buf)))
    }

    /// C: `cmsIT8GetDataDbl`. The cell of patch `c_patch` and column `c_sample`, parsed as a number. `0.0` when absent.
    pub fn get_data_dbl(&self, c_patch: &[u8], c_sample: &[u8]) -> f64 {
        parse_float_number(self.get_data(c_patch, c_sample))
    }

    /// C: `cmsIT8SetDataDbl`. Formats `val` with the `DoubleFormatter` into 254 bytes, then calls `cmsIT8SetData`.
    pub fn set_data_dbl(&mut self, c_patch: &[u8], c_sample: &[u8], val: f64) -> bool {
        let buf = self.format_dbl(val, 255);
        self.set_data(c_patch, c_sample, Some(string_ptr(&buf)))
    }

    /// C: `cmsIT8GetPatchName` with a `NULL` buffer. The sample-ID cell of row `n_patch`.
    pub fn get_patch_name(&self, n_patch: i32) -> Option<&[u8]> {
        let t = self.table_ro();
        self.get_data_row_col(n_patch, t.sample_id)
    }

    /// C: `cmsIT8GetPatchName` with a buffer. The same cell, cut to `MAXSTR - 1` bytes as `strncpy(buffer, ...)` does.
    pub fn get_patch_name_max(&self, n_patch: i32) -> Option<&[u8]> {
        self.get_patch_name(n_patch).map(|s| &s[..s.len().min(MAXSTR - 1)])
    }

    /// C: `cmsIT8GetPatchByName`. Same as [`It8::locate_patch`].
    pub fn get_patch_by_name(&self, c_patch: &[u8]) -> i32 {
        self.locate_patch(c_patch)
    }

    /// C: `cmsIT8TableCount`. The number of tables.
    pub fn table_count(&self) -> u32 {
        self.tables.len() as u32
    }

    /// C: `cmsIT8SetTableByLabel`. Reads the `LABEL` cell (or the column `c_field`, when given and not empty) of patch
    /// `c_set`, scans it as `"%255s %u %255s"`, and selects that table. `expected_type` (empty means none) must match
    /// the type word, compared without case. Returns the table, or `-1`.
    pub fn set_table_by_label(
        &mut self,
        c_set: &[u8],
        c_field: Option<&[u8]>,
        expected_type: Option<&[u8]>,
    ) -> i32 {
        let field = c_field.map(string_ptr).filter(|f| !f.is_empty()).unwrap_or(&b"LABEL"[..]);
        let Some(cell) = self.get_data(c_set, field).map(|c| c.to_vec()) else {
            return -1;
        };
        let Some((_label, n_table, ty)) = scan_label(&cell) else {
            return -1;
        };
        if let Some(expected) = expected_type.map(string_ptr).filter(|e| !e.is_empty()) {
            if strcasecmp(&ty, expected) != 0 {
                return -1;
            }
        }
        self.set_table(n_table)
    }

    /// C: `cmsIT8SetIndexColumn`. Makes column `c_sample` the sample-ID column of the current table.
    pub fn set_index_column(&mut self, c_sample: &[u8]) -> bool {
        let pos = self.locate_sample(c_sample);
        if pos == -1 {
            return false;
        }
        let t = self.get_table();
        self.tables[t].sample_id = pos;
        true
    }

    /// C: `cmsIT8DefineDblFormat`. Sets the formatter for real values. `None` gives `%.10g`. The formatter stops at its
    /// first NUL and is cut to `MAXID - 1` bytes, as `strncpy` into `DoubleFormatter` does.
    pub fn define_dbl_format(&mut self, formatter: Option<&[u8]>) {
        self.double_formatter = match formatter {
            None => DEFAULT_DBL_FORMAT.as_bytes().to_vec(),
            Some(f) => {
                let s = string_ptr(f);
                s[..s.len().min(MAXID - 1)].to_vec()
            }
        };
    }

    /// C: `cmsIT8EnumDataFormat`. The `nSamples` of the current table, and its labels (`None` when the formats are not
    /// allocated). The slice keeps the C layout, which has one more slot than `nSamples`.
    pub fn enum_data_format(&self) -> (i32, Option<&[Option<Vec<u8>>]>) {
        let t = self.table_ro();
        (t.n_samples, t.data_format.as_deref())
    }

    /// C: `cmsIT8EnumProperties`. The keyword of every header entry, in list order, duplicates and comments included.
    pub fn enum_properties(&self) -> Vec<&[u8]> {
        self.table_ro().header.iter().map(|p| p.keyword.as_slice()).collect()
    }

    /// C: `cmsIT8EnumPropertyMulti`. The subkeys of property `prop`.
    ///
    /// The C loop counts the subkeys of the chain, but it stores `p->Subkey` for every entry, where `p` is the first
    /// node of the property. The C result therefore repeats one value. It is replicated here (D14), so every entry is
    /// the first node's subkey, which can be `None` (C `NULL`). The count is the number of subkeyed nodes.
    pub fn enum_property_multi(&self, prop: &[u8]) -> Vec<Option<&[u8]>> {
        let list = &self.table_ro().header;
        let (found, last) = is_available_on_list(list, prop, None);
        let Some(p) = last else {
            return Vec::new();
        };
        if !found {
            return Vec::new();
        }
        let mut n = 0usize;
        let mut cur = Some(p);
        while let Some(i) = cur {
            if list[i].subkey.is_some() {
                n += 1;
            }
            cur = list[i].next_subkey;
        }
        vec![list[p].subkey.as_deref(); n]
    }

    /// Formats `val` with the stream's `DoubleFormatter`, cut to `n - 1` bytes as `snprintf` does.
    fn format_dbl(&self, val: f64, n: usize) -> Vec<u8> {
        format_with_formatter(&self.double_formatter, val, n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgats::types::Symbol;
    use crate::context::Context;

    fn it8_with(nf: &[u8], ns: &[u8]) -> It8 {
        let mut it8 = It8::new(&Context::new());
        assert!(it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(nf)));
        assert!(it8.set_property_uncooked(b"NUMBER_OF_SETS", Some(ns)));
        it8
    }

    fn msg(it8: &It8) -> alloc::string::String {
        it8.last_error.as_ref().map(|e| alloc::string::String::from(&*e.msg)).unwrap_or_default()
    }

    #[test]
    fn satob_matches_c_binary_text() {
        assert_eq!(satob(None), b"0");
        assert_eq!(satob(Some(b"")), b"0");
        assert_eq!(satob(Some(b"0")), b"0");
        assert_eq!(satob(Some(b"1")), b"1");
        assert_eq!(satob(Some(b"5")), b"101");
        assert_eq!(satob(Some(b"  6x")), b"110");
        assert_eq!(satob(Some(b"-1")).len(), 32);
        assert!(satob(Some(b"-1")).iter().all(|&c| c == b'1'));
    }

    #[test]
    fn scan_label_follows_sscanf() {
        assert_eq!(scan_label(b"Lab 3 Ref"), Some((b"Lab".to_vec(), 3, b"Ref".to_vec())));
        assert_eq!(scan_label(b"  L\t+7\n  X"), Some((b"L".to_vec(), 7, b"X".to_vec())));
        // %u stops at the first non-digit, and %255s takes the rest of the token.
        assert_eq!(scan_label(b"L 3abc X"), Some((b"L".to_vec(), 3, b"abc".to_vec())));
        assert_eq!(scan_label(b"L -1 X"), Some((b"L".to_vec(), 0xffff_ffff, b"X".to_vec())));
        assert_eq!(scan_label(b"L x X"), None);
        assert_eq!(scan_label(b"L 3"), None);
        assert_eq!(scan_label(b""), None);
        assert_eq!(scan_label(b"L 3 X extra"), Some((b"L".to_vec(), 3, b"X".to_vec())));
    }

    #[test]
    fn format_with_formatter_paths() {
        assert_eq!(format_with_formatter(b"%.10g", 1.5, 255), b"1.5");
        assert_eq!(format_with_formatter(b"%.3f", 1.0, 255), b"1.000");
        assert_eq!(format_with_formatter(b"abc", 1.0, 255), b"abc");
        assert_eq!(format_with_formatter(b"100%%", 1.0, 255), b"100%");
        assert_eq!(format_with_formatter(b"%d", 1.5, 255), b"1.5");
        assert_eq!(format_with_formatter(b"%.3f", 1.0, 3), b"1."); // cut to n - 1 bytes
    }

    #[test]
    fn define_dbl_format_truncates_and_resets() {
        let mut it8 = It8::new(&Context::new());
        it8.define_dbl_format(Some(b"%.3f"));
        assert_eq!(it8.double_formatter, b"%.3f");
        it8.define_dbl_format(Some(&[b'x'; 300]));
        assert_eq!(it8.double_formatter.len(), MAXID - 1);
        it8.define_dbl_format(Some(b"%g\0junk"));
        assert_eq!(it8.double_formatter, b"%g");
        it8.define_dbl_format(None);
        assert_eq!(it8.double_formatter, b"%.10g");
    }

    #[test]
    fn set_and_get_cells_with_bounds() {
        let mut it8 = it8_with(b"3", b"2");
        assert!(it8.set_data_row_col(0, 0, Some(b"a")));
        assert_eq!(it8.get_data_row_col(0, 0), Some(&b"a"[..]));
        assert_eq!(it8.get_data_row_col(1, 2), None);
        assert_eq!(it8.get_data_row_col(2, 0), None);
        assert_eq!(it8.get_data_row_col(-1, 0), None);
        // A NUL ends the value.
        assert!(it8.set_data_row_col(1, 1, Some(b"ab\0cd")));
        assert_eq!(it8.get_data_row_col(1, 1), Some(&b"ab"[..]));
        // NULL stores nothing and gives false.
        assert!(!it8.set_data_row_col(1, 2, None));
        assert_eq!(it8.get_data_row_col(1, 2), None);
        // Out of range sets the SynError of C.
        assert!(!it8.set_data_row_col(2, 0, Some(b"x")));
        assert!(msg(&it8).ends_with("Patch 2 out of range, there are 2 patches"), "{}", msg(&it8));
        assert_eq!(it8.sy, Symbol::SynError);
    }

    #[test]
    fn set_cell_sample_out_of_range_message() {
        let mut it8 = it8_with(b"3", b"2");
        assert!(!it8.set_data_row_col(0, 3, Some(b"x")));
        assert!(msg(&it8).ends_with("Sample 3 out of range, there are 3 samples"), "{}", msg(&it8));
    }

    #[test]
    fn grid_size_follows_c_allocation() {
        let mut it8 = it8_with(b"3", b"2");
        assert!(it8.allocate_data_set());
        assert_eq!(it8.tables[0].data.as_ref().unwrap().len(), 4 * 3);
        assert_eq!((it8.tables[0].n_samples, it8.tables[0].n_patches), (3, 2));
    }

    #[test]
    fn grid_limits_are_rejected() {
        let mut it8 = it8_with(b"32766", b"32766");
        assert!(!it8.allocate_data_set());
        assert!(msg(&it8).ends_with("AllocateDataSet: too much data"));
        assert!(it8.tables[0].data.is_none());

        let mut it8 = it8_with(b"-1", b"2");
        assert!(!it8.allocate_data_set());
        assert_eq!(it8.tables[0].n_samples, -1);
    }

    #[test]
    fn set_data_format_labels_and_null() {
        let mut it8 = it8_with(b"2", b"1");
        assert!(it8.set_data_format(0, Some(b"SAMPLE_ID")));
        assert!(!it8.set_data_format(1, None));
        assert_eq!(it8.get_data_format(0), Some(&b"SAMPLE_ID"[..]));
        assert_eq!(it8.get_data_format(1), None);
        assert!(!it8.set_data_format(2, Some(b"x")));
        assert!(msg(&it8).ends_with("Invalid or more than NUMBER_OF_FIELDS fields."));
        assert!(!it8.set_data_format(-1, Some(b"x")));
    }

    #[test]
    fn locate_by_name_ignores_case() {
        let mut it8 = it8_with(b"2", b"2");
        assert!(it8.set_data_format(0, Some(b"SAMPLE_ID")));
        assert!(it8.set_data_format(1, Some(b"Lab_L")));
        assert!(it8.set_data_row_col(0, 0, Some(b"P1")));
        assert!(it8.set_data_row_col(1, 0, Some(b"P2")));
        assert!(it8.set_data_row_col(1, 1, Some(b"42.5")));
        assert_eq!(it8.locate_patch(b"p2"), 1);
        assert_eq!(it8.locate_patch(b"P3"), -1);
        assert_eq!(it8.locate_sample(b"lab_l"), 1);
        assert_eq!(it8.find_data_format(b"nope"), -1);
        assert_eq!(it8.get_data(b"P2", b"LAB_L"), Some(&b"42.5"[..]));
        assert_eq!(it8.get_data_dbl(b"P2", b"Lab_L"), 42.5);
        assert_eq!(it8.get_data_dbl(b"P9", b"Lab_L"), 0.0);
        assert_eq!(it8.locate_empty_patch(), -1);
        assert_eq!(it8.get_patch_name(1), Some(&b"P2"[..]));
        assert_eq!(it8.get_patch_by_name(b"P1"), 0);
    }

    #[test]
    fn enumerations_list_entries() {
        let mut it8 = it8_with(b"2", b"1");
        assert!(it8.set_property_multi(b"WEIGHTING_FUNCTION", Some(b"a"), Some(b"1")));
        assert!(it8.set_property_multi(b"WEIGHTING_FUNCTION", Some(b"b"), Some(b"2")));
        let props = it8.enum_properties();
        assert_eq!(props[0], b"NUMBER_OF_FIELDS");
        assert_eq!(props.len(), 4);
        // C replicates the first subkey for every entry (D14).
        assert_eq!(it8.enum_property_multi(b"WEIGHTING_FUNCTION"), vec![Some(&b"a"[..]); 2]);
        assert!(it8.enum_property_multi(b"MISSING").is_empty());
        // C: nSamples is set only when the formats or the grid are allocated, so it is still 0 here.
        let (n, df) = it8.enum_data_format();
        assert_eq!(n, 0);
        assert!(df.is_none());
        assert!(it8.set_data_format(0, Some(b"A")));
        let (n, df) = it8.enum_data_format();
        assert_eq!(n, 2);
        assert_eq!(df.map(|d| d.len()), Some(3));
    }

    #[test]
    fn table_by_label_selects_table() {
        let mut it8 = it8_with(b"2", b"1");
        assert!(it8.set_data_format(0, Some(b"SAMPLE_ID")));
        assert!(it8.set_data_format(1, Some(b"LABEL")));
        assert!(it8.set_data_row_col(0, 0, Some(b"P")));
        assert!(it8.set_data_row_col(0, 1, Some(b"Lab 1 Ref")));
        assert_eq!(it8.set_table_by_label(b"P", None, None), 1);
        assert_eq!(it8.n_table, 1);
        assert_eq!(it8.table_count(), 2);
        assert_eq!(it8.set_table_by_label(b"P", None, Some(b"other")), -1);
        assert_eq!(it8.set_table_by_label(b"Q", None, None), -1);
        // Table 3 is out of sequence, so the selection fails with a SynError.
        assert_eq!(it8.set_table(0), 0);
        assert!(it8.set_data_row_col(0, 1, Some(b"Lab 3 Ref")));
        assert_eq!(it8.set_table_by_label(b"P", None, None), -1);
        assert_eq!(it8.table_count(), 2);
    }

    #[test]
    fn index_column_and_dbl_cells() {
        let mut it8 = it8_with(b"2", b"1");
        assert!(it8.set_data_format(1, Some(b"X")));
        assert!(it8.set_index_column(b"x"));
        assert_eq!(it8.tables[0].sample_id, 1);
        assert!(!it8.set_index_column(b"nope"));
        assert!(it8.set_data_row_col_dbl(0, 1, 0.1));
        assert_eq!(it8.get_data_row_col(0, 1), Some(&b"0.1"[..]));
        assert_eq!(it8.get_data_row_col_dbl(0, 1), 0.1);
        assert_eq!(it8.get_data_row_col_dbl(0, 0), 0.0);
    }
}
