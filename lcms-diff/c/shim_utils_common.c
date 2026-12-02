/* Shim TU (unit utils-common-core): compiles utils/common/vprf.c, utils/common/xgetopt.c and utils/transicc/transicc.c
   unmodified, so that the static ComponentNames and SetRange of transicc.c can be called. These files are the tools'
   own sources (not src/*.c), so the build does not replace anything here. Only one shim may include vprf.c and
   transicc.c together, because they define non-static symbols (Verbose, FatalError, ...).

   Process streams are redirected so the C text can be compared with the Rust text:
     printf / fprintf / vfprintf append to two capture buffers (stdout, stderr), read back with ref_captured_*.
     exit() jumps back to the wrapper that armed it, so FatalError returns a status instead of ending the test. */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <ctype.h>
#include <math.h>
#include <wchar.h>
#include <unistd.h>
#include "lcms2.h"
#include "../../littlecms/utils/common/utils.h"

/* ---- capture buffers ---------------------------------------------------------------------------------------------- */

#define REF_CAP (1u << 16)
static char ref_out_buf[REF_CAP];
static size_t ref_out_n = 0;
static char ref_err_buf[REF_CAP];
static size_t ref_err_n = 0;

static void ref_put(char* b, size_t* n, const char* s, size_t len)
{
    size_t room = (REF_CAP - 1) - *n;
    if (len > room) len = room;
    memcpy(b + *n, s, len);
    *n += len;
    b[*n] = 0;
}

static int ref_vemit(FILE* f, const char* fmt, va_list ap)
{
    char tmp[4096];
    int n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    size_t len;

    if (n < 0) return n;
    len = (size_t) n < sizeof(tmp) ? (size_t) n : sizeof(tmp) - 1;
    if (f == stderr) ref_put(ref_err_buf, &ref_err_n, tmp, len);
    else             ref_put(ref_out_buf, &ref_out_n, tmp, len);
    return n;
}

int ref_printf(const char* fmt, ...)
{
    va_list ap;
    int r;

    va_start(ap, fmt);
    r = ref_vemit(stdout, fmt, ap);
    va_end(ap);
    return r;
}

int ref_fprintf(FILE* f, const char* fmt, ...)
{
    va_list ap;
    int r;

    va_start(ap, fmt);
    r = ref_vemit(f, fmt, ap);
    va_end(ap);
    return r;
}

int ref_vfprintf(FILE* f, const char* fmt, va_list ap)
{
    return ref_vemit(f, fmt, ap);
}

/* Copies up to cap-1 bytes of the captured stdout (or stderr) text into dst, NUL-terminated. Returns the full length. */
size_t ref_captured_out(char* dst, size_t cap)
{
    size_t n = ref_out_n < cap - 1 ? ref_out_n : cap - 1;
    memcpy(dst, ref_out_buf, n);
    dst[n] = 0;
    return ref_out_n;
}

size_t ref_captured_err(char* dst, size_t cap)
{
    size_t n = ref_err_n < cap - 1 ? ref_err_n : cap - 1;
    memcpy(dst, ref_err_buf, n);
    dst[n] = 0;
    return ref_err_n;
}

static void ref_reset(void)
{
    ref_out_n = 0;
    ref_out_buf[0] = 0;
    ref_err_n = 0;
    ref_err_buf[0] = 0;
}

/* ---- exit() -> longjmp ------------------------------------------------------------------------------------------- */

static jmp_buf ref_jb;
static int ref_jb_armed = 0;

void ref_exit(int code)
{
    if (ref_jb_armed) {
        ref_jb_armed = 0;
        longjmp(ref_jb, code ? code : 1);
    }
    abort();
}

/* ---- redirect the tools' own calls ------------------------------------------------------------------------------- */

#define printf ref_printf
#define fprintf ref_fprintf
#define vfprintf ref_vfprintf
#define exit ref_exit
#define main ref_transicc_main_unused
#include "../../littlecms/utils/common/vprf.c"
#include "../../littlecms/utils/common/xgetopt.c"
#include "../../littlecms/utils/transicc/transicc.c"
#undef main
#undef exit
#undef vfprintf
#undef fprintf
#undef printf

/* ---- wrappers ----------------------------------------------------------------------------------------------------- */

/* C PixelTypeFromChanCount. Returns 1 when C called FatalError (exit), 0 otherwise. *result is -1 on fatal. */
int ref_PixelTypeFromChanCount(int n, int* result)
{
    volatile int status = 0;
    int r = -1;

    ref_reset();
    if (setjmp(ref_jb) == 0) {
        ref_jb_armed = 1;
        r = PixelTypeFromChanCount(n);
        ref_jb_armed = 0;
    } else {
        status = 1;
    }
    *result = r;
    return status;
}

/* C ChanCountFromPixelType. Returns 1 when C called FatalError (exit), 0 otherwise. *result is -1 on fatal. */
int ref_ChanCountFromPixelType(int pt, int* result)
{
    volatile int status = 0;
    int r = -1;

    ref_reset();
    if (setjmp(ref_jb) == 0) {
        ref_jb_armed = 1;
        r = ChanCountFromPixelType(pt);
        ref_jb_armed = 0;
    } else {
        status = 1;
    }
    *result = r;
    return status;
}

/* C OpenStockProfile(0, name) with a NULL-able name, then cmsSaveProfileToMem. Returns 0 when the profile is NULL,
   1 when it was saved (*len bytes written to out, which must hold cap bytes; *len is the full size), 2 when the save
   failed. The profile is closed. Any text the tool printed is in the captured buffers. */
int ref_stock_save(const char* name, unsigned char* out, unsigned int cap, unsigned int* len)
{
    cmsHPROFILE h;
    cmsUInt32Number n = 0;
    int r = 0;

    *len = 0;
    h = OpenStockProfile(0, name);
    if (h == NULL) return 0;

    if (!cmsSaveProfileToMem(h, NULL, &n)) {
        r = 2;
    } else {
        unsigned char* b = (unsigned char*) malloc(n);
        if (b == NULL) {
            r = 2;
        } else if (!cmsSaveProfileToMem(h, b, &n)) {
            r = 2;
        } else {
            *len = n;
            if (n <= cap) memcpy(out, b, n);
            r = 1;
        }
        free(b);
    }
    cmsCloseProfile(h);
    return r;
}

/* C PrintProfileInformation with the given Verbose. h may be NULL (the corrupted-profile message). */
void ref_PrintProfileInformation(cmsHPROFILE h, int verbose)
{
    ref_reset();
    Verbose = verbose;
    PrintProfileInformation(h);
}

/* C PrintBuiltins and PrintRenderingIntents (both write to stderr). */
void ref_PrintBuiltins(void)
{
    ref_reset();
    PrintBuiltins();
}

void ref_PrintRenderingIntents(void)
{
    ref_reset();
    PrintRenderingIntents();
}

/* C static PrintInfo. */
void ref_PrintInfo(cmsHPROFILE h, int info)
{
    ref_reset();
    PrintInfo(h, (cmsInfoType) info);
}

/* C static PrintColorantTable. */
void ref_PrintColorantTable(cmsHPROFILE h, cmsTagSignature sig, const char* title)
{
    ref_reset();
    PrintColorantTable(h, sig, title);
}

/* C static ComponentNames (transicc.c). Writes each name followed by '\n' into out (cap bytes, NUL-terminated) and
   returns the number of names, or -1 when C returned NULL. *range receives the range that ComponentNames stored. */
int ref_ComponentNames(cmsUInt32Number space, int is_input, double* range, char* out, size_t cap)
{
    cmsNAMEDCOLORLIST* l;
    int i, n, count = 0;
    size_t pos = 0;
    char name[cmsMAX_PATH];

    InputRange = -1.0;
    OutputRange = -1.0;
    out[0] = 0;
    l = ComponentNames((cmsColorSpaceSignature) space, (cmsBool) is_input);
    *range = -1.0;
    if (l == NULL) return -1;

    n = cmsNamedColorCount(l);
    for (i = 0; i < n; i++) {
        size_t len;
        cmsNamedColorInfo(l, i, name, NULL, NULL, NULL, NULL);
        len = strlen(name);
        if (pos + len + 1 >= cap) break;
        memcpy(out + pos, name, len);
        pos += len;
        out[pos++] = '\n';
        out[pos] = 0;
        count++;
    }
    *range = is_input ? InputRange : OutputRange;
    cmsFreeNamedColorList(l);
    return count;
}

/* C static SetRange. Writes the two globals after the call. */
void ref_SetRange(double range, int is_input, double* in_out, double* out_out)
{
    SetRange(range, (cmsBool) is_input);
    *in_out = InputRange;
    *out_out = OutputRange;
}

/* Accessors for shim_linkicc.c (unit linkicc-bin): the longjmp buffer and armed flag of the exit() redirect above, and
   the capture-buffer reset, so that another TU can run a tool's main() under the same redirect. */
jmp_buf* ref_jb_handle(void)
{
    return &ref_jb;
}

void ref_set_armed(int armed)
{
    ref_jb_armed = armed;
}

void ref_capture_reset(void)
{
    ref_reset();
}
