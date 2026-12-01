/* Shim TU (unit utils-std-support): thin wrappers over the xgetopt.c and vprf.c code that shim_utils_common.c already
   compiles (xgetopt, xoptind, xoptarg, SaveMemoryBlock are non-static there). Does not include any source itself. */
#include <stdio.h>
#include <string.h>

extern int xoptind;
extern char* xoptarg;
extern int xgetopt(int argc, char* argv[], char* optionS);
extern int SaveMemoryBlock(const unsigned char* Buffer, unsigned int dwLen, const char* Filename);

/* xgetopt keeps a static cursor. Calling it with argc <= xoptind takes its EOF path, which clears the cursor. */
void ref_xgetopt_reset(void)
{
    char* dummy[1] = { NULL };
    xoptind = 99;
    (void) xgetopt(1, dummy, "");
    xoptind = 1;
    xoptarg = NULL;
}

/* Runs xgetopt over argv until EOF or an error (or max calls). Per call: ret[i], optind[i] and the optarg text
   (copied NUL-terminated at args + i*argcap; first byte 0 and has_arg[i] = 0 when NULL). Returns the call count. */
int ref_xgetopt_run(int argc, char** argv, const char* spec, int max, int* ret, int* optind_out, int* has_arg,
                    char* args, int argcap)
{
    int n = 0;
    ref_xgetopt_reset();
    while (n < max) {
        int r = xgetopt(argc, argv, (char*) spec);
        ret[n] = r;
        optind_out[n] = xoptind;
        has_arg[n] = xoptarg != NULL;
        args[n * argcap] = 0;
        if (xoptarg) { strncpy(args + n * argcap, xoptarg, argcap - 1); args[n * argcap + argcap - 1] = 0; }
        n++;
        if (r == -1) break;
    }
    ref_xgetopt_reset();
    return n;
}

int ref_SaveMemoryBlock(const unsigned char* buf, unsigned int len, const char* name)
{
    return SaveMemoryBlock(buf, len, name);
}

#include <stdlib.h>
double ref_atof(const char* s) { return atof(s); }
int ref_us_atoi(const char* s) { return atoi(s); }
