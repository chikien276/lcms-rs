// Run: wasm-bindgen --target nodejs --out-dir /tmp/lcms-pkg target/wasm32-unknown-unknown/release/lcms_wasm.wasm
//      node lcms-wasm/tests/js_smoke.mjs /tmp/lcms-pkg/lcms_wasm.js
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';
const lcms = createRequire(import.meta.url)(process.argv[2]);
const C = lcms.constants();
assert.ok(Object.isFrozen(C));
const srgb = lcms.Profile.srgb();
const lab = lcms.Profile.lab4();
assert.equal(srgb.colorSpace, 'RGB ');
const bytes = srgb.toBytes();
assert.equal(lcms.Profile.fromBytes(bytes).info(C.INFO_DESCRIPTION), 'sRGB built-in');
const x = lcms.Transform.create(srgb, C.TYPE_RGB_16, lab, C.TYPE_Lab_16, C.INTENT_RELATIVE_COLORIMETRIC, 0);
const inp = new Uint16Array([65535, 65535, 65535, 0, 0, 0]);
const out = new Uint16Array(6);
x.apply(inp, out, 2);
assert.ok(out[0] > 65000 && out[3] < 100);
const f = lcms.Transform.create(srgb, C.TYPE_RGB_FLT, srgb, C.TYPE_RGB_FLT, 1, 0);
const fb = new Float32Array([0.2, 0.4, 0.6]);
f.applyInPlace(fb, 1);
assert.ok(Math.abs(fb[1] - 0.4) < 1e-3);
// errors are JS Errors with a numeric code
try { lcms.Profile.fromBytes(new Uint8Array(10)); assert.fail('should throw'); }
catch (e) { assert.ok(e instanceof Error); assert.equal(typeof e.code, 'number'); assert.equal(e.name, 'LcmsError'); }
try { x.apply(new Uint16Array(3), out, 2); assert.fail('should throw'); }
catch (e) { assert.equal(e.name, 'LcmsError'); }
const it8 = new lcms.It8();
it8.setProperty('ORIGINATOR', 'js');
assert.equal(it8.property('ORIGINATOR'), 'js');
assert.ok(lcms.deltaE([50, 0, 0], [50, 3, 4]) === 5);
assert.ok(srgb.postscriptCsa(0, 0).length > 100);
console.log('js smoke ok');
