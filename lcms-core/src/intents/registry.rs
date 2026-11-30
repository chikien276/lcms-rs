//! Rendering-intent registry. Unit: intents-registry (C: src/cmscnvrt.c).
//!
//! Covers the built-in intent table (`DefaultIntents`), the lookup that lets plug-in intents override it
//! (`SearchIntent`), the enumeration used by `cmsGetSupportedIntents`, and the small helpers of the linker
//! (`TranslateNonICCIntents`, `ColorSpaceIsCompatible`, `is_cmyk_devicelink`).
//!
//! The plug-in list itself lives in `Context` (`context.rs`): `Context::register(Plugin::RenderingIntent)` is the
//! Rust form of `_cmsRegisterRenderingIntentPlugin` (newest first, description cut to 255 bytes), and the
//! `Clone`/`dup` of `Context` replaces `DupPluginIntentsList` and `_cmsAllocIntentsPluginChunk`.
use crate::context::{Context, IntentEntry};
use crate::sig::{ColorSpaceSig, ProfileClassSig};
use crate::sig::{
    INTENT_ABSOLUTE_COLORIMETRIC, INTENT_PERCEPTUAL, INTENT_PRESERVE_K_ONLY_PERCEPTUAL,
    INTENT_PRESERVE_K_ONLY_RELATIVE_COLORIMETRIC, INTENT_PRESERVE_K_ONLY_SATURATION,
    INTENT_PRESERVE_K_PLANE_PERCEPTUAL, INTENT_PRESERVE_K_PLANE_RELATIVE_COLORIMETRIC,
    INTENT_PRESERVE_K_PLANE_SATURATION, INTENT_RELATIVE_COLORIMETRIC, INTENT_SATURATION,
};
use alloc::string::String;
use alloc::vec::Vec;

/// Which built-in linker a default intent dispatches to. The linkers are implemented in `icc-link`
/// (`Icc`), `black-preserve-k-only` (`KOnly`) and `black-preserve-k-plane` (`KPlane`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinLink {
    /// C: `DefaultICCintents`
    Icc,
    /// C: `BlackPreservingKOnlyIntents`
    KOnly,
    /// C: `BlackPreservingKPlaneIntents`
    KPlane,
}

/// One row of the built-in intent table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultIntent {
    pub intent: u32,
    pub description: &'static str,
    pub link: BuiltinLink,
}

/// C: `DefaultIntents[]`, src/cmscnvrt.c lines 84-93, in dictionary order.
pub static DEFAULT_INTENTS: [DefaultIntent; 10] = [
    DefaultIntent { intent: INTENT_PERCEPTUAL, description: "Perceptual", link: BuiltinLink::Icc },
    DefaultIntent {
        intent: INTENT_RELATIVE_COLORIMETRIC,
        description: "Relative colorimetric",
        link: BuiltinLink::Icc,
    },
    DefaultIntent { intent: INTENT_SATURATION, description: "Saturation", link: BuiltinLink::Icc },
    DefaultIntent {
        intent: INTENT_ABSOLUTE_COLORIMETRIC,
        description: "Absolute colorimetric",
        link: BuiltinLink::Icc,
    },
    DefaultIntent {
        intent: INTENT_PRESERVE_K_ONLY_PERCEPTUAL,
        description: "Perceptual preserving black ink",
        link: BuiltinLink::KOnly,
    },
    DefaultIntent {
        intent: INTENT_PRESERVE_K_ONLY_RELATIVE_COLORIMETRIC,
        description: "Relative colorimetric preserving black ink",
        link: BuiltinLink::KOnly,
    },
    DefaultIntent {
        intent: INTENT_PRESERVE_K_ONLY_SATURATION,
        description: "Saturation preserving black ink",
        link: BuiltinLink::KOnly,
    },
    DefaultIntent {
        intent: INTENT_PRESERVE_K_PLANE_PERCEPTUAL,
        description: "Perceptual preserving black plane",
        link: BuiltinLink::KPlane,
    },
    DefaultIntent {
        intent: INTENT_PRESERVE_K_PLANE_RELATIVE_COLORIMETRIC,
        description: "Relative colorimetric preserving black plane",
        link: BuiltinLink::KPlane,
    },
    DefaultIntent {
        intent: INTENT_PRESERVE_K_PLANE_SATURATION,
        description: "Saturation preserving black plane",
        link: BuiltinLink::KPlane,
    },
];

/// The entry that `search_intent` resolves to: a plug-in of the context, or a built-in default.
#[derive(Clone, Copy)]
pub enum IntentRef<'a> {
    Plugin(&'a IntentEntry),
    Default(&'static DefaultIntent),
}

/// C: `SearchIntent` (src/cmscnvrt.c lines 150-163). Plug-in intents are searched first, newest registration
/// first, so a plug-in can override a built-in intent. Then the built-in table. `None` when nothing matches.
pub fn search_intent(ctx: &Context, intent: u32) -> Option<IntentRef<'_>> {
    if let Some(e) = ctx.intent_plugins().iter().find(|e| e.intent == intent) {
        return Some(IntentRef::Plugin(e));
    }
    DEFAULT_INTENTS.iter().find(|d| d.intent == intent).map(IntentRef::Default)
}

/// C: `cmsGetSupportedIntentsTHR` / `cmsGetSupportedIntents` (src/cmscnvrt.c). Default intents first
/// (`DefaultIntents`), then the plug-in intents of the context, most recently registered first. Duplicates
/// are listed as C lists them. The C `nMax` cut-off is not needed: the caller gets the full list.
pub fn supported_intents(ctx: &Context) -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> =
        DEFAULT_INTENTS.iter().map(|d| (d.intent, String::from(d.description))).collect();
    out.extend(ctx.intent_plugins().iter().map(|e| (e.intent, e.description.clone())));
    out
}

/// C: `TranslateNonICCIntents` (src/cmscnvrt.c lines 672-690). Maps the black-preserving intents to the ICC
/// intent they are built on. Other values are returned unchanged.
pub fn translate_non_icc_intents(intent: u32) -> u32 {
    match intent {
        INTENT_PRESERVE_K_ONLY_PERCEPTUAL | INTENT_PRESERVE_K_PLANE_PERCEPTUAL => INTENT_PERCEPTUAL,
        INTENT_PRESERVE_K_ONLY_RELATIVE_COLORIMETRIC | INTENT_PRESERVE_K_PLANE_RELATIVE_COLORIMETRIC => {
            INTENT_RELATIVE_COLORIMETRIC
        }
        INTENT_PRESERVE_K_ONLY_SATURATION | INTENT_PRESERVE_K_PLANE_SATURATION => INTENT_SATURATION,
        other => other,
    }
}

/// C: `ColorSpaceIsCompatible` (src/cmscnvrt.c lines 492-506). Equal spaces are compatible. `4CLR` and `CMYK`
/// are interchangeable (MCH4 substitution), and so are `XYZ` and `Lab`.
pub fn color_space_is_compatible(a: ColorSpaceSig, b: ColorSpaceSig) -> bool {
    if a == b {
        return true;
    }
    if (a == ColorSpaceSig::COLOR_4 && b == ColorSpaceSig::CMYK)
        || (a == ColorSpaceSig::CMYK && b == ColorSpaceSig::COLOR_4)
    {
        return true;
    }
    if (a == ColorSpaceSig::XYZ && b == ColorSpaceSig::LAB)
        || (a == ColorSpaceSig::LAB && b == ColorSpaceSig::XYZ)
    {
        return true;
    }
    false
}

/// C: `is_cmyk_devicelink` (src/cmscnvrt.c lines 724-728), on the two header fields it reads. The profile-handle
/// wrapper belongs to the profile header getters (io0-profile-struct) and is not in this unit yet.
pub fn is_cmyk_devicelink(device_class: ProfileClassSig, color_space: ColorSpaceSig) -> bool {
    device_class == ProfileClassSig::LINK && color_space == ColorSpaceSig::CMYK
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Plugin;
    use crate::error::Result;
    use crate::lut::Pipeline;
    use crate::profile::Profile;
    use alloc::sync::Arc;

    struct NoLink;
    impl crate::intents::IntentLinker for NoLink {
        fn link(
            &self,
            _: &Context,
            _: &[u32],
            _: &[&Profile],
            _: &[bool],
            _: &[f64],
            _: u32,
        ) -> Result<Pipeline> {
            unimplemented!("not linked in registry tests")
        }
    }

    fn register(ctx: &mut Context, intent: u32, desc: &str) {
        ctx.register(Plugin::RenderingIntent {
            intent,
            description: String::from(desc),
            link: Arc::new(NoLink),
        })
        .unwrap();
    }

    #[test]
    fn default_table_is_the_c_dictionary() {
        let codes: Vec<u32> = DEFAULT_INTENTS.iter().map(|d| d.intent).collect();
        assert_eq!(codes, [0, 1, 2, 3, 10, 11, 12, 13, 14, 15]);
        assert_eq!(DEFAULT_INTENTS[3].description, "Absolute colorimetric");
        assert_eq!(DEFAULT_INTENTS[4].link, BuiltinLink::KOnly);
        assert_eq!(DEFAULT_INTENTS[9].link, BuiltinLink::KPlane);
        assert!(DEFAULT_INTENTS[..4].iter().all(|d| d.link == BuiltinLink::Icc));
    }

    #[test]
    fn search_finds_defaults_and_nothing_else() {
        let ctx = Context::new();
        match search_intent(&ctx, 2) {
            Some(IntentRef::Default(d)) => assert_eq!(d.description, "Saturation"),
            _ => panic!("unexpected lookup result"),
        }
        assert!(search_intent(&ctx, 4).is_none());
        assert!(search_intent(&ctx, 99).is_none());
    }

    #[test]
    fn plugin_overrides_default_and_newest_wins() {
        let mut ctx = Context::new();
        register(&mut ctx, 0, "Custom perceptual");
        register(&mut ctx, 99, "first");
        register(&mut ctx, 99, "second");
        match search_intent(&ctx, 0) {
            Some(IntentRef::Plugin(e)) => assert_eq!(e.description, "Custom perceptual"),
            _ => panic!("unexpected lookup result"),
        }
        match search_intent(&ctx, 99) {
            Some(IntentRef::Plugin(e)) => assert_eq!(e.description, "second"),
            _ => panic!("unexpected lookup result"),
        }
    }

    #[test]
    fn supported_list_is_defaults_then_plugins_newest_first() {
        let mut ctx = Context::new();
        register(&mut ctx, 99, "first");
        register(&mut ctx, 0, "Custom");
        let list = supported_intents(&ctx);
        assert_eq!(list.len(), 12);
        assert_eq!(list[0], (0, String::from("Perceptual")));
        assert_eq!(list[10], (0, String::from("Custom")));
        assert_eq!(list[11], (99, String::from("first")));
        // A clone keeps the registrations, as DupPluginIntentsList does.
        assert_eq!(supported_intents(&ctx.clone()), list);
    }

    #[test]
    fn translate_maps_black_preserving_intents() {
        assert_eq!(
            (0..=20).map(translate_non_icc_intents).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 0, 1, 2, 16, 17, 18, 19, 20,]
        );
    }

    #[test]
    fn compatibility_rules() {
        assert!(color_space_is_compatible(ColorSpaceSig::RGB, ColorSpaceSig::RGB));
        assert!(color_space_is_compatible(ColorSpaceSig::COLOR_4, ColorSpaceSig::CMYK));
        assert!(color_space_is_compatible(ColorSpaceSig::CMYK, ColorSpaceSig::COLOR_4));
        assert!(color_space_is_compatible(ColorSpaceSig::XYZ, ColorSpaceSig::LAB));
        assert!(color_space_is_compatible(ColorSpaceSig::LAB, ColorSpaceSig::XYZ));
        assert!(!color_space_is_compatible(ColorSpaceSig::RGB, ColorSpaceSig::GRAY));
        assert!(!color_space_is_compatible(ColorSpaceSig::LAB, ColorSpaceSig::CMYK));
    }

    #[test]
    fn cmyk_devicelink_needs_both_fields() {
        assert!(is_cmyk_devicelink(ProfileClassSig::LINK, ColorSpaceSig::CMYK));
        assert!(!is_cmyk_devicelink(ProfileClassSig::LINK, ColorSpaceSig::RGB));
        assert!(!is_cmyk_devicelink(ProfileClassSig::DISPLAY, ColorSpaceSig::CMYK));
    }
}
