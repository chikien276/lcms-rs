/* Shim TU (unit linkicc-bin): compiles utils/linkicc/linkicc.c unmodified, with main() renamed and its exit() and
   printf calls redirected. The capture buffers, the exit() longjmp and FatalError live in shim_utils_common.c, which
   also compiles vprf.c and xgetopt.c. This TU uses those through the accessors defined there. */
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

/* exit() of linkicc itself (Help). It records the status and jumps to the same buffer FatalError's exit() uses. */
static int lk_exit_seen = 0;
static int lk_exit_code = 0;

static void lk_exit(int code)
{
    lk_exit_seen = 1;
    lk_exit_code = code;
    ref_set_armed(0);
    longjmp(*ref_jb_handle(), 1);
}

#define printf ref_printf
#define fprintf ref_fprintf
#define exit lk_exit
#define main ref_linkicc_main
#include "../../littlecms/utils/linkicc/linkicc.c"
#undef main
#undef exit
#undef fprintf
#undef printf

/* Runs linkicc's main() with the statics reset to their C initial values. Returns the exit status: 0 for a normal
   return or Help, 1 for FatalError, and the code passed to exit() otherwise. The text written is in the capture
   buffers (ref_captured_out / ref_captured_err). */
int ref_linkicc_run(int argc, char** argv)
{
    int r = 0;

    Verbose = 0;
    Description = "Devicelink profile";
    Copyright = "No copyright, use freely";
    Intent = INTENT_PERCEPTUAL;
    cOutProf = "devicelink.icc";
    PrecalcMode = 1;
    NumOfGridPoints = 0;
    ObserverAdaptationState = 1.0;
    BlackPointCompensation = FALSE;
    InkLimit = 400;
    lUse8bits = FALSE;
    TagResult = FALSE;
    KeepLinearization = FALSE;
    Version = 4.3;
    lk_exit_seen = 0;
    lk_exit_code = 0;

    ref_xgetopt_reset();
    ref_capture_reset();

    if (setjmp(*ref_jb_handle()) == 0) {
        ref_set_armed(1);
        r = ref_linkicc_main(argc, argv);
        ref_set_armed(0);
    } else {
        ref_set_armed(0);
        r = lk_exit_seen ? lk_exit_code : 1;
    }
    return r;
}
