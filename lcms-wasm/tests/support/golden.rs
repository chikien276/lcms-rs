// Golden transform cases shared by `lcms-wasm/tests/web.rs` (run on wasm32 under node) and
// `lcms-diff/tests/wasm_golden.rs` (native, compared byte for byte against the C library).
// Included with `include!`, so it must not contain inner attributes or `use` items that clash with the includer.
//
// GOLDEN holds FNV-1a 64 hashes of the output bytes, computed with the pure-Rust `libm` crate (the math used on
// wasm32). `lcms-diff` checks them against the shimmed C reference with `--no-default-features`; regenerate with
// `cargo test --release -p lcms-diff --no-default-features --test wasm_golden -- --nocapture` (it prints them).

const GOLDEN_TEST1: &[u8] = include_bytes!("../../../littlecms/testbed/test1.icc");
const GOLDEN_TEST5: &[u8] = include_bytes!("../../../littlecms/testbed/test5.icc");

/// One transform case: profiles, formats and intent, plus how to build its input.
pub struct GoldenCase {
    pub name: &'static str,
    pub input: GoldenProfile,
    pub output: GoldenProfile,
    pub in_format: u32,
    pub out_format: u32,
    pub intent: u32,
    pub data: GoldenData,
}

#[derive(Clone, Copy)]
pub enum GoldenProfile {
    Srgb,
    Lab4,
    Test1,
    Test5,
}

impl GoldenProfile {
    pub fn bytes(self) -> Option<&'static [u8]> {
        match self {
            GoldenProfile::Test1 => Some(GOLDEN_TEST1),
            GoldenProfile::Test5 => Some(GOLDEN_TEST5),
            _ => None,
        }
    }

    fn open(self) -> lcms_wasm::Profile {
        let p = match self {
            GoldenProfile::Srgb => lcms_wasm::Profile::srgb(),
            GoldenProfile::Lab4 => lcms_wasm::Profile::lab4(None),
            GoldenProfile::Test1 | GoldenProfile::Test5 => lcms_wasm::Profile::from_bytes(self.bytes().unwrap()),
        };
        p.ok().expect("golden profile opens")
    }
}

/// Input samples: a regular grid with `steps` nodes per channel.
#[derive(Clone, Copy)]
pub enum GoldenData {
    U8 { channels: usize, steps: u32 },
    U16 { channels: usize, steps: u32 },
    F32 { channels: usize, steps: u32 },
}

pub const GOLDEN_CASES: &[GoldenCase] = &[
    GoldenCase { name: "test5_lab16_perceptual", input: GoldenProfile::Test5, output: GoldenProfile::Lab4, in_format: lcms_core::format::TYPE_RGB_16.0, out_format: lcms_core::format::TYPE_Lab_16.0, intent: 0, data: GoldenData::U16 { channels: 3, steps: 17 } },
    GoldenCase { name: "srgb_lab16_relative", input: GoldenProfile::Srgb, output: GoldenProfile::Lab4, in_format: lcms_core::format::TYPE_RGB_16.0, out_format: lcms_core::format::TYPE_Lab_16.0, intent: 1, data: GoldenData::U16 { channels: 3, steps: 17 } },
    GoldenCase { name: "lab16_srgb_relative", input: GoldenProfile::Lab4, output: GoldenProfile::Srgb, in_format: lcms_core::format::TYPE_Lab_16.0, out_format: lcms_core::format::TYPE_RGB_16.0, intent: 1, data: GoldenData::U16 { channels: 3, steps: 17 } },
    GoldenCase { name: "srgb_labflt_relative", input: GoldenProfile::Srgb, output: GoldenProfile::Lab4, in_format: lcms_core::format::TYPE_RGB_FLT.0, out_format: lcms_core::format::TYPE_Lab_FLT.0, intent: 1, data: GoldenData::F32 { channels: 3, steps: 9 } },
    GoldenCase { name: "test5_srgb_8", input: GoldenProfile::Test5, output: GoldenProfile::Srgb, in_format: lcms_core::format::TYPE_RGB_8.0, out_format: lcms_core::format::TYPE_RGB_8.0, intent: 0, data: GoldenData::U8 { channels: 3, steps: 32 } },
    GoldenCase { name: "test1_cmyk_srgb_8", input: GoldenProfile::Test1, output: GoldenProfile::Srgb, in_format: lcms_core::format::TYPE_CMYK_8.0, out_format: lcms_core::format::TYPE_RGB_8.0, intent: 0, data: GoldenData::U8 { channels: 4, steps: 8 } },
];

/// Every node of a `steps`^`channels` grid, each coordinate mapped through `node`.
fn golden_grid<T>(channels: usize, steps: u32, node: impl Fn(u32) -> T) -> Vec<T> {
    let total = (steps as usize).pow(channels as u32);
    let mut v = Vec::with_capacity(total * channels);
    for i in 0..total {
        let mut rest = i;
        for _ in 0..channels {
            v.push(node((rest % steps as usize) as u32));
            rest /= steps as usize;
        }
    }
    v
}

impl GoldenData {
    pub fn pixels(self) -> u32 {
        let (c, s) = match self {
            GoldenData::U8 { channels, steps } | GoldenData::U16 { channels, steps } | GoldenData::F32 { channels, steps } => {
                (channels, steps)
            }
        };
        (s as usize).pow(c as u32) as u32
    }

    /// The input buffer as raw bytes in native (little-endian) order.
    pub fn input_bytes(self) -> Vec<u8> {
        match self {
            GoldenData::U8 { channels, steps } => golden_grid(channels, steps, |i| (i * 255 / (steps - 1)) as u8),
            GoldenData::U16 { channels, steps } => {
                golden_grid(channels, steps, |i| (i * 65535 / (steps - 1)) as u16).iter().flat_map(|v| v.to_le_bytes()).collect()
            }
            GoldenData::F32 { channels, steps } => {
                golden_grid(channels, steps, |i| i as f32 / (steps - 1) as f32).iter().flat_map(|v| v.to_le_bytes()).collect()
            }
        }
    }
}

/// Output size in bytes: channels of the output format times bytes per channel (BYTES field 0 means 8).
pub fn golden_out_len(case: &GoldenCase) -> usize {
    let chans = ((case.out_format >> 3) & 0xf) as usize;
    let bytes = match case.out_format & 7 {
        0 => 8,
        b => b as usize,
    };
    chans * bytes * case.data.pixels() as usize
}

/// Runs a case through the `lcms_wasm` API and returns the output bytes.
pub fn golden_rust_output(case: &GoldenCase) -> Vec<u8> {
    let x = lcms_wasm::Transform::create(&case.input.open(), case.in_format, &case.output.open(), case.out_format, case.intent, 0)
        .ok()
        .expect("golden transform builds");
    let n = case.data.pixels();
    let input = case.data.input_bytes();
    let mut out = vec![0u8; golden_out_len(case)];
    match case.data {
        GoldenData::U8 { .. } => x.apply_u8(&input, &mut out, n).ok().expect("applyU8"),
        GoldenData::U16 { .. } => {
            let i: Vec<u16> = input.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            let mut o = vec![0u16; out.len() / 2];
            x.apply_u16(&i, &mut o, n).ok().expect("applyU16");
            out = o.iter().flat_map(|v| v.to_le_bytes()).collect();
        }
        GoldenData::F32 { .. } => {
            let i: Vec<f32> = input.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            let mut o = vec![0f32; out.len() / 4];
            x.apply_f32(&i, &mut o, n).ok().expect("applyF32");
            out = o.iter().flat_map(|v| v.to_le_bytes()).collect();
        }
    }
    out
}

pub fn golden_fnv64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Expected FNV-1a 64 of each case's output (pure-Rust `libm` math), in `GOLDEN_CASES` order.
pub const GOLDEN: &[(&str, u64)] = &[
    ("test5_lab16_perceptual", 0x82feb8494512a8e6),
    ("srgb_lab16_relative", 0x340218198bc32610),
    ("lab16_srgb_relative", 0x886f36ee0469fd20),
    ("srgb_labflt_relative", 0x46f990099a52513d),
    ("test5_srgb_8", 0xcd022076f40c1881),
    ("test1_cmyk_srgb_8", 0xe2ca405302b20d0f),
];
