//! cgats::write: the serializer of `src/cmscgats.c` (`WriteStr`, `Writef`, `WriteHeader`, `WriteDataFormat`,
//! `WriteData`, `cmsIT8SaveToMem`, and the byte part of `cmsIT8SaveToFile`). Unit: cgats-writer.
//!
//! The C `SAVESTREAM` becomes [`Sink`], which has three modes:
//! - [`Mode::Count`]: C `Base == NULL`. Only the byte count is kept.
//! - [`Mode::Bounded`]: C `Base` with `Max`. A write is stored only while the running count stays at or below `Max`.
//!   A write that crosses `Max` is dropped whole, and so is every later write, because the count never goes back.
//! - [`Mode::Store`]: the file path. Every byte is kept. lcms-std copies the bytes to the file.
//!
//! The file itself (`fopen`, `fwrite`, `fclose`) is lcms-std's job. Core returns the bytes, and
//! [`It8::save_to_vec_partial`] also reports the partial output that C would leave in a failed file.
//!
//! FIDELITY: `Writef` formats into a 4095-byte buffer, so each formatted piece is cut to 4094 bytes. The cut
//! is kept. `%X` of a negative `satoi` result prints the unsigned 32-bit value. A comment line is written one
//! byte at a time, as C does.
//!
//! The `CMS_STRICT_CGATS` output (`KEYWORD "name"` lines) is compiled out in the C reference build, so it is not
//! ported.

use alloc::format;
use alloc::vec::Vec;

use super::data::satob;
use super::keylist::{add_available_property, is_available_on_list};
use super::strings::{satoi, string_ptr};
use super::types::{It8, WriteMode};
use crate::cfmt::truncate_snprintf;
use crate::context::Context;
use crate::error::{signal_error, Error, ErrorCode, Result};

/// C: the size of the `Buffer[4096]` in `Writef`. `vsnprintf(Buffer, 4095, ...)` keeps 4094 bytes.
const WRITEF_SIZE: usize = 4095;

/// The overflow text of C `WriteStr`.
const OVERFLOW_MSG: &str = "Write to memory overflows in CGATS parser";

/// C: `SAVESTREAM`'s `Base` and `Max` decide the mode. `Store` is the file stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// C: `Base == NULL` and no stream. Counts only.
    Count,
    /// C: `Base != NULL`. Stores a write only while `used <= max`.
    Bounded { max: u32 },
    /// C: `stream != NULL`. Stores everything.
    Store,
}

/// C: `SAVESTREAM`. `out` holds the stored bytes, `used` is C `Used`.
struct Sink {
    out: Vec<u8>,
    used: u32,
    mode: Mode,
    /// The context for the overflow message (C `cmsSignalError(0, ...)`). `None` logs nowhere.
    ctx: Option<Context>,
}

impl Sink {
    fn new(mode: Mode, ctx: Option<Context>) -> Sink {
        Sink { out: Vec::new(), used: 0, mode, ctx }
    }

    /// C: `WriteStr`. `Used` always grows by the length. The bytes are stored by the mode's rule.
    fn write_str(&mut self, s: &[u8]) {
        // C: `f->Used += len` on a cmsUInt32Number, so it wraps.
        self.used = self.used.wrapping_add(s.len() as u32);
        match self.mode {
            Mode::Count => {}
            Mode::Store => self.out.extend_from_slice(s),
            Mode::Bounded { max } => {
                if self.used > max {
                    if let Some(ctx) = &self.ctx {
                        let _ = signal_error(ctx, ErrorCode::Write, OVERFLOW_MSG);
                    }
                    return;
                }
                self.out.extend_from_slice(s);
            }
        }
    }
}

/// C: `Writef`. Joins `parts` as `vsnprintf` would format them, keeps only the first 4094 bytes, and writes them.
fn writef(sink: &mut Sink, parts: &[&[u8]]) {
    let mut buf: Vec<u8> = Vec::new();
    for p in parts {
        buf.extend_from_slice(p);
    }
    truncate_snprintf(&mut buf, WRITEF_SIZE);
    sink.write_str(&buf);
}

impl It8 {
    /// The index of the current table. `set_table` keeps `n_table` in range, so the fallback is never used.
    fn table_index(&self) -> usize {
        let n = self.n_table as usize;
        if n < self.tables.len() {
            n
        } else {
            0
        }
    }

    /// C: `WriteHeader`. Writes the sheet type, then every header property in list order.
    ///
    /// Side effect as in C: a keyword that is not in `ValidKeywords` is added there with `WRITE_UNCOOKED`.
    /// The output is not changed by that.
    fn write_header(&mut self, sink: &mut Sink) {
        let t = self.table_index();
        let sheet = string_ptr(&self.tables[t].sheet_type).to_vec();
        sink.write_str(&sheet);
        sink.write_str(b"\n");

        let count = self.tables[t].header.len();
        for i in 0..count {
            // Copy the entry: adding to ValidKeywords below needs `&mut self`.
            let p = self.tables[t].header[i].clone();

            if p.keyword.first() == Some(&b'#') {
                sink.write_str(b"#\n# ");
                // DIVERGENCE(cgats-writer): C reads `*Pt` from a NULL comment value and crashes. Here a NULL value
                // writes an empty comment.
                let text: &[u8] = p.value.as_deref().map(string_ptr).unwrap_or(&[]);
                for &c in text {
                    // C: Writef(fp, "%c", *Pt). One byte per call, which the 4094-byte cut does not touch.
                    sink.write_str(&[c]);
                    if c == b'\n' {
                        sink.write_str(b"# ");
                    }
                }
                sink.write_str(b"\n#\n");
                continue;
            }

            let (known, _) = is_available_on_list(&self.valid_keywords, &p.keyword, None);
            if !known {
                // C: AddAvailableProperty(it8, Keyword, WRITE_UNCOOKED). The result is not used.
                let _ = add_available_property(self, &p.keyword, WriteMode::Uncooked);
            }

            let keyword = string_ptr(&p.keyword);
            sink.write_str(keyword);
            if let Some(value) = p.value.as_deref() {
                let v = string_ptr(value);
                match p.write_as {
                    WriteMode::Uncooked => writef(sink, &[b"\t", v]),
                    WriteMode::Stringify => writef(sink, &[b"\t\"", v, b"\""]),
                    WriteMode::Hexadecimal => {
                        // C: "\t0x%X" with the int result of satoi, printed as unsigned.
                        let hex = format!("{:X}", satoi(Some(v)) as u32);
                        writef(sink, &[b"\t0x", hex.as_bytes()]);
                    }
                    WriteMode::Binary => {
                        let bin = satob(Some(v));
                        writef(sink, &[b"\t0b", &bin]);
                    }
                    WriteMode::Pair => {
                        // FIDELITY: a NULL subkey prints "(null)" through `%s` in the libc of the reference build,
                        // so it is kept (cmsIT8SetPropertyMulti accepts a NULL subkey).
                        let sub: &[u8] = match p.subkey.as_deref() {
                            Some(s) => string_ptr(s),
                            None => b"(null)",
                        };
                        writef(sink, &[b"\t\"", sub, b",", v, b"\""]);
                    }
                }
            }
            sink.write_str(b"\n");
        }
    }

    /// C: `WriteDataFormat`. Writes the `BEGIN_DATA_FORMAT` block. Nothing is written when `DataFormat` is not
    /// allocated.
    fn write_data_format(&self, sink: &mut Sink) {
        let t = &self.tables[self.table_index()];
        let Some(df) = t.data_format.as_ref() else {
            return;
        };
        sink.write_str(b"BEGIN_DATA_FORMAT\n");
        sink.write_str(b" ");
        let n = satoi(self.get_property(b"NUMBER_OF_FIELDS"));
        if n <= t.n_samples {
            for i in 0..n {
                // A NULL label writes " " (C `WriteStr(NULL)`). `i` is never negative here.
                let label: &[u8] = df.get(i as usize).and_then(|c| c.as_deref()).unwrap_or(b" ");
                sink.write_str(label);
                sink.write_str(if i == n - 1 { b"\n" } else { b"\t" });
            }
        }
        sink.write_str(b"END_DATA_FORMAT\n");
    }

    /// C: `WriteData`. Writes the `BEGIN_DATA` block. A cell with a space is quoted, and a NULL cell writes `""`.
    /// Nothing is written when `Data` is not allocated.
    fn write_data(&self, sink: &mut Sink) {
        let t = &self.tables[self.table_index()];
        let Some(data) = t.data.as_ref() else {
            return;
        };
        sink.write_str(b"BEGIN_DATA\n");
        let n_patches = satoi(self.get_property(b"NUMBER_OF_SETS"));
        if n_patches <= t.n_patches {
            for i in 0..n_patches {
                sink.write_str(b" ");
                for j in 0..t.n_samples {
                    let idx = i as usize * t.n_samples as usize + j as usize;
                    match data.get(idx).and_then(|c| c.as_deref()) {
                        None => sink.write_str(b"\"\""),
                        Some(cell) => {
                            let cell = string_ptr(cell);
                            if cell.contains(&b' ') {
                                sink.write_str(b"\"");
                                sink.write_str(cell);
                                sink.write_str(b"\"");
                            } else {
                                sink.write_str(cell);
                            }
                        }
                    }
                    sink.write_str(if j == t.n_samples - 1 { b"\n" } else { b"\t" });
                }
            }
        }
        sink.write_str(b"END_DATA\n");
    }

    /// C: `cmsIT8SaveToMem`. Writes every table into `mem`, and returns the `BytesNeeded` value C stores: the total
    /// size including the terminating NUL.
    ///
    /// `mem` is the caller's buffer, and `bytes_needed` is the buffer size the caller passes in C (`*BytesNeeded`).
    /// `None` counts only, as C does with a NULL `MemPtr`. A write that crosses the limit is dropped whole and
    /// logged, as in C `WriteStr`. The NUL goes at the end of what was written.
    ///
    /// DIVERGENCE(cgats-writer): C trusts `*BytesNeeded` and writes past a shorter buffer. Here the limit is also
    /// capped at `mem.len() - 1`, so the write stays in the buffer. The returned count is still the full size. An
    /// empty `mem` gets no NUL.
    ///
    /// Side effect as in C: `n_table` ends at the last table.
    pub fn save_to_mem(&mut self, mem: Option<&mut [u8]>, bytes_needed: u32) -> u32 {
        let ctx = self.ctx.clone();
        let mode = match &mem {
            None => Mode::Count,
            Some(b) => {
                // C: Max = BytesNeeded - 1 when BytesNeeded > 0, else 0.
                let max = if bytes_needed > 0 { bytes_needed - 1 } else { 0 };
                // DIVERGENCE(cgats-writer): capped at the buffer, so a short buffer is never written past its end.
                // An empty buffer stores nothing and gets no NUL.
                let cap = if b.is_empty() { 0 } else { (b.len() - 1).min(u32::MAX as usize) as u32 };
                Mode::Bounded { max: max.min(cap) }
            }
        };

        let mut sink = Sink::new(mode, ctx);
        let n = self.tables.len();
        for i in 0..n {
            // C: cmsIT8SetTable(hIT8, i). The index is always in range, so the result is not checked.
            let _ = self.set_table(i as u32);
            self.write_header(&mut sink);
            self.write_data_format(&mut sink);
            self.write_data(&mut sink);
        }

        // C: sd.Used++ (the terminating NUL).
        sink.used = sink.used.wrapping_add(1);

        if let Some(b) = mem {
            if !b.is_empty() {
                let len = sink.out.len();
                b[..len].copy_from_slice(&sink.out);
                b[len] = 0;
            }
        }
        sink.used
    }

    /// C: the body of `cmsIT8SaveToFile`, without the file. Returns the bytes that C writes to the file, and
    /// `false` when C stops early. C stops when a table has no DATA or no DATA_FORMAT, and it leaves the earlier
    /// tables in the file. So the returned bytes are what the file would hold.
    ///
    /// Side effect as in C: `n_table` moves while the tables are written.
    pub fn save_to_vec_partial(&mut self) -> (Vec<u8>, bool) {
        let mut sink = Sink::new(Mode::Store, None);
        let n = self.tables.len();
        for i in 0..n {
            if self.set_table(i as u32) < 0 {
                return (sink.out, false);
            }
            let t = &self.tables[self.table_index()];
            // C: "Check for wrong data".
            if t.data.is_none() || t.data_format.is_none() {
                return (sink.out, false);
            }
            self.write_header(&mut sink);
            self.write_data_format(&mut sink);
            self.write_data(&mut sink);
        }
        (sink.out, true)
    }

    /// C: `cmsIT8SaveToFile` without the file. Returns the bytes for the file, or an error when a table has no
    /// DATA or no DATA_FORMAT. C returns `FALSE` there and logs nothing. See [`It8::save_to_vec_partial`] for the
    /// partial bytes.
    pub fn save_to_vec(&mut self) -> Result<Vec<u8>> {
        match self.save_to_vec_partial() {
            (bytes, true) => Ok(bytes),
            (_, false) => Err(Error::new(ErrorCode::Write, "CGATS table has no DATA or DATA_FORMAT")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn new_it8() -> It8 {
        It8::new(&Context::new())
    }

    /// Joins byte lines, each ending with a newline. Explicit literals keep their leading spaces, which a
    /// `\` line continuation would strip.
    fn lines(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    /// A table with the header, the DATA_FORMAT and the DATA block filled in: 2 columns, 1 patch.
    fn full_it8() -> It8 {
        let mut it8 = new_it8();
        assert!(it8.set_property_str(b"ORIGINATOR", b"Me"));
        assert!(it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"2")));
        assert!(it8.set_property_uncooked(b"NUMBER_OF_SETS", Some(b"1")));
        assert!(it8.set_data_format(0, Some(b"SAMPLE_ID")));
        assert!(it8.set_data_format(1, Some(b"RGB_R")));
        assert!(it8.set_data_row_col(0, 0, Some(b"P 1")));
        assert!(it8.set_data_row_col(0, 1, Some(b"42")));
        it8
    }

    #[test]
    fn empty_table_writes_only_the_sheet_type() {
        let mut it8 = new_it8();
        // No DATA and no DATA_FORMAT: the file path fails, the memory path writes the header only.
        assert_eq!(it8.save_to_vec_partial(), (Vec::new(), false));
        assert!(it8.save_to_vec().is_err());
        assert_eq!(it8.save_to_mem(None, 0), 10);
        let mut buf = vec![0xAAu8; 10];
        assert_eq!(it8.save_to_mem(Some(&mut buf), 10), 10);
        assert_eq!(&buf[..], &b"CGATS.17\n\0"[..]);
    }

    #[test]
    fn full_table_layout() {
        let mut it8 = full_it8();
        let want = lines(&[
            b"CGATS.17\n",
            b"ORIGINATOR\t\"Me\"\n",
            b"NUMBER_OF_FIELDS\t2\n",
            b"NUMBER_OF_SETS\t1\n",
            b"BEGIN_DATA_FORMAT\n",
            b" SAMPLE_ID\tRGB_R\n",
            b"END_DATA_FORMAT\n",
            b"BEGIN_DATA\n",
            b" \"P 1\"\t42\n",
            b"END_DATA\n",
        ]);
        let bytes = it8.save_to_vec().unwrap();
        assert_eq!(bytes, want);
        assert_eq!(it8.n_table, 0);
    }

    #[test]
    fn null_labels_and_cells_write_space_and_empty_quotes() {
        let mut it8 = new_it8();
        assert!(it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"2")));
        assert!(it8.set_property_uncooked(b"NUMBER_OF_SETS", Some(b"2")));
        assert!(it8.set_data_format(0, Some(b"A")));
        // Column 1 has no label: DataFormat is allocated, the label stays NULL.
        assert!(it8.set_data_row_col(1, 0, Some(b"x")));
        let bytes = it8.save_to_vec().unwrap();
        let want = lines(&[
            b"CGATS.17\n",
            b"NUMBER_OF_FIELDS\t2\n",
            b"NUMBER_OF_SETS\t2\n",
            b"BEGIN_DATA_FORMAT\n",
            b" A\t \n",
            b"END_DATA_FORMAT\n",
            b"BEGIN_DATA\n",
            b" \"\"\t\"\"\n",
            b" x\t\"\"\n",
            b"END_DATA\n",
        ]);
        assert_eq!(bytes, want);
    }

    #[test]
    fn comment_lines_are_split_at_newlines() {
        let mut it8 = new_it8();
        assert!(it8.set_comment(b"a\nb"));
        let mut sink = Sink::new(Mode::Store, None);
        it8.write_header(&mut sink);
        let want = lines(&[b"CGATS.17\n", b"#\n", b"# a\n", b"# b\n", b"#\n"]);
        assert_eq!(sink.out, want);
    }

    #[test]
    fn write_modes_format_values() {
        let mut it8 = new_it8();
        assert!(it8.set_property_hex(b"H", 255));
        assert!(it8.set_property_uncooked(b"U", Some(b"a b")));
        assert!(it8.set_property_multi(b"WEIGHTING_FUNCTION", Some(b"1"), Some(b"x")));
        // A Binary entry is not reachable from the API, so it is added with the lists.
        super::super::keylist::add_to_list(
            &mut it8.tables[0].header,
            b"B",
            None,
            Some(b"5"),
            WriteMode::Binary,
        )
        .unwrap();
        let mut sink = Sink::new(Mode::Store, None);
        it8.write_header(&mut sink);
        let want = lines(&[
            b"CGATS.17\n",
            b"H\t0xFF\n",
            b"U\ta b\n",
            b"WEIGHTING_FUNCTION\t\"1,x\"\n",
            b"B\t0b101\n",
        ]);
        assert_eq!(sink.out, want);
    }

    #[test]
    fn pair_with_null_subkey_prints_libc_null_text() {
        let mut it8 = new_it8();
        assert!(it8.set_property_multi(b"WEIGHTING_FUNCTION", None, Some(b"x")));
        let mut sink = Sink::new(Mode::Store, None);
        it8.write_header(&mut sink);
        let want = lines(&[b"CGATS.17\n", b"WEIGHTING_FUNCTION\t\"(null),x\"\n"]);
        assert_eq!(sink.out, want);
    }

    #[test]
    fn hex_of_negative_and_huge_values() {
        let mut it8 = new_it8();
        assert!(it8.set_property_uncooked(b"A", Some(b"-1")));
        assert!(it8.set_property_uncooked(b"B", Some(b"2147483647")));
        assert!(it8.set_property_uncooked(b"C", Some(b"-2147483647")));
        assert!(it8.set_property_uncooked(b"D", Some(b"junk")));
        // The modes are changed by hand, as a parsed file gives them.
        for k in it8.tables[0].header.iter_mut() {
            k.write_as = WriteMode::Hexadecimal;
        }
        let mut sink = Sink::new(Mode::Store, None);
        it8.write_header(&mut sink);
        // satoi clamps to +-0x7ffffff0. The hex digits are the unsigned 32-bit value.
        let want =
            lines(&[b"CGATS.17\n", b"A\t0xFFFFFFFF\n", b"B\t0x7FFFFFF0\n", b"C\t0x80000010\n", b"D\t0x0\n"]);
        assert_eq!(sink.out, want);
    }

    #[test]
    fn binary_of_negative_value_is_32_bits() {
        assert_eq!(satob(Some(b"-1")), vec![b'1'; 32]);
        assert_eq!(satob(Some(b"0")), b"0".to_vec());
        assert_eq!(satob(None), b"0".to_vec());
    }

    #[test]
    fn writef_keeps_4094_bytes() {
        let mut it8 = new_it8();
        let long = vec![b'x'; 5000];
        assert!(it8.set_property_uncooked(b"K", Some(&long)));
        let mut sink = Sink::new(Mode::Store, None);
        it8.write_header(&mut sink);
        // "\t" plus 5000 bytes, cut to 4094 bytes.
        let mut want = b"CGATS.17\nK\t".to_vec();
        want.extend(core::iter::repeat(b'x').take(4093));
        want.push(b'\n');
        assert_eq!(sink.out, want);
    }

    #[test]
    fn stringify_cut_applies_to_quotes_too() {
        let mut it8 = new_it8();
        let long = vec![b'y'; 5000];
        assert!(it8.set_property_str(b"K", &long));
        let mut sink = Sink::new(Mode::Store, None);
        it8.write_header(&mut sink);
        // "\t\"" plus 5000 bytes, cut to 4094 bytes: the closing quote is lost.
        let mut want = b"CGATS.17\nK\t\"".to_vec();
        want.extend(core::iter::repeat(b'y').take(4092));
        want.push(b'\n');
        assert_eq!(sink.out, want);
    }

    #[test]
    fn bounded_sink_drops_the_crossing_write_and_all_later_ones() {
        // Max = 8: "CGATS.17" (8 bytes) fits. The "\n" that follows crosses Max and is dropped.
        let mut sink = Sink::new(Mode::Bounded { max: 8 }, None);
        sink.write_str(b"CGATS.17");
        sink.write_str(b"\n");
        sink.write_str(b"");
        assert_eq!(sink.out, b"CGATS.17".to_vec());
        assert_eq!(sink.used, 9);
    }

    #[test]
    fn mem_two_pass_protocol() {
        let mut it8 = full_it8();
        let needed = it8.save_to_mem(None, 0);
        let want = it8.save_to_vec().unwrap();
        assert_eq!(needed as usize, want.len() + 1);

        // Exact size: all bytes and the NUL.
        let mut buf = vec![0xAAu8; needed as usize];
        assert_eq!(it8.save_to_mem(Some(&mut buf), needed), needed);
        assert_eq!(&buf[..want.len()], &want[..]);
        assert_eq!(buf[want.len()], 0);

        // One byte short: the last write ("END_DATA\n") crosses the limit and is dropped. The NUL goes where the
        // stored bytes end, and the rest of the buffer is untouched.
        let mut buf = vec![0xAAu8; needed as usize - 1];
        assert_eq!(it8.save_to_mem(Some(&mut buf), needed - 1), needed);
        let cut = want.len() - b"END_DATA\n".len();
        assert_eq!(&buf[..cut], &want[..cut]);
        assert_eq!(buf[cut], 0);
        assert!(buf[cut + 1..].iter().all(|&b| b == 0xAA));
    }

    #[test]
    fn mem_size_one_gets_only_the_nul() {
        let mut it8 = full_it8();
        let needed = it8.save_to_mem(None, 0);
        let mut buf = [0xAAu8; 1];
        assert_eq!(it8.save_to_mem(Some(&mut buf), 1), needed);
        assert_eq!(buf, [0]);
    }

    #[test]
    fn mem_with_shorter_buffer_than_declared_is_capped() {
        // DIVERGENCE(cgats-writer) check: the declared size is 100, the buffer has 9 bytes. C would write past it.
        // The header "CGATS.17\n" is 9 bytes, so the first write fits and the "\n" is dropped.
        let mut it8 = new_it8();
        let needed = it8.save_to_mem(None, 0);
        let mut buf = [0xAAu8; 9];
        assert_eq!(it8.save_to_mem(Some(&mut buf), 100), needed);
        assert_eq!(&buf[..8], &b"CGATS.17"[..]);
        assert_eq!(buf[8], 0);
    }

    #[test]
    fn mem_empty_buffer_writes_nothing() {
        let mut it8 = full_it8();
        let needed = it8.save_to_mem(None, 0);
        let mut empty: [u8; 0] = [];
        assert_eq!(it8.save_to_mem(Some(&mut empty), 0), needed);
    }

    #[test]
    fn partial_file_keeps_earlier_tables() {
        let mut it8 = full_it8();
        // Table 1 has no DATA, so the file stops after table 0.
        assert_eq!(it8.set_table(1), 1);
        assert!(it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"1")));
        let (bytes, ok) = it8.save_to_vec_partial();
        assert!(!ok);
        let full = full_it8().save_to_vec().unwrap();
        assert_eq!(bytes, full);
    }
}
