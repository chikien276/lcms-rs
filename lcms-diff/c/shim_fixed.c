/* Shim TU (no src include): wrappers of lcms2_internal.h inline helpers and macros used by lcms-core::fixed. */
#include "lcms2_internal.h"

cmsInt32Number ref_FIXED_TO_INT(cmsInt32Number x) { return FIXED_TO_INT(x); }
cmsInt32Number ref_FIXED_REST_TO_INT(cmsInt32Number x) { return FIXED_REST_TO_INT(x); }
cmsInt32Number ref_ROUND_FIXED_TO_INT(cmsInt32Number x) { return ROUND_FIXED_TO_INT(x); }
cmsS15Fixed16Number ref_ToFixedDomain(int a) { return _cmsToFixedDomain(a); }
int ref_FromFixedDomain(cmsS15Fixed16Number a) { return _cmsFromFixedDomain(a); }
int ref_QuickFloor(cmsFloat64Number v) { return _cmsQuickFloor(v); }
cmsUInt16Number ref_QuickFloorWord(cmsFloat64Number v) { return _cmsQuickFloorWord(v); }
cmsUInt16Number ref_QuickSaturateWord(cmsFloat64Number v) { return _cmsQuickSaturateWord(v); }
cmsUInt16Number ref_FROM_8_TO_16(cmsUInt8Number v) { return FROM_8_TO_16(v); }
cmsUInt8Number ref_FROM_16_TO_8(cmsUInt16Number v) { return FROM_16_TO_8(v); }
cmsUInt32Number ref_ALIGNLONG(cmsUInt32Number x) { return _cmsALIGNLONG(x); }
cmsUInt64Number ref_AdjustEndianess64(cmsUInt64Number q) { cmsUInt64Number r; _cmsAdjustEndianess64(&r, &q); return r; }
