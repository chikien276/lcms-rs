/* Shim TU: REPLACES src/cmsio0.c in the build. Exposes the static version helpers (io0-version).
   NOTE: any other unit needing static cmsio0.c functions must add its wrappers HERE (one TU only). */
#include "../../littlecms/src/cmsio0.c"

cmsUInt32Number ref_base_to_base(cmsUInt32Number in, int a, int b) { return BaseToBase(in, a, b); }
cmsUInt32Number ref_validated_version(cmsUInt32Number w) { return _validatedVersion(w); }
int ref_valid_device_class(cmsUInt32Number cl) { return validDeviceClass((cmsProfileClassSignature) cl); }
cmsUInt32Number ref_supported_icc_version(cmsContext ctx) { return SupportedICCVersion(ctx); }

/* ---- io0-header-rw wrappers ---- */
int ref_compatible_types(cmsContext ctx, cmsUInt32Number a, cmsUInt32Number b)
{
    return CompatibleTypes(_cmsGetTagDescriptor(ctx, (cmsTagSignature) a), _cmsGetTagDescriptor(ctx, (cmsTagSignature) b));
}

/* Appends a raw slot to the tag directory of a profile (no payload). Returns the new TagCount. */
int ref_push_tag_slot(cmsHPROFILE h, cmsUInt32Number sig, cmsUInt32Number off, cmsUInt32Number size)
{
    _cmsICCPROFILE* Icc = (_cmsICCPROFILE*) h;
    if (Icc->TagCount >= MAX_TABLE_TAG) return -1;
    Icc->TagNames[Icc->TagCount] = (cmsTagSignature) sig;
    Icc->TagOffsets[Icc->TagCount] = off;
    Icc->TagSizes[Icc->TagCount] = size;
    Icc->TagCount++;
    return (int) Icc->TagCount;
}

/* Runs _cmsWriteHeader on a profile against a caller-owned handler, then detaches the handler again. */
int ref_write_header(cmsHPROFILE h, cmsIOHANDLER* io, cmsUInt32Number used)
{
    _cmsICCPROFILE* Icc = (_cmsICCPROFILE*) h;
    cmsIOHANDLER* old = Icc->IOhandler;
    int rc;
    Icc->IOhandler = io;
    rc = _cmsWriteHeader(Icc, used);
    Icc->IOhandler = old;
    return rc;
}

/* ---- io0-tag-dir wrappers (static cmsio0.c helpers; same TU, see the note at the top) ---- */
int ref_search_one_tag(cmsHPROFILE h, cmsUInt32Number sig)
{
    return SearchOneTag((_cmsICCPROFILE*) h, (cmsTagSignature) sig);
}

/* Returns the _cmsNewTag result (1 or 0). On success *pos is the slot index. */
int ref_new_tag(cmsHPROFILE h, cmsUInt32Number sig, int* pos)
{
    return _cmsNewTag((_cmsICCPROFILE*) h, (cmsTagSignature) sig, pos);
}

void ref_delete_tag_by_pos(cmsHPROFILE h, int i)
{
    _cmsDeleteTagByPos((_cmsICCPROFILE*) h, i);
}

void ref_free_one_tag(cmsHPROFILE h, cmsUInt32Number i)
{
    freeOneTag((_cmsICCPROFILE*) h, i);
}

/* IsTypeSupported on the descriptor of `desc_sig`. -1 when the descriptor does not exist. */
int ref_is_type_supported(cmsContext ctx, cmsUInt32Number desc_sig, cmsUInt32Number type)
{
    cmsTagDescriptor* d = (cmsTagDescriptor*) _cmsGetTagDescriptor(ctx, (cmsTagSignature) desc_sig);
    if (d == NULL) return -1;
    return IsTypeSupported(d, (cmsTagTypeSignature) type);
}

/* Directory position i as the parallel arrays hold it. out[0..7] = sig, linked, offset, size, save_as_raw,
   has_payload (TagPtrs != NULL), has_handler (TagTypeHandlers != NULL). Returns 0 when i >= TagCount. */
int ref_dir_entry(cmsHPROFILE h, cmsUInt32Number i, cmsUInt32Number* out)
{
    _cmsICCPROFILE* Icc = (_cmsICCPROFILE*) h;
    if (i >= Icc->TagCount) return 0;
    out[0] = (cmsUInt32Number) Icc->TagNames[i];
    out[1] = (cmsUInt32Number) Icc->TagLinked[i];
    out[2] = Icc->TagOffsets[i];
    out[3] = Icc->TagSizes[i];
    out[4] = Icc->TagSaveAsRaw[i] ? 1 : 0;
    out[5] = Icc->TagPtrs[i] != NULL ? 1 : 0;
    out[6] = Icc->TagTypeHandlers[i] != NULL ? 1 : 0;
    return 1;
}
