//! cgats::parse: the grammar-level parser of `src/cmscgats.c` (`DataFormatSection`, `DataSection`,
//! `HeaderSection`, `ReadType`, `ParseIT8`, `CookPointers`, `IsMyBlock`, `cmsIT8LoadFromMem`) as methods of
//! [`It8`]. Unit: cgats-parser.
//!
//! Errors are sticky as in C: `SynError` sets `sy = Symbol::SynError`, and some paths carry on after it
//! (`DataFormatSection` after a count mismatch, `CookPointers`). `parse_it8` returns `sy != SynError` at the end.
//!
//! `IsMyFile` and `cmsIT8LoadFromFile` do file I/O and belong to lcms-std. The core entry points are
//! [`is_my_block`] and [`It8::load_from_mem`].
//!
//! DIVERGENCE(cgats-parser): `ReadType` keeps at most `MAXSTR - 1` bytes (C can write a 1025th byte, one past
//! the sheet type buffer, but `IsMyBlock` rejects first lines that long, so `load_from_mem` never reaches it).

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use super::keylist::{add_available_property, add_available_sample_id, is_available_on_list};
use super::lexer::IncludeResolver;
use super::strings::{isseparator, string_ptr};
use super::types::{InputSource, It8, Symbol, WriteMode, MAXID, MAXSTR};
use crate::context::Context;
use crate::error::{strcasecmp, Error, ErrorCode, Result};

/// C: `IsMyBlock`. Guesses whether `buffer` starts like a CGATS sheet. Returns 0 when not, else the number of
/// words of the first line (1 or 2). `buffer.len() < 10` gives 0, and only the first 132 bytes are looked at.
pub fn is_my_block(buffer: &[u8]) -> i32 {
    let mut words: i32 = 1;
    let mut space = false;
    let mut quot = false;
    let mut n = buffer.len();

    if n < 10 {
        return 0; // Too small
    }
    if n > 132 {
        n = 132;
    }
    for &c in &buffer[1..n] {
        match c {
            b'\n' | b'\r' => {
                return if quot || words > 2 { 0 } else { words };
            }
            b'\t' | b' ' => {
                if !quot && !space {
                    space = true;
                }
            }
            b'"' => quot = !quot,
            _ => {
                if c < 32 {
                    return 0;
                }
                if c > 127 {
                    return 0;
                }
                words += space as i32;
                space = false;
            }
        }
    }
    0
}

impl It8 {
    /// C: `DataFormatSection`. Parses `BEGIN_DATA_FORMAT .. END_DATA_FORMAT` into the data-format labels.
    fn data_format_section(&mut self) -> bool {
        let mut i_field: i32 = 0;
        let t = self.get_table();

        self.in_symbol(); // Eats "BEGIN_DATA_FORMAT"
        self.check_eoln();

        while self.sy != Symbol::EndDataFormat
            && self.sy != Symbol::Eoln
            && self.sy != Symbol::Eof
            && self.sy != Symbol::SynError
        {
            if self.sy != Symbol::Ident {
                return self.syn_error(b"Sample type expected");
            }
            let id = string_ptr(&self.id).to_vec();
            if !self.set_data_format(i_field, Some(&id)) {
                return false;
            }
            i_field += 1;

            self.in_symbol();
            self.skip_eoln();
        }

        self.skip_eoln();
        self.skip(Symbol::EndDataFormat);
        self.skip_eoln();

        let n_samples = self.tables[t].n_samples;
        if i_field != n_samples {
            let m = format!("Count mismatch. NUMBER_OF_FIELDS was {}, found {}\n", n_samples, i_field);
            self.syn_error(m.as_bytes());
        }
        true
    }

    /// C: `DataSection`. Parses `BEGIN_DATA .. END_DATA` into the cells. The field and set counters wrap exactly
    /// as in C.
    fn data_section(&mut self) -> bool {
        let mut i_field: i32 = 0;
        let mut i_set: i32 = 0;
        let t = self.get_table();

        self.in_symbol(); // Eats "BEGIN_DATA"
        self.check_eoln();

        if self.tables[t].data.is_none() && !self.allocate_data_set() {
            return false;
        }

        while self.sy != Symbol::EndData && self.sy != Symbol::Eof && self.sy != Symbol::SynError {
            if i_field >= self.tables[t].n_samples {
                i_field = 0;
                i_set += 1;
            }

            if self.sy != Symbol::EndData && self.sy != Symbol::Eof && self.sy != Symbol::SynError {
                match self.sy {
                    // To keep very long data
                    Symbol::Ident => {
                        let v = string_ptr(&self.id).to_vec();
                        if !self.set_data_row_col(i_set, i_field, Some(&v)) {
                            return false;
                        }
                    }
                    Symbol::Str => {
                        let v = string_ptr(&self.str_buf).to_vec();
                        if !self.set_data_row_col(i_set, i_field, Some(&v)) {
                            return false;
                        }
                    }
                    _ => {
                        let Some(v) = self.get_val(255, "Sample data expected") else {
                            return false;
                        };
                        if !self.set_data_row_col(i_set, i_field, Some(&v)) {
                            return false;
                        }
                    }
                }
                i_field += 1;

                self.in_symbol();
                self.skip_eoln();
            }
        }

        self.skip_eoln();
        self.skip(Symbol::EndData);
        self.skip_eoln();

        // Check for data completion.
        let n_patches = self.tables[t].n_patches;
        if (i_set + 1) != n_patches {
            let m = format!("Count mismatch. NUMBER_OF_SETS was {}, found {}\n", n_patches, i_set + 1);
            return self.syn_error(m.as_bytes());
        }
        true
    }

    /// C: `AddToList(it8, &GetTable(it8)->HeaderList, ...)` with `SynError` on a duplicate key.
    fn header_add(&mut self, key: &[u8], subkey: Option<&[u8]>, value: &[u8], write_as: WriteMode) -> bool {
        use super::keylist::{add_to_list, DuplicateKey};
        let t = self.get_table();
        match add_to_list(&mut self.tables[t].header, key, subkey, Some(value), write_as) {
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

    /// C: `AddAvailableProperty` plus the `SynError` that C's `AddToList` raises on a duplicate key.
    fn add_valid_property(&mut self, key: &[u8]) -> Option<usize> {
        let r = add_available_property(self, key, WriteMode::Uncooked);
        if r.is_none() {
            let mut m = b"duplicate key <".to_vec();
            m.extend_from_slice(string_ptr(key));
            m.push(b'>');
            self.syn_error(&m);
        }
        r
    }

    /// C: `HeaderSection`. Parses `KEYWORD`, `DATA_FORMAT_IDENTIFIER` and `name value` lines. `WRITE_PAIR`
    /// properties are split into `subkey,value` pairs separated by `;`.
    fn header_section(&mut self) -> bool {
        while self.sy != Symbol::Eof
            && self.sy != Symbol::SynError
            && self.sy != Symbol::BeginDataFormat
            && self.sy != Symbol::BeginData
        {
            match self.sy {
                Symbol::Keyword => {
                    self.in_symbol();
                    let Some(buffer) = self.get_val(MAXSTR - 1, "Keyword expected") else {
                        return false;
                    };
                    if self.add_valid_property(&buffer).is_none() {
                        return false;
                    }
                    self.in_symbol();
                }

                Symbol::DataFormatId => {
                    self.in_symbol();
                    let Some(buffer) = self.get_val(MAXSTR - 1, "Keyword expected") else {
                        return false;
                    };
                    if add_available_sample_id(self, &buffer).is_none() {
                        let mut m = b"duplicate key <".to_vec();
                        m.extend_from_slice(string_ptr(&buffer));
                        m.push(b'>');
                        self.syn_error(&m);
                        return false;
                    }
                    self.in_symbol();
                }

                Symbol::Ident => {
                    let id = string_ptr(&self.id);
                    let var_name: Vec<u8> = id[..id.len().min(MAXID - 1)].to_vec();

                    let (found, last) = is_available_on_list(&self.valid_keywords, &var_name, None);
                    let key_idx = if found {
                        last
                    } else {
                        // not CMS_STRICT_CGATS: unknown keywords are accepted
                        #[cfg(feature = "strict-cgats")]
                        {
                            let mut m = b"Undefined keyword '".to_vec();
                            m.extend_from_slice(&var_name);
                            m.push(b'\'');
                            return self.syn_error(&m);
                        }
                        #[cfg(not(feature = "strict-cgats"))]
                        {
                            let k = self.add_valid_property(&var_name);
                            if k.is_none() {
                                return false;
                            }
                            k
                        }
                    };

                    self.in_symbol();
                    let Some(mut buffer) = self.get_val(MAXSTR - 1, "Property data expected") else {
                        return false;
                    };

                    let key_write_as =
                        key_idx.map(|i| self.valid_keywords[i].write_as).unwrap_or(WriteMode::Uncooked);
                    if key_write_as != WriteMode::Pair {
                        let wa =
                            if self.sy == Symbol::Str { WriteMode::Stringify } else { WriteMode::Uncooked };
                        if !self.header_add(&var_name, None, &buffer, wa) {
                            return false;
                        }
                    } else {
                        if self.sy != Symbol::Str {
                            let mut m = b"Invalid value '".to_vec();
                            m.extend_from_slice(&buffer);
                            m.extend_from_slice(b"' for property '");
                            m.extend_from_slice(&var_name);
                            m.extend_from_slice(b"'.");
                            return self.syn_error(&m);
                        }

                        // chop the string as a list of "subkey, value" pairs, using ';' as a separator
                        let mut subkey: Option<usize> = Some(0);
                        while let Some(sk) = subkey {
                            // identify token pair boundary
                            let (seg_end, nextkey) = match buffer[sk..].iter().position(|&c| c == b';') {
                                Some(p) => {
                                    buffer[sk + p] = 0;
                                    (sk + p, Some(sk + p + 1))
                                }
                                None => (buffer.len(), None),
                            };

                            // for each pair, split the subkey and the value
                            let Some(comma) = buffer[sk..seg_end].iter().rposition(|&c| c == b',') else {
                                break;
                            };
                            let comma = sk + comma;

                            // gobble the spaces before the coma, and the coma itself
                            let mut sub_end = comma;
                            while sub_end > sk && buffer[sub_end - 1] == b' ' {
                                sub_end -= 1;
                            }

                            // gobble any space at the right
                            let mut val_end = seg_end;
                            while val_end > comma + 1 && buffer[val_end - 1] == b' ' {
                                val_end -= 1;
                            }

                            // trim the strings from the left
                            let mut sub_start = sk;
                            while sub_start < sub_end && buffer[sub_start] == b' ' {
                                sub_start += 1;
                            }
                            let mut val_start = comma + 1;
                            while val_start < val_end && buffer[val_start] == b' ' {
                                val_start += 1;
                            }

                            if sub_start == sub_end || val_start == val_end {
                                break;
                            }
                            let sub = buffer[sub_start..sub_end].to_vec();
                            let val = buffer[val_start..val_end].to_vec();
                            self.header_add(&var_name, Some(&sub), &val, WriteMode::Pair);

                            subkey = nextkey;
                        }
                    }

                    self.in_symbol();
                }

                Symbol::Eoln => {}

                _ => return self.syn_error(b"expected keyword or identifier"),
            }

            self.skip_eoln();
        }
        true
    }

    /// C: `ReadType`. Reads the first line, the sheet type, straight from the character stream.
    fn read_type(&mut self) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let mut cnt: i32 = 0;

        // First line is a very special case.
        while isseparator(self.ch) {
            self.next_ch();
        }
        while self.ch != b'\r' as i32 && self.ch != b'\n' as i32 && self.ch != b'\t' as i32 && self.ch != 0 {
            if cnt < (MAXSTR - 1) as i32 {
                out.push(self.ch as u8);
            }
            cnt = cnt.saturating_add(1);
            self.next_ch();
        }
        out
    }

    /// C: `ParseIT8`. Parses the whole stream, table after table. `nosheet` is `true` when the first line has
    /// no sheet type. Returns `sy != SynError`.
    pub fn parse_it8(&mut self, nosheet: bool) -> bool {
        if !nosheet {
            let ty = self.read_type();
            self.tables[0].sheet_type = ty;
        }

        self.in_symbol();
        self.skip_eoln();

        while self.sy != Symbol::Eof && self.sy != Symbol::SynError {
            match self.sy {
                Symbol::BeginDataFormat => {
                    if !self.data_format_section() {
                        return false;
                    }
                }

                Symbol::BeginData => {
                    if !self.data_section() {
                        return false;
                    }

                    if self.sy != Symbol::Eof && self.sy != Symbol::SynError {
                        if !self.alloc_table() {
                            return false;
                        }
                        self.n_table = (self.tables.len() - 1) as u32;

                        // Read sheet type if present. We only support identifier and string.
                        // <ident> <eoln> is a type string
                        // anything else, is not a type string
                        if !nosheet {
                            if self.sy == Symbol::Ident {
                                // May be a type sheet or may be a prop value statement. We cannot use insymbol
                                // in this special case...
                                while isseparator(self.ch) {
                                    self.next_ch();
                                }
                                // If a newline is found, then this is a type string
                                if self.ch == b'\n' as i32 || self.ch == b'\r' as i32 {
                                    let id = string_ptr(&self.id).to_vec();
                                    self.set_sheet_type(&id);
                                    self.in_symbol();
                                } else {
                                    // It is not. Just continue
                                    self.set_sheet_type(b"");
                                }
                            } else if self.sy == Symbol::Str {
                                // Validate quoted strings
                                let s = string_ptr(&self.str_buf).to_vec();
                                self.set_sheet_type(&s);
                                self.in_symbol();
                            }
                        }
                    }
                }

                Symbol::Eoln => self.skip_eoln(),

                _ => {
                    if !self.header_section() {
                        return false;
                    }
                }
            }
        }

        self.sy != Symbol::SynError
    }

    /// C: `CookPointers`. Finds the `SAMPLE_ID` column of every table, and rewrites the cells of `LABEL` (and
    /// `$`-prefixed) columns that name a property of some table to `"<label> <table index> <property value>"`.
    /// A missing DATA_FORMAT is a `SynError` that ends the pass early, leaving `n_table` where it was (as C).
    pub(crate) fn cook_pointers(&mut self) {
        let n_old_table = self.n_table;

        for j in 0..self.tables.len() {
            self.tables[j].sample_id = 0;
            self.n_table = j as u32;

            let n_samples = self.tables[j].n_samples;
            for id_field in 0..n_samples {
                if self.tables[j].data_format.is_none() {
                    self.syn_error(b"Undefined DATA_FORMAT");
                    return;
                }

                let fld: Vec<u8> =
                    match self.tables[j].data_format.as_ref().and_then(|d| d.get(id_field as usize)) {
                        Some(Some(f)) => string_ptr(f).to_vec(),
                        _ => continue,
                    };

                if strcasecmp(&fld, b"SAMPLE_ID") == 0 {
                    self.tables[j].sample_id = id_field;
                }

                // "LABEL" is an extension. It keeps references to forward tables
                if strcasecmp(&fld, b"LABEL") == 0 || fld.first() == Some(&b'$') {
                    // Search for table references...
                    for i in 0..self.tables[j].n_patches {
                        let Some(label) = self.get_data_row_col(i, id_field).map(|l| l.to_vec()) else {
                            continue;
                        };

                        // This is the label, search for a table containing this property
                        for k in 0..self.tables.len() {
                            let (found, last) = is_available_on_list(&self.tables[k].header, &label, None);
                            if found {
                                // Available, keep type and table
                                let p = last.expect("found implies a node");
                                let ty: Vec<u8> = match &self.tables[k].header[p].value {
                                    Some(v) => string_ptr(v).to_vec(),
                                    None => b"(null)".to_vec(),
                                };
                                let mut buf: Vec<u8> = Vec::new();
                                buf.extend_from_slice(string_ptr(&label));
                                buf.push(b' ');
                                buf.extend_from_slice(format!("{}", k as i32).as_bytes());
                                buf.push(b' ');
                                buf.extend_from_slice(&ty);
                                buf.truncate(254); // snprintf(Buffer, 255, ...)
                                self.set_data_row_col(i, id_field, Some(&buf));
                            }
                        }
                    }
                }
            }
        }

        self.n_table = n_old_table;
    }

    /// C: `cmsIT8LoadFromMem`. Parses an IT8 / CGATS text held in memory. `$INCLUDE` fails, as no resolver is set;
    /// see [`It8::load_from_mem_with`].
    pub fn load_from_mem(ctx: &Context, data: &[u8]) -> Result<It8> {
        Self::load_from_mem_with(ctx, data, None)
    }

    /// C: `cmsIT8LoadFromMem`, with an include resolver for `$INCLUDE`. An empty buffer, a block that does not
    /// look like CGATS (`is_my_block` is 0) and a syntax error are all `Err` (C returns NULL).
    pub fn load_from_mem_with(
        ctx: &Context,
        data: &[u8],
        resolver: Option<Box<dyn IncludeResolver>>,
    ) -> Result<It8> {
        if data.is_empty() {
            return Err(Error::new(ErrorCode::Null, "cmsIT8LoadFromMem: empty buffer"));
        }
        let ty = is_my_block(data);
        if ty == 0 {
            return Err(Error::new(ErrorCode::BadSignature, "not a CGATS/IT8 file"));
        }

        let mut it8 = It8::new(ctx);
        it8.resolver = resolver;
        // C: strncpy stops at the first NUL; the memory source reads 0 as end of input as well.
        let block: Vec<u8> = string_ptr(data).to_vec();
        it8.file_stack[0].file_name = Vec::new();
        it8.file_stack[0].source = InputSource::Memory { buf: block, pos: 0 };

        if !it8.parse_it8(ty - 1 != 0) {
            return Err(it8
                .last_error
                .take()
                .unwrap_or_else(|| Error::new(ErrorCode::CorruptionDetected, "CGATS parse error")));
        }

        it8.cook_pointers();
        it8.n_table = 0;
        Ok(it8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &[u8] = b"CGATS.17\nWEIGHTING_FUNCTION \"a, b ; c ,d;,x\"\nNUMBER_OF_FIELDS 2\n\
BEGIN_DATA_FORMAT\nSAMPLE_ID X\nEND_DATA_FORMAT\nNUMBER_OF_SETS 2\nBEGIN_DATA\nA 1\nB 2\nEND_DATA\n";

    #[test]
    fn loads_basic_table() {
        let it8 = It8::load_from_mem(&Context::new(), SRC).unwrap();
        assert_eq!(it8.get_sheet_type(), b"CGATS.17");
        assert_eq!(it8.get_data_row_col(1, 1), Some(&b"2"[..]));
        assert_eq!(it8.get_property_multi(b"WEIGHTING_FUNCTION", Some(b"a")), Some(&b"b"[..]));
        assert_eq!(it8.get_property_multi(b"WEIGHTING_FUNCTION", Some(b"c")), Some(&b"d"[..]));
        assert_eq!(it8.n_table, 0);
    }

    #[test]
    fn rejects_non_cgats_and_count_mismatch() {
        assert!(It8::load_from_mem(&Context::new(), b"tiny").is_err());
        assert!(It8::load_from_mem(&Context::new(), b"").is_err());
        let bad = b"CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 3\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\nEND_DATA\n";
        let e = It8::load_from_mem(&Context::new(), bad).err().unwrap();
        assert!(e.msg.contains("NUMBER_OF_SETS was 3, found 1"));
    }

    #[test]
    fn is_my_block_rules() {
        assert_eq!(is_my_block(b"CGATS.17\nxx"), 1);
        assert_eq!(is_my_block(b"A B\nxxxxxxxxx"), 2);
        assert_eq!(is_my_block(b"A B C\nxxxxxxxx"), 0);
        assert_eq!(is_my_block(b"A \"B\nxxxxxxxxx"), 0);
        assert_eq!(is_my_block(b"short\n"), 0);
        assert_eq!(is_my_block(&[b'a'; 200]), 0);
    }

    #[test]
    fn label_cells_are_cooked() {
        let src =
            b"CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nLABEL\nEND_DATA_FORMAT\n\
BEGIN_DATA\nORIGINATOR\nEND_DATA\nT2\nORIGINATOR \"me\"\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\n\
BEGIN_DATA_FORMAT\nSAMPLE_ID\nEND_DATA_FORMAT\nBEGIN_DATA\nq\nEND_DATA\n";
        let it8 = It8::load_from_mem(&Context::new(), src).unwrap();
        assert_eq!(it8.tables[0].data.as_ref().unwrap()[0].as_deref(), Some(&b"ORIGINATOR 1 me"[..]));
    }
}
