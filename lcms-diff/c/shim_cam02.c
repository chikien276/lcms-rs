/* Shim TU: REPLACES src/cmscam02.c in the build. Exposes the static CIECAM02 helpers. */
#include "../../littlecms/src/cmscam02.c"

/* Flat layout matching the Rust Cam02Color: xyz rgb rgbc rgbp rgbpa (15), then
 * a b h e H A J Q s t C M (12). */
#define NF 27
static void to_c(CAM02COLOR* c, const double* f)
{
    memset(c, 0, sizeof(*c));
    memcpy(c->XYZ, f, 3*8); memcpy(c->RGB, f+3, 3*8); memcpy(c->RGBc, f+6, 3*8);
    memcpy(c->RGBp, f+9, 3*8); memcpy(c->RGBpa, f+12, 3*8);
    c->a=f[15]; c->b=f[16]; c->h=f[17]; c->e=f[18]; c->H=f[19]; c->A=f[20];
    c->J=f[21]; c->Q=f[22]; c->s=f[23]; c->t=f[24]; c->C=f[25]; c->M=f[26];
}
static void from_c(const CAM02COLOR* c, double* f)
{
    memcpy(f, c->XYZ, 3*8); memcpy(f+3, c->RGB, 3*8); memcpy(f+6, c->RGBc, 3*8);
    memcpy(f+9, c->RGBp, 3*8); memcpy(f+12, c->RGBpa, 3*8);
    f[15]=c->a; f[16]=c->b; f[17]=c->h; f[18]=c->e; f[19]=c->H; f[20]=c->A;
    f[21]=c->J; f[22]=c->Q; f[23]=c->s; f[24]=c->t; f[25]=c->C; f[26]=c->M;
}
/* model flat: la yb f c nc n nbb ncb z fl d (11) + surround handled as double-free; then adopted white 27 */
static void model_c(cmsCIECAM02* m, const double* p, const double* w)
{
    memset(m, 0, sizeof(*m));
    m->LA=p[0]; m->Yb=p[1]; m->F=p[2]; m->c=p[3]; m->Nc=p[4]; m->n=p[5]; m->Nbb=p[6];
    m->Ncb=p[7]; m->z=p[8]; m->FL=p[9]; m->D=p[10];
    to_c(&m->adoptedWhite, w);
}
double ref_cam_compute_n(const double* p, const double* w){ cmsCIECAM02 m; model_c(&m,p,w); return compute_n(&m); }
double ref_cam_compute_z(const double* p, const double* w){ cmsCIECAM02 m; model_c(&m,p,w); return compute_z(&m); }
double ref_cam_computeNbb(const double* p, const double* w){ cmsCIECAM02 m; model_c(&m,p,w); return computeNbb(&m); }
double ref_cam_computeFL(const double* p, const double* w){ cmsCIECAM02 m; model_c(&m,p,w); return computeFL(&m); }
double ref_cam_computeD(const double* p, const double* w){ cmsCIECAM02 m; model_c(&m,p,w); return computeD(&m); }

#define SIMPLE(name, fn) void ref_cam_##name(const double* in, double* out){ CAM02COLOR c; to_c(&c,in); c=fn(c); from_c(&c,out);} 
#define WITHM(name, fn) void ref_cam_##name(const double* p, const double* w, const double* in, double* out){ cmsCIECAM02 m; CAM02COLOR c; model_c(&m,p,w); to_c(&c,in); c=fn(c,&m); from_c(&c,out);} 
SIMPLE(XYZtoCAT02, XYZtoCAT02)
SIMPLE(CAT02toHPE, CAT02toHPE)
SIMPLE(HPEtoCAT02, HPEtoCAT02)
SIMPLE(CAT02toXYZ, CAT02toXYZ)
WITHM(ChromaticAdaptation, ChromaticAdaptation)
WITHM(NonlinearCompression, NonlinearCompression)
WITHM(ComputeCorrelates, ComputeCorrelates)
WITHM(InverseCorrelates, InverseCorrelates)
WITHM(InverseNonlinearity, InverseNonlinearity)
WITHM(InverseChromaticAdaptation, InverseChromaticAdaptation)
