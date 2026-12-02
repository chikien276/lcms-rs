/* Shim TU: REPLACES src/cmsnamed.c in the build. Exposes the static UTF-8/lang helpers. */
#include "../../littlecms/src/cmsnamed.c"

cmsUInt16Number ref_strTo16(const char str[3]) { return strTo16(str); }
void ref_strFrom16(char str[3], cmsUInt16Number n) { strFrom16(str, n); }
cmsUInt32Number ref_decodeUTF8(cmsInt32Number* out, const char* in)
{
    return decodeUTF8((wchar_t*) out, in);
}
cmsUInt32Number ref_encodeUTF8(char* out, const cmsInt32Number* in, cmsUInt32Number max_wchars, cmsUInt32Number max_chars)
{
    return encodeUTF8(out, (const wchar_t*) in, max_wchars, max_chars);
}
cmsUInt32Number ref_wchar_size(void) { return (cmsUInt32Number) sizeof(wchar_t); }
