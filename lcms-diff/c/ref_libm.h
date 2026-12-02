/* Expose POSIX functions (setenv, fileno) under -std=c99 on glibc; must precede every system header. */
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif
/* Force-included into every C TU of the reference build (-include).
 * Routes libm calls to Rust-exported lcmsref_* functions (libm crate), so that
 * transcendental results are bit-identical to lcms-core (PLAN D1).
 * Also routes time() to a fixed clock. */
#ifndef LCMSREF_LIBM_H
#define LCMSREF_LIBM_H

#include <math.h>
#include <time.h>

double lcmsref_pow(double, double);
double lcmsref_exp(double);
double lcmsref_log(double);
double lcmsref_log10(double);
double lcmsref_sqrt(double);
double lcmsref_cbrt(double);
double lcmsref_sin(double);
double lcmsref_cos(double);
double lcmsref_atan(double);
double lcmsref_atan2(double, double);
double lcmsref_floor(double);
double lcmsref_ceil(double);
double lcmsref_fabs(double);
float  lcmsref_powf(float, float);
float  lcmsref_floorf(float);
float  lcmsref_ceilf(float);
time_t lcmsref_time(time_t*);

#undef pow
#undef exp
#undef log
#undef log10
#undef sqrt
#undef cbrt
#undef sin
#undef cos
#undef atan
#undef atan2
#undef floor
#undef ceil
#undef fabs
#undef powf
#undef floorf
#undef ceilf
#define pow     lcmsref_pow
#define exp     lcmsref_exp
#define log     lcmsref_log
#define log10   lcmsref_log10
#define sqrt    lcmsref_sqrt
#define cbrt    lcmsref_cbrt
#define sin     lcmsref_sin
#define cos     lcmsref_cos
#define atan    lcmsref_atan
#define atan2   lcmsref_atan2
#define floor   lcmsref_floor
#define ceil    lcmsref_ceil
#define fabs    lcmsref_fabs
#define powf    lcmsref_powf
#define floorf  lcmsref_floorf
#define ceilf   lcmsref_ceilf
#define time    lcmsref_time

#endif
