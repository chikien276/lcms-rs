/* Shim TU (unit test-plugin-header): the header plug-in of testbed/testplugin.c
 * (ReadHeaderPluginSample, WriteHeaderPluginSample, HeaderPluginSample) copied verbatim, with the body of
 * CheckHeaderPlugin exposed as ph_run(). Symbols prefixed ph_ / Header* kept static. */
#include <string.h>
#include <stdlib.h>
#include "lcms2.h"
#include "lcms2_plugin.h"

#define HEADER_PLUGIN_TEST_OFFSET 100

static const cmsUInt8Number HeaderPluginMarker[] = { 0x4c, 0x43, 0x4d, 0x53 };
static cmsContext HeaderPluginContext = NULL;
static cmsUInt32Number HeaderPluginReadCount = 0;
static cmsUInt32Number HeaderPluginWriteCount = 0;
static cmsBool HeaderPluginBadParameters = FALSE;

static
cmsBool ReadHeaderPluginSample(cmsContext ContextID, cmsHPROFILE hProfile, cmsIOHANDLER* io)
{
    cmsUInt8Number Marker[sizeof(HeaderPluginMarker)];
    HeaderPluginReadCount++;
    if (ContextID != HeaderPluginContext || hProfile == NULL || io == NULL ||
        io->Tell(io) != sizeof(cmsICCHeader)) {
        HeaderPluginBadParameters = TRUE;
        return FALSE;
    }
    if (!io->Seek(io, HEADER_PLUGIN_TEST_OFFSET)) return FALSE;
    if (io->Read(io, Marker, sizeof(Marker), 1) != 1) return FALSE;
    return memcmp(Marker, HeaderPluginMarker, sizeof(Marker)) == 0;
}

static
cmsBool WriteHeaderPluginSample(cmsContext ContextID, cmsHPROFILE hProfile, cmsIOHANDLER* io)
{
    HeaderPluginWriteCount++;
    if (ContextID != HeaderPluginContext || hProfile == NULL || io == NULL ||
        io->Tell(io) != sizeof(cmsICCHeader)) {
        HeaderPluginBadParameters = TRUE;
        return FALSE;
    }
    if (!io->Seek(io, HEADER_PLUGIN_TEST_OFFSET)) return FALSE;
    return io->Write(io, sizeof(HeaderPluginMarker), HeaderPluginMarker);
}

static cmsPluginHeader HeaderPluginSample = {
    { cmsPluginMagicNumber, LCMS_VERSION, cmsPluginHeaderSig, NULL },
    0x05000000,
    ReadHeaderPluginSample,
    WriteHeaderPluginSample
};

/* out[0]=incomplete read accepted, [1]=incomplete write accepted, [2]=installed, [3]=5.1 save accepted,
 * [4]=bytes needed, [5]=writes after sizing, [6]=writes after save 1, [7]=writes after save 2,
 * [8]=data1==data2, [9]=core open without plugin succeeded, [10]=4.4 sizing ok w/o plugin,
 * [11]=4.5 sizing ok w/o plugin, [12]=round trip with plugin ok, [13]=read count, [14]=bad params,
 * [15]=data1 size written. data1 receives up to cap bytes. */
int ph_run(unsigned int* out, unsigned char* data1, unsigned int cap)
{
    cmsContext ctx = cmsCreateContext(NULL, NULL);
    cmsPluginHeader Inc;
    cmsHPROFILE P, R, W;
    unsigned char* d2;
    cmsUInt32Number need = 0, sz;

    memset(out, 0, 16 * sizeof(unsigned int));
    HeaderPluginReadCount = HeaderPluginWriteCount = 0;
    HeaderPluginBadParameters = FALSE;
    HeaderPluginContext = ctx;
    cmsSetLogErrorHandlerTHR(ctx, NULL);
    cmsSetLogErrorHandler(NULL);

    Inc = HeaderPluginSample; Inc.ReadPtr = NULL;
    out[0] = cmsPluginTHR(ctx, &Inc) ? 1 : 0;
    Inc = HeaderPluginSample; Inc.WritePtr = NULL;
    out[1] = cmsPluginTHR(ctx, &Inc) ? 1 : 0;
    out[2] = cmsPluginTHR(ctx, &HeaderPluginSample) ? 1 : 0;

    P = cmsCreate_sRGBProfileTHR(ctx);
    cmsSetEncodedICCversion(P, 0x05100000);
    out[3] = cmsSaveProfileToMem(P, NULL, &need) ? 1 : 0;
    cmsSetEncodedICCversion(P, 0x05000000);
    need = 0;
    cmsSaveProfileToMem(P, NULL, &need);
    out[4] = need;
    out[5] = HeaderPluginWriteCount;
    d2 = (unsigned char*) malloc(need);
    sz = need;
    cmsSaveProfileToMem(P, data1, &sz);
    out[6] = HeaderPluginWriteCount;
    sz = need;
    cmsSaveProfileToMem(P, d2, &sz);
    out[7] = HeaderPluginWriteCount;
    out[8] = memcmp(data1, d2, need) == 0;
    free(d2);

    W = cmsOpenProfileFromMem(data1, need);
    out[9] = W != NULL;
    if (W) cmsCloseProfile(W);

    W = cmsCreate_sRGBProfile();
    cmsSetEncodedICCversion(W, 0x04400000);
    sz = 0; out[10] = cmsSaveProfileToMem(W, NULL, &sz) ? 1 : 0;
    cmsSetEncodedICCversion(W, 0x04500000);
    sz = 0; out[11] = cmsSaveProfileToMem(W, NULL, &sz) ? 1 : 0;
    cmsCloseProfile(W);

    /* round trip with the plug-in context: open via THR */
    R = cmsOpenProfileFromMemTHR(ctx, data1, need);
    out[12] = R != NULL;
    if (R) cmsCloseProfile(R);
    out[13] = HeaderPluginReadCount;
    out[14] = HeaderPluginBadParameters;
    out[15] = need;
    (void) cap;
    cmsCloseProfile(P);
    cmsDeleteContext(ctx);
    return 1;
}
