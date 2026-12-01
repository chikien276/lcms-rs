/* Shim TU (unit test-plugin-tags-mpe): the tag-type and MPE plug-ins of testbed/testplugin.c
 * (Type_int_*, Hidden/TagType plug-in descriptors, CheckTagTypePlugin, EvaluateNegate, StageAllocNegate,
 * Type_negate_*, CheckMPEPlugin), copied verbatim, with the check bodies split into save and read halves
 * so the Rust tests can compare the serialized bytes and read results. Exported symbols are prefixed ptm_. */
#include <stdlib.h>
#include <string.h>
#include "lcms2.h"
#include "lcms2_plugin.h"

#define SigIntType      ((cmsTagTypeSignature)  0x74747448)
#define SigInt          ((cmsTagSignature)  0x74747448)
#define SigInt32        ((cmsTagSignature)  0x74747449)

static
void *Type_int_Read(struct _cms_typehandler_struct* self, cmsIOHANDLER* io, cmsUInt32Number* nItems, cmsUInt32Number SizeOfTag)
{
    cmsUInt32Number* Ptr = (cmsUInt32Number*) _cmsMalloc(self ->ContextID, sizeof(cmsUInt32Number));
    if (Ptr == NULL) return NULL;
    if (!_cmsReadUInt32Number(io, Ptr)) return NULL;
    *nItems = 1;
    return Ptr;
}

static
cmsBool Type_int_Write(struct _cms_typehandler_struct* self, cmsIOHANDLER* io, void* Ptr, cmsUInt32Number nItems)
{
    return _cmsWriteUInt32Number(io, *(cmsUInt32Number*) Ptr);
}

static
void* Type_int_Dup(struct _cms_typehandler_struct* self, const void *Ptr, cmsUInt32Number n)
{
    return _cmsDupMem(self ->ContextID, Ptr, n * sizeof(cmsUInt32Number));
}

static
void Type_int_Free(struct _cms_typehandler_struct* self, void* Ptr)
{
    _cmsFree(self ->ContextID, Ptr);
}

static cmsPluginTag HiddenTagPluginSample = {
    { cmsPluginMagicNumber, 2060, cmsPluginTagSig, NULL},
    SigInt,  {  1, 1, { SigIntType }, NULL }
};

static cmsPluginTag HiddenTagPluginSample2 = {
    { cmsPluginMagicNumber, 2060, cmsPluginTagSig, (cmsPluginBase*) &HiddenTagPluginSample},
    SigInt32,  {  1, 1, { cmsSigUInt32ArrayType }, NULL }
};

static cmsPluginTagType TagTypePluginSample = {
     { cmsPluginMagicNumber, 2060, cmsPluginTagTypeSig,  (cmsPluginBase*) &HiddenTagPluginSample2},
     { SigIntType, Type_int_Read, Type_int_Write, Type_int_Dup, Type_int_Free, NULL }
};

/* ctx -> dup -> dup, then the first two deleted: returns the innermost copy. */
static cmsContext chain(void* plugin)
{
    cmsContext ctx = cmsCreateContext(NULL, NULL);
    cmsContext cpy, cpy2;
    cmsPluginTHR(ctx, plugin);
    cpy = cmsDupContext(ctx, NULL);
    cpy2 = cmsDupContext(cpy, NULL);
    cmsDeleteContext(ctx);
    cmsDeleteContext(cpy);
    return cpy2;
}

/* Save half of CheckTagTypePlugin. Query with out == NULL. Returns 1 on success. */
int ptm_tag_type_save(cmsUInt32Number myTag, cmsUInt32Number myTag32, void* out, cmsUInt32Number* len)
{
    cmsContext cpy2 = chain(&TagTypePluginSample);
    cmsHPROFILE h = cmsCreateProfilePlaceholder(cpy2);
    int rc = 0;
    if (h != NULL && cmsWriteTag(h, SigInt, &myTag) && cmsWriteTag(h, SigInt32, &myTag32))
        rc = cmsSaveProfileToMem(h, out, len);
    if (h) cmsCloseProfile(h);
    cmsDeleteContext(cpy2);
    return rc;
}

/* Read half of CheckTagTypePlugin. found[i] = 1 when cmsReadTag returned non-NULL. */
int ptm_tag_type_read(const void* data, cmsUInt32Number len, int with_plugin, int found[2], cmsUInt32Number val[2])
{
    cmsContext cpy2 = with_plugin ? chain(&TagTypePluginSample) : NULL;
    cmsHPROFILE h;
    cmsUInt32Number* ptr;
    found[0] = found[1] = 0; val[0] = val[1] = 0;
    cmsSetLogErrorHandler(NULL);
    h = with_plugin ? cmsOpenProfileFromMemTHR(cpy2, data, len) : cmsOpenProfileFromMem(data, len);
    if (h == NULL) { if (cpy2) cmsDeleteContext(cpy2); return 0; }
    ptr = (cmsUInt32Number*) cmsReadTag(h, SigInt);
    if (ptr) { found[0] = 1; val[0] = *ptr; }
    ptr = (cmsUInt32Number*) cmsReadTag(h, SigInt32);
    if (ptr) { found[1] = 1; val[1] = *ptr; }
    cmsCloseProfile(h);
    if (cpy2) cmsDeleteContext(cpy2);
    return 1;
}

#define SigNegateType ((cmsStageSignature)0x6E202020)

static
void EvaluateNegate(const cmsFloat32Number In[], cmsFloat32Number Out[], const cmsStage *mpe)
{
    Out[0] = 1.0f - In[0];
    Out[1] = 1.0f - In[1];
    Out[2] = 1.0f - In[2];
}

static
cmsStage* StageAllocNegate(cmsContext ContextID)
{
    return _cmsStageAllocPlaceholder(ContextID, SigNegateType, 3, 3, EvaluateNegate, NULL, NULL, NULL);
}

static
void *Type_negate_Read(struct _cms_typehandler_struct* self, cmsIOHANDLER* io, cmsUInt32Number* nItems, cmsUInt32Number SizeOfTag)
{
    cmsUInt16Number   Chans;
    if (!_cmsReadUInt16Number(io, &Chans)) return NULL;
    if (Chans != 3) return NULL;
    *nItems = 1;
    return StageAllocNegate(self -> ContextID);
}

static
cmsBool Type_negate_Write(struct _cms_typehandler_struct* self, cmsIOHANDLER* io, void* Ptr, cmsUInt32Number nItems)
{
    if (!_cmsWriteUInt16Number(io, 3)) return FALSE;
    return TRUE;
}

static cmsPluginMultiProcessElement MPEPluginSample = {
    {cmsPluginMagicNumber, 2060, cmsPluginMultiProcessElementSig, NULL},
    { (cmsTagTypeSignature) SigNegateType, Type_negate_Read, Type_negate_Write, NULL, NULL, NULL }
};

/* Pipeline evaluation half of CheckMPEPlugin. */
void ptm_negate_eval(const float in[3], float out[3])
{
    cmsContext cpy2 = chain(&MPEPluginSample);
    cmsPipeline* pipe = cmsPipelineAlloc(cpy2, 3, 3);
    cmsPipelineInsertStage(pipe, cmsAT_BEGIN, StageAllocNegate(cpy2));
    cmsPipelineEvalFloat(in, out, pipe);
    cmsPipelineFree(pipe);
    cmsDeleteContext(cpy2);
}

/* Save half of CheckMPEPlugin. Query with out == NULL. */
int ptm_mpe_save(void* out, cmsUInt32Number* len)
{
    cmsContext cpy2 = chain(&MPEPluginSample);
    cmsHPROFILE h = cmsCreateProfilePlaceholder(cpy2);
    cmsPipeline* pipe = cmsPipelineAlloc(cpy2, 3, 3);
    int rc = 0;
    cmsPipelineInsertStage(pipe, cmsAT_BEGIN, StageAllocNegate(cpy2));
    if (h != NULL && cmsWriteTag(h, cmsSigDToB3Tag, pipe))
        rc = cmsSaveProfileToMem(h, out, len);
    cmsPipelineFree(pipe);
    if (h) cmsCloseProfile(h);
    cmsDeleteContext(cpy2);
    return rc;
}

/* Read half of CheckMPEPlugin: returns 1 when the DToB3 pipeline was read, evaluating it into out. */
int ptm_mpe_read(const void* data, cmsUInt32Number len, int with_plugin, const float in[3], float out[3])
{
    cmsContext cpy2 = with_plugin ? chain(&MPEPluginSample) : NULL;
    cmsHPROFILE h;
    cmsPipeline* pipe;
    int rc = 0;
    cmsSetLogErrorHandler(NULL);
    h = with_plugin ? cmsOpenProfileFromMemTHR(cpy2, data, len) : cmsOpenProfileFromMem(data, len);
    if (h == NULL) { if (cpy2) cmsDeleteContext(cpy2); return -1; }
    pipe = (cmsPipeline*) cmsReadTag(h, cmsSigDToB3Tag);
    if (pipe != NULL) { cmsPipelineEvalFloat(in, out, pipe); rc = 1; }
    cmsCloseProfile(h);
    if (cpy2) cmsDeleteContext(cpy2);
    return rc;
}
