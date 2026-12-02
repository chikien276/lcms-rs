/* Shim TU (unit psicc-bin): compiles utils/psicc/psicc.c unmodified, with main() renamed and its exit() and
   printf/fprintf calls redirected. Capture buffers, the exit() longjmp and FatalError live in shim_utils_common.c.
   fprintf to the output FILE is captured when it is stdout and goes to the real file otherwise (ref_vemit). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include "lcms2.h"
#include "../../littlecms/utils/common/utils.h"

extern int ref_printf(const char* fmt, ...);
extern int ref_fprintf(FILE* f, const char* fmt, ...);
extern jmp_buf* ref_jb_handle(void);
extern void ref_set_armed(int armed);
extern void ref_capture_reset(void);
extern void ref_xgetopt_reset(void);

static int ps_exit_seen = 0;
static int ps_exit_code = 0;

static void ps_exit(int code)
{
    ps_exit_seen = 1;
    ps_exit_code = code;
    ref_set_armed(0);
    longjmp(*ref_jb_handle(), 1);
}

#include <stdarg.h>

/* Large-output capture for stdout: the shared capture buffer is 64 KiB and formats through a 4 KiB scratch, too small
   for a CRD. stderr text still goes to the shared buffers. Other FILEs (the output file) get the real fprintf. */
static char* ps_out = NULL;
static size_t ps_out_n = 0;

static int ps_fprintf(FILE* f, const char* fmt, ...)
{
    va_list ap, ap2;
    int n;

    if (f == stderr) {
        char tmp[4096];
        va_start(ap, fmt);
        n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
        va_end(ap);
        return n < 0 ? n : ref_fprintf(f, "%s", tmp);
    }
    va_start(ap, fmt);
    va_copy(ap2, ap);
    if (f == stdout) {
        n = vsnprintf(NULL, 0, fmt, ap);
        if (n > 0) {
            ps_out = (char*) realloc(ps_out, ps_out_n + (size_t) n + 1);
            vsnprintf(ps_out + ps_out_n, (size_t) n + 1, fmt, ap2);
            ps_out_n += (size_t) n;
        }
    } else {
        n = vfprintf(f, fmt, ap2);
    }
    va_end(ap2);
    va_end(ap);
    return n;
}

size_t ref_psicc_stdout(char* dst, size_t cap)
{
    size_t n = ps_out_n < cap ? ps_out_n : cap;
    if (n) memcpy(dst, ps_out, n);
    return ps_out_n;
}

#define printf ref_printf
#define fprintf ps_fprintf
#define exit ps_exit
#define main ref_psicc_main
#include "../../littlecms/utils/psicc/psicc.c"
#undef main
#undef exit
#undef fprintf
#undef printf

int ref_psicc_run(int argc, char** argv)
{
    int r = 0;

    Verbose = 0;
    cInProf = NULL;
    cOutProf = NULL;
    Intent = INTENT_PERCEPTUAL;
    OutFile = NULL;
    BlackPointCompensation = FALSE;
    Undecorated = FALSE;
    PrecalcMode = 1;
    NumOfGridPoints = 0;
    ps_exit_seen = 0;
    ps_exit_code = 0;
    ps_out_n = 0;

    ref_xgetopt_reset();
    ref_capture_reset();

    if (setjmp(*ref_jb_handle()) == 0) {
        ref_set_armed(1);
        r = ref_psicc_main(argc, argv);
        ref_set_armed(0);
    } else {
        ref_set_armed(0);
        r = ps_exit_seen ? ps_exit_code : 1;
    }
    return r;
}
