//! The CGATS (IT8) side of transicc: `GetIT8Val`, `TakeCGATSValues`, `SetCGATSfld`, `PutCGATSValues` and
//! `SetOutputDataFormat` of `utils/transicc/transicc.c`. Unit: transicc-core-cgats.
//!
//! The C file-level handles and strings (`hIT8in`, `hIT8out`, `CGATSPatch`, `CGATSoutFilename`, `IncludePart`,
//! `nMaxPatches`) become arguments. The input and output tables are `&It8` and `&mut It8`. The patch name and the
//! output file name are [`CgatsState`]. The session values that C reads from its globals (`InputColorSpace`,
//! `OutputColorSpace`, `InputNamedColor`, the named color list of `hTrans`, `lQuantize`) are [`CgatsOpts`]. Every C
//! `FatalError` becomes an `Err(FatalError)`, and the caller prints it and exits with status 1.
//!
//! FIDELITY: in named-color mode `TakeCGATSValues` stores the index as a double (`Float[0] = index`). The transform
//! then reads a `u16` from the first two bytes of that double. On little-endian targets those bytes are zero for every
//! index below 2^37, so the transform reads index 0 (from the `TYPE_NAMED_COLOR_INDEX` unroll; not run end to end in
//! this unit). The port keeps the double, so a caller that feeds the value to the transform as doubles gets the same
//! result. `transicc-bin` must not replace it with a `u16` index.
//!
//! The C code has one latent bug, kept on purpose. `PutCGATSValues` writes the nCLR and default fields with the
//! channel count of `InputColorSpace`, not `OutputColorSpace`. The output field names then need not match the
//! `SetOutputDataFormat` header. See `tests/transicc_cgats.rs`.
use crate::cli::common::FatalError;
use crate::cli::support::c_atof;
use crate::cli::transicc::Session;
use lcms_core::cgats::types::It8;
use lcms_core::math::floor;
use lcms_core::named::NamedColorList;
use lcms_core::pcs::spaces::channels_of_color_space;
use lcms_core::sig::ColorSpaceSig;
use lcms_core::types::MAX_CHANNELS;

/// C: `CGATSPatch` and `CGATSoutFilename`, the two strings that `TakeCGATSValues`, `PutCGATSValues` and `SetCGATSfld`
/// share through file-level state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CgatsState {
    /// C: `CGATSPatch`. The patch name that the last [`take_cgats_values`] read. The put functions write this patch.
    pub patch: Vec<u8>,
    /// C: `CGATSoutFilename`. Only the text of a failed write uses it.
    pub out_filename: Vec<u8>,
}

/// The session values that the CGATS functions read.
#[derive(Clone, Copy)]
pub struct CgatsOpts<'a> {
    /// C: `InputColorSpace`.
    pub input_space: ColorSpaceSig,
    /// C: `OutputColorSpace`.
    pub output_space: ColorSpaceSig,
    /// C: `InputNamedColor`.
    pub input_named_color: bool,
    /// C: `cmsGetNamedColorList(hTrans)`. `None` is C's NULL.
    pub named_list: Option<&'a NamedColorList>,
    /// C: `lQuantize` (`-q`).
    pub quantize: bool,
    /// C: `IncludePart` (`-!`). `None` is C's NULL.
    pub include_part: Option<&'a [u8]>,
}

impl<'a> CgatsOpts<'a> {
    /// The values that `OpenTransforms` left in the session.
    pub fn of_session(s: &'a Session) -> Self {
        CgatsOpts {
            input_space: s.input_space,
            output_space: s.output_space,
            input_named_color: s.input_named_color,
            named_list: s.main.named_color_list(),
            quantize: s.options.quantize,
            include_part: s.options.include_part.as_deref().map(str::as_bytes),
        }
    }
}

/// Text for a message. The names are ASCII in practice, so a lossy conversion does not change them.
fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// C: `cmsChannelsOfColorSpace` as the signed count C keeps. -1 for an unknown signature.
fn channels(space: ColorSpaceSig) -> i32 {
    channels_of_color_space(space)
}

/// C: `cmsSig1colorData` .. `cmsSig15colorData` (`"1CLR"` .. `"FCLR"`).
fn clr_space(n: u8) -> ColorSpaceSig {
    let digit = if n < 10 { b'0' + n } else { b'A' + (n - 10) };
    ColorSpaceSig::from_bytes([digit, b'C', b'L', b'R'])
}

fn is_clr_space(space: ColorSpaceSig) -> bool {
    (1..=15).any(|n| clr_space(n) == space)
}

/// C: the input `default:` branch of `TakeCGATSValues` and the output `default:` of `SetOutputDataFormat` read an
/// unsigned count, so a space with no channels (-1) makes C run off the arrays. The port reads no channels there.
fn input_channels_for_take(space: ColorSpaceSig) -> usize {
    // DIVERGENCE(transicc-core-cgats): C converts the -1 of an unknown space to a huge unsigned loop count and writes
    // past Float[16]. Here an unknown input space reads no channels, and the caller's array is left as it is.
    channels(space).max(0) as usize
}

/// C: `GetIT8Val(Name, Max)`. The field `name` of patch `patch`, read with `atof` and divided by `max`. A missing field
/// is C's `FatalError("Field '%s' not found")`.
pub fn get_it8_val(it8: &It8, patch: &[u8], name: &[u8], max: f64) -> Result<f64, FatalError> {
    match it8.get_data(patch, name) {
        None => Err(FatalError::new(format!("Field '{}' not found", lossy(name)))),
        Some(v) => Ok(c_atof(&lossy(v)) / max),
    }
}

/// C: `TakeCGATSValues(nPatch, Float)`. Reads patch `n_patch` of `it8` into the first channels of `float`, scaled as
/// C scales it, and sets `state.patch` to the patch name. Channels that C does not write keep their old values.
pub fn take_cgats_values(
    opts: &CgatsOpts<'_>,
    it8: &It8,
    state: &mut CgatsState,
    n_patch: i32,
    float: &mut [f64; MAX_CHANNELS],
) -> Result<(), FatalError> {
    let name = it8
        .get_patch_name_max(n_patch)
        .ok_or_else(|| FatalError::new("Sorry, I need 'SAMPLE_ID' on input CGATS to operate."))?;
    state.patch = name.to_vec();

    // Named color profiles: look the name up in the list of the transform. The index goes in as a double.
    if opts.input_named_color {
        let list = opts.named_list.ok_or_else(|| FatalError::new("Malformed named color profile"))?;
        return match list.index_of(&state.patch) {
            Some(index) => {
                float[0] = f64::from(index);
                Ok(())
            }
            None => Err(FatalError::new(format!(
                "Named color '{}' not found in the profile",
                lossy(&state.patch)
            ))),
        };
    }

    let patch = state.patch.as_slice();
    match opts.input_space {
        ColorSpaceSig::XYZ => {
            float[0] = it8.get_data_dbl(patch, b"XYZ_X") / 100.0;
            float[1] = it8.get_data_dbl(patch, b"XYZ_Y") / 100.0;
            float[2] = it8.get_data_dbl(patch, b"XYZ_Z") / 100.0;
        }
        ColorSpaceSig::LAB => {
            float[0] = it8.get_data_dbl(patch, b"LAB_L");
            float[1] = it8.get_data_dbl(patch, b"LAB_A");
            float[2] = it8.get_data_dbl(patch, b"LAB_B");
        }
        ColorSpaceSig::RGB => {
            float[0] = get_it8_val(it8, patch, b"RGB_R", 255.0)?;
            float[1] = get_it8_val(it8, patch, b"RGB_G", 255.0)?;
            float[2] = get_it8_val(it8, patch, b"RGB_B", 255.0)?;
        }
        ColorSpaceSig::GRAY => {
            float[0] = get_it8_val(it8, patch, b"GRAY", 255.0)?;
        }
        ColorSpaceSig::CMYK => {
            float[0] = get_it8_val(it8, patch, b"CMYK_C", 1.0)?;
            float[1] = get_it8_val(it8, patch, b"CMYK_M", 1.0)?;
            float[2] = get_it8_val(it8, patch, b"CMYK_Y", 1.0)?;
            float[3] = get_it8_val(it8, patch, b"CMYK_K", 1.0)?;
        }
        ColorSpaceSig::CMY => {
            float[0] = get_it8_val(it8, patch, b"CMY_C", 1.0)?;
            float[1] = get_it8_val(it8, patch, b"CMY_M", 1.0)?;
            float[2] = get_it8_val(it8, patch, b"CMY_Y", 1.0)?;
        }
        space if is_clr_space(space) => {
            // C: "%uCLR_%u" with the channel count, scaled by 100.
            let n = input_channels_for_take(space);
            for i in 0..n {
                let field = format!("{}CLR_{}", n, i + 1);
                float[i] = get_it8_val(it8, patch, field.as_bytes(), 100.0)?;
            }
        }
        space => {
            // C: "CHAN_%u", scaled by 1.
            let n = input_channels_for_take(space);
            for i in 0..n {
                let field = format!("CHAN_{}", i + 1);
                float[i] = get_it8_val(it8, patch, field.as_bytes(), 1.0)?;
            }
        }
    }
    Ok(())
}

/// C: `SetCGATSfld(Col, Val)`. Rounds `val` when `-q` is set, then writes the field `col` of `state.patch`. A failed
/// write is C's `FatalError("couldn't set '%s' on output cgats '%s'")`.
pub fn set_cgats_fld(
    opts: &CgatsOpts<'_>,
    it8: &mut It8,
    state: &CgatsState,
    col: &[u8],
    val: f64,
) -> Result<(), FatalError> {
    let val = if opts.quantize { floor(val + 0.5) } else { val };
    if !it8.set_data_dbl(&state.patch, col, val) {
        return Err(FatalError::new(format!(
            "couldn't set '{}' on output cgats '{}'",
            lossy(col),
            lossy(&state.out_filename)
        )));
    }
    Ok(())
}

/// C: `PutCGATSValues(Float)`. Writes the output channels of one patch under `state.patch`. The channel count of the
/// nCLR and default cases comes from the input space, as in C (a latent bug, kept).
pub fn put_cgats_values(
    opts: &CgatsOpts<'_>,
    it8: &mut It8,
    state: &CgatsState,
    float: &[f64; MAX_CHANNELS],
) -> Result<(), FatalError> {
    let patch = state.patch.as_slice();
    // C: the return value of the SAMPLE_ID write is not checked.
    let _ = it8.set_data(patch, b"SAMPLE_ID", Some(patch));

    match opts.output_space {
        ColorSpaceSig::XYZ => {
            set_cgats_fld(opts, it8, state, b"XYZ_X", float[0] * 100.0)?;
            set_cgats_fld(opts, it8, state, b"XYZ_Y", float[1] * 100.0)?;
            set_cgats_fld(opts, it8, state, b"XYZ_Z", float[2] * 100.0)?;
        }
        ColorSpaceSig::LAB => {
            set_cgats_fld(opts, it8, state, b"LAB_L", float[0])?;
            set_cgats_fld(opts, it8, state, b"LAB_A", float[1])?;
            set_cgats_fld(opts, it8, state, b"LAB_B", float[2])?;
        }
        ColorSpaceSig::RGB => {
            set_cgats_fld(opts, it8, state, b"RGB_R", float[0] * 255.0)?;
            set_cgats_fld(opts, it8, state, b"RGB_G", float[1] * 255.0)?;
            set_cgats_fld(opts, it8, state, b"RGB_B", float[2] * 255.0)?;
        }
        ColorSpaceSig::GRAY => {
            set_cgats_fld(opts, it8, state, b"GRAY", float[0] * 255.0)?;
        }
        ColorSpaceSig::CMYK => {
            set_cgats_fld(opts, it8, state, b"CMYK_C", float[0])?;
            set_cgats_fld(opts, it8, state, b"CMYK_M", float[1])?;
            set_cgats_fld(opts, it8, state, b"CMYK_Y", float[2])?;
            set_cgats_fld(opts, it8, state, b"CMYK_K", float[3])?;
        }
        ColorSpaceSig::CMY => {
            set_cgats_fld(opts, it8, state, b"CMY_C", float[0])?;
            set_cgats_fld(opts, it8, state, b"CMY_M", float[1])?;
            set_cgats_fld(opts, it8, state, b"CMY_Y", float[2])?;
        }
        space if is_clr_space(space) => {
            // C: the count is cmsChannelsOfColorSpace(InputColorSpace), kept on purpose.
            let n = channels(opts.input_space);
            for i in 0..n {
                let field = format!("{}CLR_{}", n, i + 1);
                set_cgats_fld(opts, it8, state, field.as_bytes(), float[i as usize] * 100.0)?;
            }
        }
        _ => {
            // C: the count is cmsChannelsOfColorSpace(InputColorSpace), kept on purpose. An unknown space (-1) gives
            // no loop iterations, as in C.
            let n = channels(opts.input_space);
            for i in 0..n {
                let field = format!("CHAN_{}", i + 1);
                set_cgats_fld(opts, it8, state, field.as_bytes(), float[i as usize])?;
            }
        }
    }
    Ok(())
}

/// C: `SetOutputDataFormat()`. Sets the output header (the `%.4g` double format, ORIGINATOR, `.INCLUDE`, the comment,
/// NUMBER_OF_SETS = `max_patches`) and the data format for the output space. An unknown space has NUMBER_OF_FIELDS 0
/// and only the SAMPLE_ID label, as in C.
pub fn set_output_data_format(opts: &CgatsOpts<'_>, it8: &mut It8, max_patches: i32) {
    it8.define_dbl_format(Some(b"%.4g"));
    it8.set_property_str(b"ORIGINATOR", b"icctrans");
    if let Some(part) = opts.include_part {
        it8.set_property_str(b".INCLUDE", part);
    }
    it8.set_comment(b"Data follows");
    it8.set_property_dbl(b"NUMBER_OF_SETS", f64::from(max_patches));

    let (fields, labels): (i32, Vec<String>) = match opts.output_space {
        ColorSpaceSig::XYZ => (4, own(&["SAMPLE_ID", "XYZ_X", "XYZ_Y", "XYZ_Z"])),
        ColorSpaceSig::LAB => (4, own(&["SAMPLE_ID", "LAB_L", "LAB_A", "LAB_B"])),
        ColorSpaceSig::RGB => (4, own(&["SAMPLE_ID", "RGB_R", "RGB_G", "RGB_B"])),
        ColorSpaceSig::GRAY => (2, own(&["SAMPLE_ID", "GRAY"])),
        ColorSpaceSig::CMYK => (5, own(&["SAMPLE_ID", "CMYK_C", "CMYK_M", "CMYK_Y", "CMYK_K"])),
        ColorSpaceSig::CMY => (4, own(&["SAMPLE_ID", "CMY_C", "CMY_M", "CMY_Y"])),
        space => {
            // C: the nCLR and default cases use cmsChannelsOfColorSpace(OutputColorSpace). The count is -1 for an
            // unknown space, which gives no channel labels.
            let n = channels(space);
            let clr = is_clr_space(space);
            let mut labels = vec!["SAMPLE_ID".to_string()];
            for i in 1..=n {
                labels.push(if clr { format!("{}CLR_{}", n, i) } else { format!("CHAN_{}", i) });
            }
            (n + 1, labels)
        }
    };

    it8.set_property_dbl(b"NUMBER_OF_FIELDS", f64::from(fields));
    for (i, label) in labels.iter().enumerate() {
        it8.set_data_format(i as i32, Some(label.as_bytes()));
    }
}

fn own(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lcms_core::context::Context;

    /// An input table with one patch per row, `SAMPLE_ID` plus the given fields.
    fn table(fields: &[&str], rows: &[&[&str]]) -> It8 {
        let mut text = String::from("CGATS.17\nNUMBER_OF_FIELDS ");
        text.push_str(&fields.len().to_string());
        text.push_str("\nNUMBER_OF_SETS ");
        text.push_str(&rows.len().to_string());
        text.push_str("\nBEGIN_DATA_FORMAT\n");
        text.push_str(&fields.join(" "));
        text.push_str("\nEND_DATA_FORMAT\nBEGIN_DATA\n");
        for r in rows {
            text.push_str(&r.join(" "));
            text.push('\n');
        }
        text.push_str("END_DATA\n");
        It8::load_from_mem(&Context::default(), text.as_bytes()).expect("parse")
    }

    fn opts(input: ColorSpaceSig, output: ColorSpaceSig) -> CgatsOpts<'static> {
        CgatsOpts {
            input_space: input,
            output_space: output,
            input_named_color: false,
            named_list: None,
            quantize: false,
            include_part: None,
        }
    }

    #[test]
    fn get_it8_val_scales_and_reports_missing_fields() {
        let it8 = table(&["SAMPLE_ID", "RGB_R"], &[&["P1", "51"]]);
        assert_eq!(get_it8_val(&it8, b"P1", b"RGB_R", 255.0).unwrap(), 51.0 / 255.0);
        let err = get_it8_val(&it8, b"P1", b"RGB_G", 255.0).unwrap_err();
        assert_eq!(err.message, "Field 'RGB_G' not found");
    }

    #[test]
    fn take_lab_is_raw_and_xyz_is_divided_by_100() {
        let it8 = table(&["SAMPLE_ID", "LAB_L", "LAB_A", "LAB_B"], &[&["P1", "50", "-10.5", "3"]]);
        let mut st = CgatsState::default();
        let mut f = [9.0; MAX_CHANNELS];
        take_cgats_values(&opts(ColorSpaceSig::LAB, ColorSpaceSig::LAB), &it8, &mut st, 0, &mut f).unwrap();
        assert_eq!(&f[..4], &[50.0, -10.5, 3.0, 9.0]);
        assert_eq!(st.patch, b"P1");

        let it8 = table(&["SAMPLE_ID", "XYZ_X", "XYZ_Y", "XYZ_Z"], &[&["P2", "95", "100", "50"]]);
        take_cgats_values(&opts(ColorSpaceSig::XYZ, ColorSpaceSig::XYZ), &it8, &mut st, 0, &mut f).unwrap();
        assert_eq!(&f[..3], &[0.95, 1.0, 0.5]);
    }

    #[test]
    fn take_nclr_uses_the_channel_count_in_the_field_name() {
        let it8 = table(&["SAMPLE_ID", "3CLR_1", "3CLR_2", "3CLR_3"], &[&["P1", "50", "25", "0"]]);
        let mut st = CgatsState::default();
        let mut f = [0.0; MAX_CHANNELS];
        take_cgats_values(&opts(clr_space(3), ColorSpaceSig::LAB), &it8, &mut st, 0, &mut f).unwrap();
        assert_eq!(&f[..3], &[0.5, 0.25, 0.0]);
    }

    #[test]
    fn unknown_input_space_leaves_the_array_alone() {
        let it8 = table(&["SAMPLE_ID", "CHAN_1"], &[&["P1", "7"]]);
        let mut st = CgatsState::default();
        let mut f = [3.0; MAX_CHANNELS];
        take_cgats_values(&opts(ColorSpaceSig(0), ColorSpaceSig::LAB), &it8, &mut st, 0, &mut f).unwrap();
        assert_eq!(f, [3.0; MAX_CHANNELS]);
    }

    #[test]
    fn take_without_sample_id_is_fatal() {
        let it8 = table(&["SAMPLE_ID", "LAB_L"], &[&["P1", "1"]]);
        let mut st = CgatsState::default();
        let mut f = [0.0; MAX_CHANNELS];
        let err = take_cgats_values(&opts(ColorSpaceSig::LAB, ColorSpaceSig::LAB), &it8, &mut st, 5, &mut f)
            .unwrap_err();
        assert_eq!(err.message, "Sorry, I need 'SAMPLE_ID' on input CGATS to operate.");
    }

    #[test]
    fn put_cmyk_and_quantize() {
        let mut it8 = It8::new(&Context::default());
        let mut o = opts(ColorSpaceSig::LAB, ColorSpaceSig::CMYK);
        o.quantize = true;
        set_output_data_format(&o, &mut it8, 2);
        let st = CgatsState { patch: b"A".to_vec(), out_filename: b"out.it8".to_vec() };
        let mut f = [0.0; MAX_CHANNELS];
        f[..4].copy_from_slice(&[0.5, 0.49, 1.0, 0.0]);
        put_cgats_values(&o, &mut it8, &st, &f).unwrap();
        assert_eq!(it8.get_data_dbl(b"A", b"CMYK_C"), 1.0);
        assert_eq!(it8.get_data_dbl(b"A", b"CMYK_M"), 0.0);
        assert_eq!(it8.get_data_dbl(b"A", b"CMYK_Y"), 1.0);
        assert_eq!(it8.get_data_dbl(b"A", b"CMYK_K"), 0.0);
    }

    #[test]
    fn put_past_max_patches_is_fatal_on_the_first_field() {
        let mut it8 = It8::new(&Context::default());
        let o = opts(ColorSpaceSig::LAB, ColorSpaceSig::LAB);
        set_output_data_format(&o, &mut it8, 1);
        let f = [1.0; MAX_CHANNELS];
        put_cgats_values(&o, &mut it8, &CgatsState { patch: b"A".to_vec(), out_filename: b"o".to_vec() }, &f)
            .unwrap();
        let st = CgatsState { patch: b"B".to_vec(), out_filename: b"o".to_vec() };
        let err = put_cgats_values(&o, &mut it8, &st, &f).unwrap_err();
        assert_eq!(err.message, "couldn't set 'LAB_L' on output cgats 'o'");
    }

    #[test]
    fn output_header_for_a_known_and_an_unknown_space() {
        let mut it8 = It8::new(&Context::default());
        let mut o = opts(ColorSpaceSig::LAB, ColorSpaceSig::GRAY);
        o.include_part = Some(b"inc.part");
        set_output_data_format(&o, &mut it8, 4);
        let st = CgatsState { patch: b"A".to_vec(), out_filename: b"o".to_vec() };
        put_cgats_values(&o, &mut it8, &st, &[0.5; MAX_CHANNELS]).unwrap();
        let text = String::from_utf8(it8.save_to_vec().unwrap()).unwrap();
        assert!(text.contains("ORIGINATOR\t\"icctrans\""), "{text}");
        assert!(text.contains(".INCLUDE\t\"inc.part\""), "{text}");
        assert!(text.contains("NUMBER_OF_SETS\t4"), "{text}");
        assert!(text.contains("NUMBER_OF_FIELDS\t2"), "{text}");
        assert!(text.contains("SAMPLE_ID\tGRAY"), "{text}");

        let mut it8 = It8::new(&Context::default());
        // An unknown output space declares NUMBER_OF_FIELDS 0. The SAMPLE_ID label then cannot be stored, so the
        // table has no data format and writes nothing. Only the properties are checked.
        let o = opts(ColorSpaceSig(0), ColorSpaceSig(0));
        set_output_data_format(&o, &mut it8, 1);
        assert_eq!(it8.get_property(b"NUMBER_OF_FIELDS"), Some(&b"0"[..]));
        assert_eq!(it8.get_property(b"NUMBER_OF_SETS"), Some(&b"1"[..]));
    }
}
