//! Multi-localized unicode, named colors, profile sequence, dictionary. C: cmsnamed.c.
//! Units: mlu-store/mlu-get/mlu-codec, namedcolor-*, pseq-dict. Struct shells only; method impls are added in
//! the submodule files owned by those units.
use crate::sig::*;
use crate::types::ProfileId;
use alloc::string::String;
use alloc::vec::Vec;

pub mod codec;
pub mod dict;
pub mod mlu;
pub mod mlu_get;
pub mod ncl;
pub mod seq;
pub mod stage;

/// `cmsMLU` entry. `off` and `len` are BYTES, exactly as C stores them (D12: pool is 4-byte wchar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MluEntry {
    pub language: u16,
    pub country: u16,
    pub off: u32,
    pub len: u32,
}

/// `cmsMLU`
#[derive(Clone, Debug, Default)]
pub struct Mlu {
    pub(crate) entries: Vec<MluEntry>,
    /// Pool of 4-byte wchar_t units (D12).
    pub(crate) pool: Vec<i32>,
}

/// `_cmsNAMEDCOLOR`
#[derive(Clone, Debug)]
pub struct NamedColor {
    /// Byte string, NUL-free, at most 255 bytes (C: `char Name[256]`). Not necessarily UTF-8 (see ncl.rs).
    pub name: Vec<u8>,
    pub pcs: [u16; 3],
    pub device_colorant: [u16; crate::types::MAX_CHANNELS],
}

/// `cmsNAMEDCOLORLIST`
#[derive(Clone, Debug, Default)]
pub struct NamedColorList {
    pub(crate) list: Vec<NamedColor>,
    pub(crate) colorant_count: u32,
    /// Byte strings, NUL-free, at most 32 bytes each (C: `char Prefix[33]`, `Suffix[33]`).
    pub(crate) prefix: Vec<u8>,
    pub(crate) suffix: Vec<u8>,
}

/// `cmsPSEQDESC`
#[derive(Clone, Debug, Default)]
pub struct ProfileSeqDesc {
    pub device_mfg: u32,
    pub device_model: u32,
    pub attributes: u64,
    pub technology: TechnologySig,
    pub profile_id: ProfileId,
    pub manufacturer: Mlu,
    pub model: Mlu,
    pub description: Mlu,
}

/// `cmsSEQ`
#[derive(Clone, Debug, Default)]
pub struct Seq {
    pub seq: Vec<ProfileSeqDesc>,
}

/// One `cmsDICTentry`. Name and value are `wchar_t` sequences without the NUL terminator (D12).
/// They are `Vec<WChar>`, not `String`, because `wchar_t` values such as lone surrogates are not valid
/// `char`s (see pseq-dict).
#[derive(Clone, Debug, Default)]
pub struct DictEntry {
    pub name: Vec<codec::WChar>,
    pub value: Option<Vec<codec::WChar>>,
    pub display_name: Option<Mlu>,
    pub display_value: Option<Mlu>,
}

/// `cmsHANDLE` dictionary (`_cmsDICT`). `entries` is in insertion order (oldest first). C's list order,
/// newest first, is what [`Dict::iter`] yields.
#[derive(Clone, Debug, Default)]
pub struct Dict {
    pub(crate) entries: Vec<DictEntry>,
}
