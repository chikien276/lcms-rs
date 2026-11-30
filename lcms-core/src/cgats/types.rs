//! cgats::types: type definitions and constant tables of `src/cmscgats.c` (IT8.7 / CGATS.17 and the
//! Cube LUT keyword set). Unit: cgats-types-tables.
//!
//! C: `SYMBOL`, `WRITEMODE`, `KEYWORD`, `PROPERTY`, `KEYVALUE`, `TABLE`, `FILECTX`, `cmsIT8`,
//! `TabKeysIT8`, `TabKeysCUBE`, `PredefinedProperties`, `PredefinedSampleID`, `BinSrchKey`.
//!
//! Replacements (port/analysis/cmscgats-a.md section 3): the arena, `OWNEDMEM`, `SUBALLOCATOR` and `ContextID`
//! are dropped, and `Tab[MAXTABLES]` is a `Vec<Table>`. Strings are byte vectors, because C strings are bytes
//! and the C truncation rules count bytes. The `FILE*` input is an [`InputSource`], which lcms-core fills with
//! memory and lcms-std fills with a [`ByteStream`].
//!
//! FIDELITY: the keyword tables keep C order. `TabKeysCUBE` is NOT sorted, and [`bin_srch_key`] reproduces
//! the C results on it (D14).

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use crate::error::strcasecmp;

/// C: `MAXID` (identifier buffer size, also the size of `DoubleFormatter`).
pub const MAXID: usize = 128;
/// C: `MAXSTR` (string and sheet type buffer size; SheetType holds at most `MAXSTR - 1` bytes).
pub const MAXSTR: usize = 1024;
/// C: `MAXTABLES` (tables per stream; `AllocTable` refuses to exceed `MAXTABLES - 1`).
pub const MAXTABLES: usize = 255;
/// C: `MAXINCLUDE` (depth of the include stack).
pub const MAXINCLUDE: usize = 20;
/// C: `DEFAULT_DBL_FORMAT`, the initial `DoubleFormatter`.
pub const DEFAULT_DBL_FORMAT: &str = "%.10g";

/// C: `SYMBOL`. The discriminants equal the C enum values. The Cube symbols share the enum, as in C.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    /// C: `SUNDEFINED`.
    Undefined = 0,
    /// C: `SINUM` (integer).
    INum = 1,
    /// C: `SDNUM` (real).
    DNum = 2,
    /// C: `SIDENT` (identifier).
    Ident = 3,
    /// C: `SSTRING` (quoted string).
    Str = 4,
    /// C: `SCOMMENT`.
    Comment = 5,
    /// C: `SEOLN` (end of line).
    Eoln = 6,
    /// C: `SEOF` (end of stream).
    Eof = 7,
    /// C: `SSYNERROR` (syntax error on the stream).
    SynError = 8,
    /// C: `SBEGIN_DATA`.
    BeginData = 9,
    /// C: `SBEGIN_DATA_FORMAT`.
    BeginDataFormat = 10,
    /// C: `SEND_DATA`.
    EndData = 11,
    /// C: `SEND_DATA_FORMAT`.
    EndDataFormat = 12,
    /// C: `SKEYWORD`.
    Keyword = 13,
    /// C: `SDATA_FORMAT_ID`.
    DataFormatId = 14,
    /// C: `SINCLUDE` (`$INCLUDE` or `.INCLUDE`).
    Include = 15,
    /// C: `SDOMAIN_MAX` (Cube).
    DomainMax = 16,
    /// C: `SDOMAIN_MIN` (Cube).
    DomainMin = 17,
    /// C: `S_LUT1D_SIZE` (Cube).
    Lut1dSize = 18,
    /// C: `S_LUT1D_INPUT_RANGE` (Cube).
    Lut1dInputRange = 19,
    /// C: `S_LUT3D_SIZE` (Cube).
    Lut3dSize = 20,
    /// C: `S_LUT3D_INPUT_RANGE` (Cube).
    Lut3dInputRange = 21,
    /// C: `S_LUT_IN_VIDEO_RANGE` (Cube).
    LutInVideoRange = 22,
    /// C: `S_LUT_OUT_VIDEO_RANGE` (Cube).
    LutOutVideoRange = 23,
    /// C: `STITLE` (Cube).
    Title = 24,
}

/// C: `WRITEMODE`. How a property value is written back. The discriminants equal the C enum values.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WriteMode {
    /// C: `WRITE_UNCOOKED`. Written as is, without quotes.
    Uncooked = 0,
    /// C: `WRITE_STRINGIFY`. Written in double quotes.
    Stringify = 1,
    /// C: `WRITE_HEXADECIMAL`.
    Hexadecimal = 2,
    /// C: `WRITE_BINARY`.
    Binary = 3,
    /// C: `WRITE_PAIR`. The value is a `name,value` pair written with its subkey.
    Pair = 4,
}

/// C: `KEYVALUE`, one property of a header or a dictionary entry.
///
/// The C `Next` link is replaced by the order of a `Vec<KeyVal>`. The C `NextSubkey` link is kept as an index
/// into the same vector ([`KeyVal::next_subkey`]), because C links a new subkey node to the list tail even
/// when the tail has another keyword, and lookups follow that link (DIVERGENCE(cgats-keylist): representation
/// only, behaviour is identical). Build lists with `cgats::keylist::add_to_list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyVal {
    /// C: `Keyword`. Compared case-insensitively. A keyword starting with `#` is a comment.
    pub keyword: Vec<u8>,
    /// C: `Subkey`. `None` is C `NULL`, meaning a plain key.
    pub subkey: Option<Vec<u8>>,
    /// C: `Value`. `None` is C `NULL`.
    pub value: Option<Vec<u8>>,
    /// C: `WriteAs`.
    pub write_as: WriteMode,
    /// C: `NextSubkey`, as the index of the linked entry in the same vector.
    pub next_subkey: Option<usize>,
}

/// C: `TABLE`. One data table of a stream, with its header properties and its data grid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// C: `SheetType` (the first row of the IT8 file). At most `MAXSTR - 1` bytes.
    pub sheet_type: Vec<u8>,
    /// C: `nSamples` (columns).
    pub n_samples: i32,
    /// C: `nPatches` (rows).
    pub n_patches: i32,
    /// C: `SampleID`. Index of the column that holds the sample ID.
    pub sample_id: i32,
    /// C: `HeaderList`. The properties of this table.
    pub header: Vec<KeyVal>,
    /// C: `DataFormat`. `None` is C `NULL` (not allocated yet). Otherwise one label per column.
    pub data_format: Option<Vec<Option<Vec<u8>>>>,
    /// C: `Data`. `None` is C `NULL`. Otherwise `(n_samples + 1) * (n_patches + 1)` cells, row by row.
    pub data: Option<Vec<Option<Vec<u8>>>>,
}

/// C: `KEYWORD`. One entry of a keyword table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keyword {
    /// C: `id`. ASCII, compared case-insensitively.
    pub id: &'static str,
    /// C: `sy`.
    pub sy: Symbol,
}

/// C: `PROPERTY`. One entry of `PredefinedProperties`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Property {
    /// C: `id`.
    pub id: &'static str,
    /// C: `as`. How values of this property are written.
    pub write_as: WriteMode,
}

/// C: `TabKeysIT8`. IT8 keywords. Sorted under `cmsstrcasecmp`, as the binary search requires.
pub static TAB_KEYS_IT8: [Keyword; 8] = [
    Keyword { id: "$INCLUDE", sy: Symbol::Include },
    Keyword { id: ".INCLUDE", sy: Symbol::Include },
    Keyword { id: "BEGIN_DATA", sy: Symbol::BeginData },
    Keyword { id: "BEGIN_DATA_FORMAT", sy: Symbol::BeginDataFormat },
    Keyword { id: "DATA_FORMAT_IDENTIFIER", sy: Symbol::DataFormatId },
    Keyword { id: "END_DATA", sy: Symbol::EndData },
    Keyword { id: "END_DATA_FORMAT", sy: Symbol::EndDataFormat },
    Keyword { id: "KEYWORD", sy: Symbol::Keyword },
];

/// C: `TabKeysCUBE`. Cube keywords, in the C order. NOT sorted under `cmsstrcasecmp`
/// (`LUT_1D_SIZE` sorts after `LUT_1D_INPUT_RANGE`). Keep this order: the binary search depends on it.
pub static TAB_KEYS_CUBE: [Keyword; 9] = [
    Keyword { id: "DOMAIN_MAX", sy: Symbol::DomainMax },
    Keyword { id: "DOMAIN_MIN", sy: Symbol::DomainMin },
    Keyword { id: "LUT_1D_SIZE", sy: Symbol::Lut1dSize },
    Keyword { id: "LUT_1D_INPUT_RANGE", sy: Symbol::Lut1dInputRange },
    Keyword { id: "LUT_3D_SIZE", sy: Symbol::Lut3dSize },
    Keyword { id: "LUT_3D_INPUT_RANGE", sy: Symbol::Lut3dInputRange },
    Keyword { id: "LUT_IN_VIDEO_RANGE", sy: Symbol::LutInVideoRange },
    Keyword { id: "LUT_OUT_VIDEO_RANGE", sy: Symbol::LutOutVideoRange },
    Keyword { id: "TITLE", sy: Symbol::Title },
];

/// C: `PredefinedProperties`. Standard IT8 property names and their write modes, in C order.
pub static PREDEFINED_PROPERTIES: [Property; 26] = [
    Property { id: "NUMBER_OF_FIELDS", write_as: WriteMode::Uncooked },
    Property { id: "NUMBER_OF_SETS", write_as: WriteMode::Uncooked },
    Property { id: "ORIGINATOR", write_as: WriteMode::Stringify },
    Property { id: "FILE_DESCRIPTOR", write_as: WriteMode::Stringify },
    Property { id: "CREATED", write_as: WriteMode::Stringify },
    Property { id: "DESCRIPTOR", write_as: WriteMode::Stringify },
    Property { id: "DIFFUSE_GEOMETRY", write_as: WriteMode::Stringify },
    Property { id: "MANUFACTURER", write_as: WriteMode::Stringify },
    Property { id: "MANUFACTURE", write_as: WriteMode::Stringify },
    Property { id: "PROD_DATE", write_as: WriteMode::Stringify },
    Property { id: "SERIAL", write_as: WriteMode::Stringify },
    Property { id: "MATERIAL", write_as: WriteMode::Stringify },
    Property { id: "INSTRUMENTATION", write_as: WriteMode::Stringify },
    Property { id: "MEASUREMENT_SOURCE", write_as: WriteMode::Stringify },
    Property { id: "PRINT_CONDITIONS", write_as: WriteMode::Stringify },
    Property { id: "SAMPLE_BACKING", write_as: WriteMode::Stringify },
    Property { id: "CHISQ_DOF", write_as: WriteMode::Stringify },
    Property { id: "MEASUREMENT_GEOMETRY", write_as: WriteMode::Stringify },
    Property { id: "FILTER", write_as: WriteMode::Stringify },
    Property { id: "POLARIZATION", write_as: WriteMode::Stringify },
    Property { id: "WEIGHTING_FUNCTION", write_as: WriteMode::Pair },
    Property { id: "COMPUTATIONAL_PARAMETER", write_as: WriteMode::Pair },
    Property { id: "TARGET_TYPE", write_as: WriteMode::Stringify },
    Property { id: "COLORANT", write_as: WriteMode::Stringify },
    Property { id: "TABLE_DESCRIPTOR", write_as: WriteMode::Stringify },
    Property { id: "TABLE_NAME", write_as: WriteMode::Stringify },
];

/// C: `PredefinedSampleID`. Standard sample-ID column labels, in C order.
pub static PREDEFINED_SAMPLE_ID: [&str; 41] = [
    "SAMPLE_ID",
    "STRING",
    "CMYK_C",
    "CMYK_M",
    "CMYK_Y",
    "CMYK_K",
    "D_RED",
    "D_GREEN",
    "D_BLUE",
    "D_VIS",
    "D_MAJOR_FILTER",
    "RGB_R",
    "RGB_G",
    "RGB_B",
    "SPECTRAL_NM",
    "SPECTRAL_PCT",
    "SPECTRAL_DEC",
    "XYZ_X",
    "XYZ_Y",
    "XYZ_Z",
    "XYY_X",
    "XYY_Y",
    "XYY_CAPY",
    "LAB_L",
    "LAB_A",
    "LAB_B",
    "LAB_C",
    "LAB_H",
    "LAB_DE",
    "LAB_DE_94",
    "LAB_DE_CMC",
    "LAB_DE_2000",
    "MEAN_DE",
    "STDEV_X",
    "STDEV_Y",
    "STDEV_Z",
    "STDEV_L",
    "STDEV_A",
    "STDEV_B",
    "STDEV_DE",
    "CHI_SQD_PAR",
];

/// C: `cmsIT8` input source (`FILECTX::Stream` and the memory `Source` pointer).
pub enum InputSource {
    /// C: `Stream == NULL`. Bytes come from `buf`. `pos` is the next byte. The C reader stops at NUL, so
    /// reading past the end, or reaching a 0 byte, yields 0 (end of input).
    Memory { buf: Vec<u8>, pos: usize },
    /// C: `Stream != NULL`, a file opened by the host. `getc` returns `None` at end of stream.
    Stream(Box<dyn ByteStream>),
}

/// A byte source for [`InputSource::Stream`]. lcms-std implements it over files.
pub trait ByteStream: Send {
    /// C: `fgetc`. `None` is `EOF`.
    fn getc(&mut self) -> Option<u8>;
}

/// C: `FILECTX`. One level of the include stack.
pub struct FileCtx {
    /// C: `FileName` (`cmsMAX_PATH` bytes). Used in error messages.
    pub file_name: Vec<u8>,
    /// C: `Stream` / `Source`.
    pub source: InputSource,
}

/// C: `cmsIT8`, the state of one IT8 / CGATS / Cube handler. `ContextID`, the arena (`Allocator`, `MemorySink`)
/// and `MemoryBlock` are dropped. Ownership replaces them, and `Drop` replaces `cmsIT8Free`.
pub struct It8 {
    /// C: `Tab[0..TablesCount]`. `tables.len()` is C `TablesCount`. Limit: `MAXTABLES - 1` tables.
    pub tables: Vec<Table>,
    /// C: `nTable`, the index of the current table.
    pub n_table: u32,
    /// C: `IsCUBE`. Selects the Cube keyword table and the Cube parser.
    pub is_cube: bool,
    /// C: `sy`, the current parser symbol.
    pub sy: Symbol,
    /// C: `ch`, the current character. `0` is end of input, and `-1` is a stream EOF.
    pub ch: i32,
    /// C: `inum`, the last integer token.
    pub inum: i32,
    /// C: `dnum`, the last real token.
    pub dnum: f64,
    /// C: `id`, the identifier being read. At most `MAXSTR - 1` bytes.
    pub id: Vec<u8>,
    /// C: `str`, the string token being read.
    pub str_buf: Vec<u8>,
    /// C: `ValidKeywords`. Allowed header keywords, visible for the whole stream.
    pub valid_keywords: Vec<KeyVal>,
    /// C: `ValidSampleID`. Allowed sample-ID labels, visible for the whole stream.
    pub valid_sample_id: Vec<KeyVal>,
    /// C: `lineno`, the line counter for error messages.
    pub lineno: i32,
    /// C: `FileStack[0..=IncludeSP]`. The last element is the file being read. `FileStack[0]` is always present.
    pub file_stack: Vec<FileCtx>,
    /// C: `DoubleFormatter`, a printf-style format for real values. `DEFAULT_DBL_FORMAT` by default.
    pub double_formatter: Vec<u8>,
    /// Added by cgats-lexer. C: `ContextID`, only for `cmsSignalError`. `None` logs nowhere.
    pub ctx: Option<crate::context::Context>,
    /// Added by cgats-lexer. The last `SynError` message (C only logs it).
    pub last_error: Option<crate::error::Error>,
    /// Added by cgats-lexer. Opens `$INCLUDE` files. `None` makes every include fail with "File %s not found".
    pub resolver: Option<Box<dyn super::lexer::IncludeResolver>>,
}

impl It8 {
    /// C: `IncludeSP`, the index of the file being read (`file_stack.len() - 1`).
    pub fn include_sp(&self) -> usize {
        self.file_stack.len().saturating_sub(1)
    }
}

impl Default for It8 {
    /// C: the field values `cmsIT8Alloc` sets before it adds the predefined properties and sample IDs,
    /// which cgats-container-api does. The sheet type `CGATS.17` is also set there.
    fn default() -> Self {
        It8 {
            tables: vec![Table::default()],
            n_table: 0,
            is_cube: false,
            sy: Symbol::Undefined,
            ch: b' ' as i32,
            inum: 0,
            dnum: 0.0,
            id: Vec::new(),
            str_buf: Vec::new(),
            valid_keywords: Vec::new(),
            valid_sample_id: Vec::new(),
            lineno: 1,
            file_stack: vec![FileCtx {
                file_name: Vec::new(),
                source: InputSource::Memory { buf: Vec::new(), pos: 0 },
            }],
            double_formatter: DEFAULT_DBL_FORMAT.as_bytes().to_vec(),
            ctx: None,
            last_error: None,
            resolver: None,
        }
    }
}

/// The keyword table the parser uses: [`TAB_KEYS_CUBE`] when `is_cube`, else [`TAB_KEYS_IT8`].
pub fn keyword_table(is_cube: bool) -> &'static [Keyword] {
    if is_cube {
        &TAB_KEYS_CUBE
    } else {
        &TAB_KEYS_IT8
    }
}

/// C: `BinSrchKey` (src/cmscgats.c). Looks `id` up in `tab` with the C 1-based binary search, comparing case-insensitively
/// with [`strcasecmp`]. Returns `Symbol::Undefined` when nothing matches.
///
/// The search runs over the table in its own order. On the unsorted `TAB_KEYS_CUBE` it can miss a keyword
/// that is present, exactly as C does. That is intended (D14). `id` is a C string, so the first NUL ends it.
pub fn bin_srch_key(id: &[u8], tab: &[Keyword]) -> Symbol {
    let mut l: i32 = 1;
    let mut r: i32 = tab.len() as i32;
    while r >= l {
        let x = (l + r) / 2;
        let res = strcasecmp(id, tab[(x - 1) as usize].id.as_bytes());
        if res == 0 {
            return tab[(x - 1) as usize].sy;
        }
        if res < 0 {
            r = x - 1;
        } else {
            l = x + 1;
        }
    }
    Symbol::Undefined
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(tab: &[Keyword]) -> bool {
        tab.windows(2).all(|w| strcasecmp(w[0].id.as_bytes(), w[1].id.as_bytes()) < 0)
    }

    #[test]
    fn table_sizes_match_c() {
        assert_eq!(TAB_KEYS_IT8.len(), 8);
        assert_eq!(TAB_KEYS_CUBE.len(), 9);
        assert_eq!(PREDEFINED_PROPERTIES.len(), 26);
        assert_eq!(PREDEFINED_SAMPLE_ID.len(), 41);
        assert_eq!(MAXTABLES, 255);
        assert_eq!(MAXSTR, 1024);
        assert_eq!(MAXINCLUDE, 20);
        assert_eq!(MAXID, 128);
    }

    #[test]
    fn enum_values_match_c() {
        assert_eq!(Symbol::Undefined as i32, 0);
        assert_eq!(Symbol::INum as i32, 1);
        assert_eq!(Symbol::SynError as i32, 8);
        assert_eq!(Symbol::BeginData as i32, 9);
        assert_eq!(Symbol::Include as i32, 15);
        assert_eq!(Symbol::DomainMax as i32, 16);
        assert_eq!(Symbol::Title as i32, 24);
        assert_eq!(WriteMode::Uncooked as i32, 0);
        assert_eq!(WriteMode::Stringify as i32, 1);
        assert_eq!(WriteMode::Hexadecimal as i32, 2);
        assert_eq!(WriteMode::Binary as i32, 3);
        assert_eq!(WriteMode::Pair as i32, 4);
    }

    #[test]
    fn it8_table_is_sorted_cube_table_is_not() {
        assert!(sorted(&TAB_KEYS_IT8));
        // C: LUT_1D_SIZE is listed before LUT_1D_INPUT_RANGE, but it sorts after it ('S' > 'I').
        assert!(!sorted(&TAB_KEYS_CUBE));
        assert!(strcasecmp(b"LUT_1D_SIZE", b"LUT_1D_INPUT_RANGE") > 0);
    }

    #[test]
    fn bin_srch_key_finds_every_it8_keyword_in_any_case() {
        for k in TAB_KEYS_IT8.iter() {
            assert_eq!(bin_srch_key(k.id.as_bytes(), &TAB_KEYS_IT8), k.sy, "{}", k.id);
            let lower = k.id.to_ascii_lowercase();
            assert_eq!(bin_srch_key(lower.as_bytes(), &TAB_KEYS_IT8), k.sy, "{lower}");
        }
        assert_eq!(bin_srch_key(b"$include", &TAB_KEYS_IT8), Symbol::Include);
        assert_eq!(bin_srch_key(b".Include", &TAB_KEYS_IT8), Symbol::Include);
        assert_eq!(bin_srch_key(b"begin_data_format", &TAB_KEYS_IT8), Symbol::BeginDataFormat);
    }

    #[test]
    fn bin_srch_key_rejects_non_keywords() {
        for id in [&b""[..], b"X", b"BEGIN", b"BEGIN_DATAX", b"KEYWORDS", b"SAMPLE_ID", b"KEYWOR\xc4"] {
            assert_eq!(bin_srch_key(id, &TAB_KEYS_IT8), Symbol::Undefined, "{id:?}");
        }
        // A NUL ends the identifier, so this is the keyword BEGIN_DATA.
        assert_eq!(bin_srch_key(b"BEGIN_DATA\0junk", &TAB_KEYS_IT8), Symbol::BeginData);
    }

    #[test]
    fn cube_bsearch_misses_input_range_keywords_like_c() {
        // C quirk, replicated (D14): on the unsorted TabKeysCUBE the 1-based search never probes
        // LUT_1D_INPUT_RANGE or LUT_3D_INPUT_RANGE. Checked against the C BinSrchKey in
        // lcms-diff/tests/cgats_types.rs.
        assert_eq!(bin_srch_key(b"LUT_1D_INPUT_RANGE", &TAB_KEYS_CUBE), Symbol::Undefined);
        assert_eq!(bin_srch_key(b"LUT_3D_INPUT_RANGE", &TAB_KEYS_CUBE), Symbol::Undefined);
        for k in TAB_KEYS_CUBE.iter().filter(|k| !k.id.ends_with("INPUT_RANGE")) {
            assert_eq!(bin_srch_key(k.id.as_bytes(), &TAB_KEYS_CUBE), k.sy, "{}", k.id);
        }
    }

    #[test]
    fn keyword_table_selection() {
        assert_eq!(keyword_table(false).len(), 8);
        assert_eq!(keyword_table(true).len(), 9);
        assert_eq!(bin_srch_key(b"TITLE", keyword_table(true)), Symbol::Title);
        assert_eq!(bin_srch_key(b"TITLE", keyword_table(false)), Symbol::Undefined);
    }

    #[test]
    fn predefined_tables_first_and_last_entries() {
        assert_eq!(PREDEFINED_PROPERTIES[0].id, "NUMBER_OF_FIELDS");
        assert_eq!(PREDEFINED_PROPERTIES[0].write_as, WriteMode::Uncooked);
        assert_eq!(PREDEFINED_PROPERTIES[25].id, "TABLE_NAME");
        assert_eq!(PREDEFINED_PROPERTIES[21].write_as, WriteMode::Pair);
        assert_eq!(PREDEFINED_SAMPLE_ID[0], "SAMPLE_ID");
        assert_eq!(PREDEFINED_SAMPLE_ID[40], "CHI_SQD_PAR");
    }

    #[test]
    fn default_it8_matches_alloc_state() {
        let it8 = It8::default();
        assert_eq!(it8.tables.len(), 1);
        assert_eq!(it8.include_sp(), 0);
        assert_eq!(it8.sy, Symbol::Undefined);
        assert_eq!(it8.ch, 32);
        assert_eq!(it8.lineno, 1);
        assert!(!it8.is_cube);
        assert_eq!(it8.double_formatter, b"%.10g");
        assert!(it8.tables[0].data.is_none());
        assert!(it8.tables[0].data_format.is_none());
    }
}
