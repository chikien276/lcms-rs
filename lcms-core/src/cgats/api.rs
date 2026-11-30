//! cgats::api: the container and property API of `src/cmscgats.c`. Unit: cgats-container-api.
//!
//! The C handle `cmsIT8` becomes the owned [`It8`]. C `cmsIT8Free` is `Drop`, so it has no function here.
//! The C functions are methods on [`It8`]. Their error paths go through the lexer's `syn_error`, which sets
//! `sy = SynError`, logs through the optional context and returns `false`, as the C `SynError` does.
//!
//! C `GetTable` (the current table) is `get_table` in the lexer. The `&mut self` setters call it. The `&self`
//! getters use [`It8::current_table`], which picks the same table and does not log. Their error path is not
//! reachable through the API, because `n_table` only moves through [`It8::set_table`].

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use super::keylist::{
    add_available_property, add_available_sample_id, add_to_list, is_available_on_list, DuplicateKey,
};
use super::numeric::parse_float_number;
use super::strings::{satoi, string_ptr};
use super::types::{It8, Table, WriteMode, MAXSTR, MAXTABLES, PREDEFINED_PROPERTIES, PREDEFINED_SAMPLE_ID};
use crate::cfmt::DblFormat;
use crate::context::Context;

impl It8 {
    /// C: `cmsIT8Alloc`. A new handle with one table, sheet type `CGATS.17`, and the predefined properties
    /// and sample IDs in their valid lists. The NULL context of C is `Context::default()`.
    pub fn new(ctx: &Context) -> It8 {
        let mut it8 = It8 { ctx: Some(ctx.clone()), ..It8::default() };
        // C: AllocTable(it8) runs first. `It8::default()` already holds table 0.
        let _ = it8.set_sheet_type(b"CGATS.17");
        for p in PREDEFINED_PROPERTIES.iter() {
            let _ = add_available_property(&mut it8, p.id.as_bytes(), p.write_as);
        }
        for s in PREDEFINED_SAMPLE_ID.iter() {
            let _ = add_available_sample_id(&mut it8, s.as_bytes());
        }
        it8
    }

    /// C: `AllocTable`. Appends an empty table. Fails when `MAXTABLES - 1` tables already exist.
    pub fn alloc_table(&mut self) -> bool {
        if self.tables.len() >= MAXTABLES - 1 {
            return false;
        }
        self.tables.push(Table::default());
        true
    }

    /// C: `cmsIT8SetTable`. Selects table `n`, creating it when `n` is the next index. Returns `n`, or `-1` with
    /// a `SynError` for a full stream or an out-of-sequence index.
    pub fn set_table(&mut self, n: u32) -> i32 {
        let count = self.tables.len();
        if (n as usize) >= count {
            if n as usize == count {
                if !self.alloc_table() {
                    self.syn_error(b"Too many tables");
                    return -1;
                }
            } else {
                let m = format!("Table {} is out of sequence", n as i32);
                self.syn_error(m.as_bytes());
                return -1;
            }
        }
        self.n_table = n;
        n as i32
    }

    /// C: `cmsIT8GetSheetType`. The sheet type of the current table.
    pub fn get_sheet_type(&self) -> &[u8] {
        string_ptr(&self.current_table().sheet_type)
    }

    /// C: `cmsIT8SetSheetType`. Stores at most `MAXSTR - 1` bytes, cut at the first NUL as `strncpy` does.
    /// Always returns `true`.
    pub fn set_sheet_type(&mut self, ty: &[u8]) -> bool {
        let t = self.get_table();
        let src = string_ptr(ty);
        let n = src.len().min(MAXSTR - 1);
        self.tables[t].sheet_type = src[..n].to_vec();
        true
    }

    /// C: `cmsIT8SetComment`. Adds a `# ` entry. The `# ` key never matches, so every call appends.
    /// An empty value (after the first NUL) gives `false`.
    pub fn set_comment(&mut self, val: &[u8]) -> bool {
        if string_ptr(val).is_empty() {
            return false;
        }
        self.add_header(b"# ", None, Some(val), WriteMode::Uncooked)
    }

    /// C: `cmsIT8SetPropertyStr`. Writes a quoted value. An empty value gives `false`.
    pub fn set_property_str(&mut self, key: &[u8], val: &[u8]) -> bool {
        if string_ptr(val).is_empty() {
            return false;
        }
        self.add_header(key, None, Some(val), WriteMode::Stringify)
    }

    /// C: `cmsIT8SetPropertyDbl`. Formats `val` with the stream's `DoubleFormatter` (`%.10g` by default),
    /// into a buffer of 1023 bytes as C does.
    pub fn set_property_dbl(&mut self, key: &[u8], val: f64) -> bool {
        let buf = self.format_double(val);
        self.add_header(key, None, Some(buf.as_slice()), WriteMode::Uncooked)
    }

    /// C: `cmsIT8SetPropertyHex`. Writes `val` in decimal (`%u`) with the hexadecimal write mode.
    pub fn set_property_hex(&mut self, key: &[u8], val: u32) -> bool {
        let buf = format!("{}", val);
        self.add_header(key, None, Some(buf.as_bytes()), WriteMode::Hexadecimal)
    }

    /// C: `cmsIT8SetPropertyUncooked`. Writes `buffer` as is. `None` is C `NULL`, which stores no value.
    pub fn set_property_uncooked(&mut self, key: &[u8], buffer: Option<&[u8]>) -> bool {
        self.add_header(key, None, buffer, WriteMode::Uncooked)
    }

    /// C: `cmsIT8SetPropertyMulti`. Writes a `key` / `subkey` pair. `None` is C `NULL`.
    pub fn set_property_multi(&mut self, key: &[u8], subkey: Option<&[u8]>, buffer: Option<&[u8]>) -> bool {
        self.add_header(key, subkey, buffer, WriteMode::Pair)
    }

    /// C: `cmsIT8GetProperty`. The value of the first entry with this keyword, or `None`. A stored `NULL` value
    /// also gives `None`.
    pub fn get_property(&self, key: &[u8]) -> Option<&[u8]> {
        self.get_property_multi(key, None)
    }

    /// C: `cmsIT8GetPropertyDbl`. The value parsed by `ParseFloatNumber`, or `0.0` when absent.
    pub fn get_property_dbl(&self, key: &[u8]) -> f64 {
        match self.get_property(key) {
            None => 0.0,
            Some(v) => parse_float_number(Some(v)),
        }
    }

    /// C: `cmsIT8GetPropertyMulti`. The value of the `key` / `subkey` entry, or `None`.
    pub fn get_property_multi(&self, key: &[u8], subkey: Option<&[u8]>) -> Option<&[u8]> {
        let list = &self.current_table().header;
        let (found, last) = is_available_on_list(list, key, subkey);
        if !found {
            return None;
        }
        last.and_then(|i| list[i].value.as_deref())
    }

    /// C: `AllocateDataFormat`. Sizes the data-format array from `NUMBER_OF_FIELDS`. An existing array is kept.
    /// `n_samples` is set from the property even when the check fails, as in C.
    pub fn allocate_data_format(&mut self) -> bool {
        let t = self.get_table();
        if self.tables[t].data_format.is_some() {
            return true;
        }
        let n = satoi(self.get_property(b"NUMBER_OF_FIELDS"));
        self.tables[t].n_samples = n;
        if n <= 0 || n > 0x7ffe {
            self.syn_error(b"Wrong NUMBER_OF_FIELDS");
            return false;
        }
        self.tables[t].data_format = Some(vec![None; n as usize + 1]);
        true
    }

    /// C: `GetDataFormat`. Label `n` of the current table's data format. `None` when the array is not allocated,
    /// or `n` is out of range. C reads past the array there (DIVERGENCE(cgats-container-api)).
    pub fn get_data_format(&self, n: i32) -> Option<&[u8]> {
        // DIVERGENCE(cgats-container-api): C indexes DataFormat[n] with no bounds check. Out of range gives None.
        let df = self.current_table().data_format.as_ref()?;
        let i = usize::try_from(n).ok()?;
        df.get(i)?.as_deref()
    }

    /// C: `AddToList(it8, &GetTable(it8)->HeaderList, key, subkey, value, as) != NULL`. A duplicate key sets
    /// `SynError` with `duplicate key <key>` (C `SynError`) and returns `false`.
    fn add_header(
        &mut self,
        key: &[u8],
        subkey: Option<&[u8]>,
        value: Option<&[u8]>,
        write_as: WriteMode,
    ) -> bool {
        let t = self.get_table();
        match add_to_list(&mut self.tables[t].header, key, subkey, value, write_as) {
            Ok(_) => true,
            Err(DuplicateKey(k)) => {
                let mut m = b"duplicate key <".to_vec();
                m.extend_from_slice(&k);
                m.push(b'>');
                self.syn_error(&m);
                false
            }
        }
    }

    /// C: `snprintf(Buffer, 1023, it8->DoubleFormatter, Val)`. An invalid formatter is UB in C. A formatter without a
    /// conversion prints its literal text, as in C; a malformed one falls back to `%.10g` (see `format_with_formatter`).
    fn format_double(&self, v: f64) -> Vec<u8> {
        crate::cgats::data::format_with_formatter(&self.double_formatter, v, 1023)
    }

    /// C: `GetTable` for getters. The table at `n_table`, or `Tab[0]` when the index is out of range. See the
    /// module note: C logs a SynError here, which this read-only path does not.
    fn current_table(&self) -> &Table {
        self.tables.get(self.n_table as usize).unwrap_or(&self.tables[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgats::types::Symbol;
    use alloc::vec;

    fn new_it8() -> It8 {
        It8::new(&Context::new())
    }

    fn msg(it8: &It8) -> alloc::string::String {
        it8.last_error.as_ref().map(|e| alloc::string::String::from(&*e.msg)).unwrap_or_default()
    }

    #[test]
    fn alloc_fills_predefined_lists() {
        let it8 = new_it8();
        assert_eq!(it8.get_sheet_type(), &b"CGATS.17"[..]);
        assert_eq!(it8.valid_keywords.len(), PREDEFINED_PROPERTIES.len());
        assert_eq!(it8.valid_sample_id.len(), PREDEFINED_SAMPLE_ID.len());
        assert_eq!(it8.valid_keywords[0].keyword, b"NUMBER_OF_FIELDS");
        assert_eq!(it8.valid_keywords[0].write_as, WriteMode::Uncooked);
        assert_eq!(it8.valid_keywords[2].write_as, WriteMode::Stringify);
        assert_eq!(it8.valid_keywords[21].write_as, WriteMode::Pair);
        assert_eq!(it8.valid_sample_id[0].write_as, WriteMode::Uncooked);
        assert_eq!(it8.tables.len(), 1);
        assert_eq!(it8.n_table, 0);
        assert_eq!(it8.sy, Symbol::Undefined);
        assert!(it8.last_error.is_none());
    }

    #[test]
    fn set_table_sequence_and_errors() {
        let mut it8 = new_it8();
        assert_eq!(it8.set_table(0), 0);
        assert_eq!(it8.set_table(1), 1);
        assert_eq!(it8.tables.len(), 2);
        assert_eq!(it8.set_table(5), -1);
        assert_eq!(it8.sy, Symbol::SynError);
        assert!(msg(&it8).ends_with(": Line 1, Table 5 is out of sequence"), "{}", msg(&it8));
        assert_eq!(it8.n_table, 1);
    }

    #[test]
    fn table_limit_is_max_tables_minus_one() {
        let mut it8 = new_it8();
        for n in 1..(MAXTABLES - 1) as u32 {
            assert_eq!(it8.set_table(n), n as i32);
        }
        assert_eq!(it8.tables.len(), MAXTABLES - 1);
        assert_eq!(it8.set_table((MAXTABLES - 1) as u32), -1);
        assert!(msg(&it8).ends_with("Too many tables"));
    }

    #[test]
    fn sheet_type_truncates_and_stops_at_nul() {
        let mut it8 = new_it8();
        assert!(it8.set_sheet_type(&vec![b'a'; 2000]));
        assert_eq!(it8.get_sheet_type().len(), MAXSTR - 1);
        assert!(it8.set_sheet_type(b"ab\0cd"));
        assert_eq!(it8.get_sheet_type(), b"ab");
    }

    #[test]
    fn comments_always_append_and_empty_is_rejected() {
        let mut it8 = new_it8();
        assert!(!it8.set_comment(b""));
        assert!(!it8.set_comment(b"\0x"));
        assert!(it8.set_comment(b"one"));
        assert!(it8.set_comment(b"two"));
        assert_eq!(it8.tables[0].header.len(), 2);
        assert_eq!(it8.tables[0].header[1].value.as_deref(), Some(&b"two"[..]));
        assert_eq!(it8.tables[0].header[1].write_as, WriteMode::Uncooked);
    }

    #[test]
    fn str_rejects_empty_and_duplicate_number_of_fields_signals() {
        let mut it8 = new_it8();
        assert!(!it8.set_property_str(b"ORIGINATOR", b""));
        assert!(it8.set_property_str(b"ORIGINATOR", b"Me"));
        assert_eq!(it8.get_property(b"originator"), Some(&b"Me"[..]));
        assert!(it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"3")));
        assert!(!it8.set_property_str(b"number_of_fields", b"4"));
        assert_eq!(it8.sy, Symbol::SynError);
        assert!(msg(&it8).ends_with("duplicate key <number_of_fields>"), "{}", msg(&it8));
        assert_eq!(it8.get_property(b"NUMBER_OF_FIELDS"), Some(&b"3"[..]));
    }

    #[test]
    fn dbl_uses_percent_g_format() {
        let mut it8 = new_it8();
        assert!(it8.set_property_dbl(b"A", 1.5));
        assert_eq!(it8.get_property(b"A"), Some(&b"1.5"[..]));
        assert_eq!(it8.get_property_dbl(b"A"), 1.5);
        assert!(it8.set_property_dbl(b"B", 1e-5));
        assert_eq!(it8.get_property(b"B"), Some(&b"1e-05"[..]));
        assert!(it8.set_property_dbl(b"C", 1e10));
        assert_eq!(it8.get_property(b"C"), Some(&b"1e+10"[..]));
        assert_eq!(it8.get_property_dbl(b"MISSING"), 0.0);
    }

    #[test]
    fn hex_and_uncooked_write_modes() {
        let mut it8 = new_it8();
        assert!(it8.set_property_hex(b"H", 255));
        assert_eq!(it8.get_property(b"H"), Some(&b"255"[..]));
        assert_eq!(it8.tables[0].header[0].write_as, WriteMode::Hexadecimal);
        assert!(it8.set_property_uncooked(b"U", None));
        assert_eq!(it8.get_property(b"U"), None);
        assert!(it8.set_property_uncooked(b"V", Some(b"")));
        assert_eq!(it8.get_property(b"V"), Some(&b""[..]));
    }

    #[test]
    fn multi_entries_and_quirk_of_null_subkey_lookup() {
        let mut it8 = new_it8();
        assert!(it8.set_property_multi(b"WEIGHTING_FUNCTION", Some(b"1"), Some(b"x")));
        assert_eq!(it8.get_property_multi(b"WEIGHTING_FUNCTION", Some(b"1")), Some(&b"x"[..]));
        assert_eq!(it8.get_property_multi(b"WEIGHTING_FUNCTION", Some(b"2")), None);
        // C: a lookup without a subkey takes the first entry with the keyword, whatever its subkey.
        assert_eq!(it8.get_property(b"WEIGHTING_FUNCTION"), Some(&b"x"[..]));
    }

    #[test]
    fn allocate_data_format_checks_number_of_fields() {
        let mut it8 = new_it8();
        assert!(!it8.allocate_data_format());
        assert_eq!(it8.tables[0].n_samples, 0);
        assert!(msg(&it8).ends_with("Wrong NUMBER_OF_FIELDS"));

        let mut it8 = new_it8();
        it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"3"));
        assert!(it8.allocate_data_format());
        assert_eq!(it8.tables[0].n_samples, 3);
        assert_eq!(it8.tables[0].data_format.as_ref().unwrap().len(), 4);
        assert_eq!(it8.get_data_format(0), None);
        assert_eq!(it8.get_data_format(3), None);
        assert_eq!(it8.get_data_format(4), None);
        assert_eq!(it8.get_data_format(-1), None);
        // Already allocated: succeeds without re-reading the property.
        it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"9"));
        assert!(it8.allocate_data_format());
        assert_eq!(it8.tables[0].data_format.as_ref().unwrap().len(), 4);

        for (v, ok) in [("0", false), ("32766", true), ("32767", false), ("abc", false)] {
            let mut it8 = new_it8();
            it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(v.as_bytes()));
            assert_eq!(it8.allocate_data_format(), ok, "{v}");
        }
    }

    #[test]
    fn get_property_with_null_value_is_none() {
        let mut it8 = new_it8();
        assert!(it8.set_property_uncooked(b"K", None));
        assert!(it8.set_property_uncooked(b"K", Some(b"v")));
        assert_eq!(it8.get_property(b"K"), Some(&b"v"[..]));
        assert!(it8.set_property_uncooked(b"K", None));
        assert_eq!(it8.get_property(b"K"), None);
    }
}
