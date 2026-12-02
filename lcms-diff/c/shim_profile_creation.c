/* Shim TU (unit test-profile-creation): compiles testbed/testcms2.c unmodified so that the real C drivers
 * CheckProfileCreation, CheckVersionHeaderWriting and CheckMultilocalizedProfile (static) can be called.
 * Its main() is renamed. cmsSaveProfileToFile is intercepted to keep the bytes of the last file saved
 * (alltags.icc), so the Rust side can read C's own output. */
#include <stdlib.h>
#include <string.h>
#include "lcms2.h"

static unsigned char* shim_pc_saved = NULL;
static unsigned int shim_pc_saved_len = 0;

static cmsBool shim_pc_save(cmsHPROFILE h, const char* file);
#define cmsSaveProfileToFile shim_pc_save
#define main lcms_testcms2_main
#include "../../littlecms/testbed/testcms2.c"
#undef main
#undef cmsSaveProfileToFile

static cmsBool shim_pc_save(cmsHPROFILE h, const char* file)
{
    cmsUInt32Number n = 0;
    if (cmsSaveProfileToMem(h, NULL, &n)) {
        unsigned char* b = (unsigned char*) malloc(n);
        if (b && cmsSaveProfileToMem(h, b, &n)) {
            free(shim_pc_saved);
            shim_pc_saved = b;
            shim_pc_saved_len = n;
        } else free(b);
    }
    return cmsSaveProfileToFile(h, file);
}

/* Each returns the C check's result (1 = pass). Run with cwd containing crayons.icc, writable. */
int shim_pc_check_profile_creation(void) { return CheckProfileCreation(); }
int shim_pc_check_version_header(void) { return CheckVersionHeaderWriting(); }
int shim_pc_check_multilocalized(void) { return CheckMultilocalizedProfile(); }
const unsigned char* shim_pc_saved_bytes(unsigned int* n) { *n = shim_pc_saved_len; return shim_pc_saved; }

/* ---- unit test-profile-builders: the static builders of testcms2.c 361-730 ---- */
/* which: 0 AboveRGB, 1 Gray22, 2 Gray30, 3 GrayLab, 4 CMYK devicelink, 5 FakeCMYK(300, sRGB),
 * 6 FakeCMYK(300, AboveRGB), 7 FakeCMYK(150, sRGB). Returns a new profile handle (caller closes). */
cmsHPROFILE shim_pb_create(int which)
{
    switch (which) {
    case 0: return Create_AboveRGB();
    case 1: return Create_Gray22();
    case 2: return Create_Gray30();
    case 3: return Create_GrayLab();
    case 4: return Create_CMYK_DeviceLink();
    case 5: return CreateFakeCMYK(300, FALSE);
    case 6: return CreateFakeCMYK(300, TRUE);
    case 7: return CreateFakeCMYK(150, FALSE);
    }
    return NULL;
}

double shim_pb_clip(double v) { return Clip(v); }

/* Runs the real CreateTestProfiles / RemoveTestProfiles in the current directory. */
int shim_pb_create_test_profiles(void) { return CreateTestProfiles(); }
void shim_pb_remove_test_profiles(void) { RemoveTestProfiles(); }
