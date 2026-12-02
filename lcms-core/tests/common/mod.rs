//! Shared test glue for the testbed port (unit `test-harness`).
//!
//! Covers the parts of `testbed/testcms2.c` that every check uses:
//! `Die` (panic), `Fail` / `SubTest` (reason and sub-test name), `Check` (runner), the `IsGood*`
//! tolerance comparators with their global `MaxErr`, the error-sink capture that replaces
//! `FatalErrorQuit` / `TrappedError`, and the fixture loader that replaces the on-disk `testbed/*.icc`
//! reads with `include_bytes!`.
//!
//! The memory plug-in, `DbgThread`, `TestMemoryLeaks` and the progress output are dropped (PLAN 4.7).
//! Test files pull this in with `mod common;`.
#![allow(dead_code)]

pub mod cmyk_black_preserving;
pub mod cmyk_gamut;
pub mod curves_lab;
pub mod float_xform;
pub mod gray_simple_xforms;
pub mod golden_xforms;
pub mod plugin_formatters;
pub mod plugin_opt_intent_xform;
pub mod plugin_tags_mpe;
pub mod matshaper_srgb;
pub mod profiles;
pub mod registry;
pub mod xform_helpers;

use lcms_core::{Context, ErrorCode, LogSink};
use std::sync::{Arc, Mutex};

/// Result of one check body. `Err` carries the reason, as the C `Fail()` buffer did.
pub type TestResult = Result<(), String>;

/// C: `FIXED_PRECISION_15_16` (1.0 / 65535.0).
pub const FIXED_PRECISION_15_16: f64 = 1.0 / 65535.0;
/// C: `FIXED_PRECISION_8_8` (1.0 / 255.0).
pub const FIXED_PRECISION_8_8: f64 = 1.0 / 255.0;
/// C: `FLOAT_PRECISSION` (sic).
pub const FLOAT_PRECISSION: f64 = 0.00001;

/// C: `Die()`. Unrecoverable harness or environment error. Prints nothing; it panics.
pub fn die(msg: &str) -> ! {
    panic!("{}", msg)
}

/// C: `FatalErrorQuit` / `TrappedError`. Records every error the library signals.
///
/// Like the C handler, any signalled error (fatal or warning) fails the check, unless the test
/// drains it with [`CaptureSink::take`] because the error is the behaviour under test.
#[derive(Default)]
pub struct CaptureSink {
    events: Mutex<Vec<(ErrorCode, String)>>,
}

impl CaptureSink {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Copies the recorded events without clearing them.
    pub fn events(&self) -> Vec<(ErrorCode, String)> {
        self.guard().clone()
    }

    /// Removes and returns every recorded event.
    pub fn take(&self) -> Vec<(ErrorCode, String)> {
        core::mem::take(&mut *self.guard())
    }

    pub fn len(&self) -> usize {
        self.guard().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, Vec<(ErrorCode, String)>> {
        // A poisoned lock still holds valid data here (push/take are atomic w.r.t. panics).
        self.events.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl LogSink for CaptureSink {
    fn log(&self, code: ErrorCode, msg: &str) {
        self.guard().push((code, msg.to_string()));
    }
}

/// Per-check state. C keeps this in globals (`ReasonToFailBuffer`, `SubTestBuffer`, `MaxErr`).
pub struct Harness {
    /// A fresh default context whose log sink is [`Harness::sink`].
    pub ctx: Context,
    pub sink: Arc<CaptureSink>,
    /// C: `MaxErr`, the largest `|in - out|` seen by [`Harness::is_good_val`] and its wrappers.
    pub max_err: f64,
    sub_test: String,
}

impl Default for Harness {
    fn default() -> Self {
        Self::new()
    }
}

impl Harness {
    /// C: `cmsCreateContext(NULL, NULL)` with `FatalErrorQuit` installed as the log handler.
    pub fn new() -> Self {
        let sink = CaptureSink::new();
        let mut ctx = Context::new();
        ctx.set_log_sink(Some(sink.clone()));
        Harness { ctx, sink, max_err: 0.0, sub_test: String::new() }
    }

    /// C: `SubTest()`. Names the sub-case; it is reported if the check fails.
    pub fn sub_test(&mut self, name: impl Into<String>) {
        self.sub_test = name.into();
    }

    /// C: `IsGoodVal`. Returns `Err` with the `Fail()` text when `|in - out| > max`.
    /// A NaN error compares false and passes, as in C.
    pub fn is_good_val(&mut self, title: &str, input: f64, out: f64, max: f64) -> TestResult {
        let err = (input - out).abs();
        if err > self.max_err {
            self.max_err = err;
        }
        if err > max {
            return Err(format!("({title}): Must be {input:.6}, But is {out:.6} "));
        }
        Ok(())
    }

    /// C: `IsGoodFixed15_16`.
    pub fn is_good_fixed15_16(&mut self, title: &str, input: f64, out: f64) -> TestResult {
        self.is_good_val(title, input, out, FIXED_PRECISION_15_16)
    }

    /// C: `IsGoodFixed8_8`.
    pub fn is_good_fixed8_8(&mut self, title: &str, input: f64, out: f64) -> TestResult {
        self.is_good_val(title, input, out, FIXED_PRECISION_8_8)
    }

    /// C: `IsGoodWord`. Exact match of two 16-bit words. The C `abs()` is taken on the promoted int.
    pub fn is_good_word(&mut self, title: &str, input: u16, out: u16) -> TestResult {
        self.is_good_word_prec(title, input, out, 0)
    }

    /// C: `IsGoodWordPrec`. Accepts `|in - out| <= max_err`, computed in `i32` like the C promotion.
    pub fn is_good_word_prec(&mut self, title: &str, input: u16, out: u16, max_err: u16) -> TestResult {
        let diff = (input as i32 - out as i32).abs();
        if diff > max_err as i32 {
            return Err(format!("({title}): Must be {input:x}, But is {out:x} "));
        }
        Ok(())
    }
}

/// C: `Check(Title, Fn)`. Runs one check and panics (failing the `#[test]`) if the body returned
/// `Err` or the library signalled an error through the sink.
///
/// Usage: `#[test] fn my_check() { check("My check", |h| { ...; Ok(()) }) }`.
pub fn check(title: &str, body: impl FnOnce(&mut Harness) -> TestResult) {
    let mut h = Harness::new();
    let outcome = body(&mut h);
    let trapped = h.sink.events();

    if outcome.is_ok() && trapped.is_empty() {
        return;
    }

    let mut msg = String::new();
    if h.sub_test.is_empty() {
        msg.push_str(&format!("{title}:\n"));
    } else {
        msg.push_str(&format!("{title}: [{}]\n", h.sub_test));
    }
    if let Err(reason) = &outcome {
        msg.push_str(&format!("\t{reason}\n"));
    }
    if let Some((code, text)) = trapped.first() {
        msg.push_str(&format!(
            "\tlibrary signalled {} error(s); first: {:?}: {}\n",
            trapped.len(),
            code,
            text
        ));
    }
    panic!("{msg}");
}

/// Fixture loader. C reads `testbed/*.icc` from disk; here each file is embedded at build time.
/// Panics on an unknown name (C: `Die`).
pub fn fixture(name: &str) -> &'static [u8] {
    match name {
        "test1.icc" => include_bytes!("../../../littlecms/testbed/test1.icc"),
        "test2.icc" => include_bytes!("../../../littlecms/testbed/test2.icc"),
        "test3.icc" => include_bytes!("../../../littlecms/testbed/test3.icc"),
        "test4.icc" => include_bytes!("../../../littlecms/testbed/test4.icc"),
        "test5.icc" => include_bytes!("../../../littlecms/testbed/test5.icc"),
        "bad.icc" => include_bytes!("../../../littlecms/testbed/bad.icc"),
        "bad_mpe.icc" => include_bytes!("../../../littlecms/testbed/bad_mpe.icc"),
        "toosmall.icc" => include_bytes!("../../../littlecms/testbed/toosmall.icc"),
        "crayons.icc" => include_bytes!("../../../littlecms/testbed/crayons.icc"),
        "ibm-t61.icc" => include_bytes!("../../../littlecms/testbed/ibm-t61.icc"),
        _ => die(&format!("unknown testbed fixture '{name}'")),
    }
}

/// Every embedded fixture, with its size in bytes (pins the embedded copies against truncation).
pub const FIXTURES: &[(&str, usize)] = &[
    ("test1.icc", 557_536),
    ("test2.icc", 654_496),
    ("test3.icc", 28_484),
    ("test4.icc", 61_020),
    ("test5.icc", 3_240),
    ("bad.icc", 310),
    ("bad_mpe.icc", 300),
    ("toosmall.icc", 158),
    ("crayons.icc", 8_760),
    ("ibm-t61.icc", 25_244),
];
