/* Shim TU: REPLACES src/cmslut.c in the build. Exposes static helpers with a ref_ prefix. */
#include "../../littlecms/src/cmslut.c"

void ref_FromFloatTo16(const cmsFloat32Number In[], cmsUInt16Number Out[], cmsUInt32Number n)
{
    FromFloatTo16(In, Out, n);
}
void ref_From16ToFloat(const cmsUInt16Number In[], cmsFloat32Number Out[], cmsUInt32Number n)
{
    From16ToFloat(In, Out, n);
}

/* lut-stage-clut: static CLUT evaluators and CubeSize. */
void ref_EvaluateCLUTfloat(const cmsFloat32Number In[], cmsFloat32Number Out[], const cmsStage* mpe)
{
    EvaluateCLUTfloat(In, Out, mpe);
}
void ref_EvaluateCLUTfloatIn16(const cmsFloat32Number In[], cmsFloat32Number Out[], const cmsStage* mpe)
{
    EvaluateCLUTfloatIn16(In, Out, mpe);
}

/* lut-stage-eval-pcs: run a stage's EvalPtr (static Evaluate* functions) directly. */
void ref_EvalStage(const cmsStage* mpe, const cmsFloat32Number In[], cmsFloat32Number Out[])
{
    mpe->EvalPtr(In, Out, mpe);
}
