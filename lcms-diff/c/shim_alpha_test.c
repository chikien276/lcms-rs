/* Shim TU (no src include): compiles testbed/alpha_test.c unmodified, so its non-static premul functions
 * (to_premul8_float, from_premul16, ...) are linkable. Its main() is renamed so it cannot clash with the
 * test binary's main. Owner: test-alpha-fixed. */
#define main lcms_alpha_test_main
#include "../../littlecms/testbed/alpha_test.c"
#undef main
