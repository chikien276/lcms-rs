/* Shim TU: REPLACES src/cmssm.c in the build. Exposes the static GBD helpers and a sector dump. */
#include "../../littlecms/src/cmssm.c"

double ref_gbd_atan2(double y, double x) { return _cmsAtan2(y, x); }

void ref_gbd_to_spherical(const double* v, double* out)
{
    cmsVEC3 a; cmsSpherical s;
    a.n[0] = v[0]; a.n[1] = v[1]; a.n[2] = v[2];
    ToSpherical(&s, &a);
    out[0] = s.r; out[1] = s.alpha; out[2] = s.theta;
}

void ref_gbd_to_cartesian(const double* sp, double* out)
{
    cmsSpherical s; cmsVEC3 v;
    s.r = sp[0]; s.alpha = sp[1]; s.theta = sp[2];
    ToCartesian(&v, &s);
    out[0] = v.n[0]; out[1] = v.n[1]; out[2] = v.n[2];
}

void ref_gbd_quantize(const double* sp, int* out)
{
    cmsSpherical s; int a, t;
    s.r = sp[0]; s.alpha = sp[1]; s.theta = sp[2];
    QuantizeToSector(&s, &a, &t);
    out[0] = a; out[1] = t;
}

/* l1 = a(3) u(3); l2 = a(3) u(3) */
void ref_gbd_closest(const double* l1, const double* l2, double* out)
{
    cmsLine A, B; cmsVEC3 r;
    memcpy(A.a.n, l1, 24); memcpy(A.u.n, l1 + 3, 24);
    memcpy(B.a.n, l2, 24); memcpy(B.u.n, l2 + 3, 24);
    ClosestLineToLine(&r, &A, &B);
    out[0] = r.n[0]; out[1] = r.n[1]; out[2] = r.n[2];
}

/* out: 256 * 4 doubles (type, r, alpha, theta), index theta*16+alpha */
void ref_gbd_dump(cmsHANDLE h, double* out)
{
    cmsGDB* g = (cmsGDB*) h; int t, a;
    for (t = 0; t < SECTORS; t++) for (a = 0; a < SECTORS; a++) {
        const cmsGDBPoint* p = &g->Gamut[t][a]; double* o = out + (t * SECTORS + a) * 4;
        o[0] = (double) p->Type; o[1] = p->p.r; o[2] = p->p.alpha; o[3] = p->p.theta;
    }
}
