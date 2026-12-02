/* Shim TU: REPLACES src/cmsgamma.c in the build. Exposes static helpers with a ref_ prefix.
   Other gamma units append their exports below. */
#include "../../littlecms/src/cmsgamma.c"

/* gamma-parametric */
double ref_DefaultEvalParametricFn(int Type, const double Params[10], double R)
{
    return DefaultEvalParametricFn(Type, Params, R);
}
double ref_sigmoid_base(double k, double t) { return sigmoid_base(k, t); }
double ref_inverted_sigmoid_base(double k, double t) { return inverted_sigmoid_base(k, t); }
double ref_sigmoid_factory(double k, double t) { return sigmoid_factory(k, t); }
double ref_inverse_sigmoid_factory(double k, double t) { return inverse_sigmoid_factory(k, t); }
/* Returns the index of |Type| in the default collection (via GetParametricCurveByType on the default
   context), or -1; *nparams receives ParameterCount[index]. */
int ref_GetParametricCurveByType(int Type, unsigned int* nparams)
{
    int idx = -1;
    _cmsParametricCurvesCollection* c = GetParametricCurveByType(NULL, Type, &idx);
    if (c == NULL) return -1;
    *nparams = c->ParameterCount[idx];
    return idx;
}
int ref_IsInSet(int Type) { return IsInSet(Type, &DefaultCurves); }

/* gamma-smooth: w, y, z are 1-based (length >= m+1) */
int ref_smooth2(const float* w, const float* y, float* z, float lambda, int m)
{
    return smooth2(NULL, (cmsFloat32Number*)w, (cmsFloat32Number*)y, z, lambda, m);
}

/* test-gamma-join: CheckJointCurvesDescending's table-cheated curve (testcms2.c 2687-2711). */
cmsToneCurve* ref_BuildFakedDescending(void)
{
    cmsInt32Number i;
    cmsToneCurve* Forward = cmsBuildGamma(NULL, 2.2);
    for (i = 0; i < 4096; i++)
        Forward->Table16[i] = 0xffff - Forward->Table16[i];
    Forward->Segments[0].Type = 0;
    return Forward;
}
