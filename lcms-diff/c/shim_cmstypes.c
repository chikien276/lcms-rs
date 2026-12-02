/* Shim TU: REPLACES src/cmstypes.c in the build. Exposes the static helpers of the types-core unit.
 * Other types-* units append their own wrappers below (append only; keep sections separated). */
#include "../../littlecms/src/cmstypes.c"

/* ---- types-core ---- */

cmsUInt32Number ref_tc_wchar_size(void) { return (cmsUInt32Number) sizeof(wchar_t); }

cmsInt32Number ref_tc_is_surrogate(cmsUInt32Number u) { return is_surrogate(u); }
cmsInt32Number ref_tc_is_high_surrogate(cmsUInt32Number u) { return is_high_surrogate(u); }
cmsInt32Number ref_tc_is_low_surrogate(cmsUInt32Number u) { return is_low_surrogate(u); }
cmsUInt32Number ref_tc_surrogate_to_utf32(cmsUInt32Number h, cmsUInt32Number l) { return surrogate_to_utf32(h, l); }

/* Reads n UTF-16 units from a read-only memory block. out (n slots, caller pre-filled) is NULL to skip. */
cmsInt32Number ref_tc_read_wchar(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number n,
                                 cmsInt32Number* out, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsBool ok;
    if (io == NULL) return -1;
    ok = _cmsReadWCharArray(io, n, (wchar_t*) out);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_tc_write_wchar(const cmsInt32Number* arr, cmsUInt32Number n, cmsUInt8Number* out,
                                  cmsUInt32Number outsize, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsBool ok;
    if (io == NULL) return -1;
    ok = _cmsWriteWCharArray(io, n, (const wchar_t*) arr);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

typedef struct { cmsUInt32Number* log; cmsUInt32Number nlog, maxlog, fail_at; } PTCargo;

/* log entries of 4 u32: index, size, tell, first u32 read/written */
static cmsBool pt_read_cb(struct _cms_typehandler_struct* self, cmsIOHANDLER* io, void* cargo,
                          cmsUInt32Number n, cmsUInt32Number SizeOfTag)
{
    PTCargo* c = (PTCargo*) cargo;
    cmsUInt32Number v = 0, t = io->Tell(io);
    cmsBool ok = _cmsReadUInt32Number(io, &v);
    (void) self;
    if (c->nlog < c->maxlog) {
        c->log[c->nlog*4+0] = n; c->log[c->nlog*4+1] = SizeOfTag; c->log[c->nlog*4+2] = t; c->log[c->nlog*4+3] = v;
        c->nlog++;
    }
    if (!ok) return FALSE;
    return n != c->fail_at;
}

cmsInt32Number ref_tc_read_postable(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number start,
                                    cmsUInt32Number count, cmsUInt32Number base, cmsUInt32Number fail_at,
                                    cmsUInt32Number* log, cmsUInt32Number maxlog, cmsUInt32Number* nlog,
                                    cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    PTCargo c; cmsBool ok;
    if (io == NULL) return -1;
    c.log = log; c.nlog = 0; c.maxlog = maxlog; c.fail_at = fail_at;
    io->Seek(io, start);
    ok = ReadPositionTable(NULL, io, count, base, &c, pt_read_cb);
    *nlog = c.nlog;
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

/* element i writes (i % 3) + 1 u32 words of value 0x100 + i */
static cmsBool pt_write_cb(struct _cms_typehandler_struct* self, cmsIOHANDLER* io, void* cargo,
                           cmsUInt32Number n, cmsUInt32Number SizeOfTag)
{
    PTCargo* c = (PTCargo*) cargo;
    cmsUInt32Number k;
    (void) self;
    if (c->nlog < c->maxlog) {
        c->log[c->nlog*4+0] = n; c->log[c->nlog*4+1] = SizeOfTag; c->log[c->nlog*4+2] = io->Tell(io); c->log[c->nlog*4+3] = 0;
        c->nlog++;
    }
    for (k = 0; k < (n % 3) + 1; k++)
        if (!_cmsWriteUInt32Number(io, 0x100 + n)) return FALSE;
    return n != c->fail_at;
}

cmsInt32Number ref_tc_write_postable(cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number start_words,
                                     cmsUInt32Number size_of_tag, cmsUInt32Number count, cmsUInt32Number base,
                                     cmsUInt32Number fail_at, cmsUInt32Number* log, cmsUInt32Number maxlog,
                                     cmsUInt32Number* nlog, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    PTCargo c; cmsBool ok; cmsUInt32Number i;
    if (io == NULL) return -1;
    c.log = log; c.nlog = 0; c.maxlog = maxlog; c.fail_at = fail_at;
    for (i = 0; i < start_words; i++) _cmsWriteUInt32Number(io, 0xdead0000 + i);
    ok = WritePositionTable(NULL, io, size_of_tag, count, base, &c, pt_write_cb);
    *nlog = c.nlog;
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

/* ---- types-mlu ---- */

static struct _cms_typehandler_struct mlu_self;

/* Reads an MLU with Type_MLU_Read, then re-serializes it with Type_MLU_Write into out.
 * Returns -1 (no io), 0 (read failed), 1 (ok). out_len = bytes written by the C writer; pos_after = Tell after read. */
cmsInt32Number ref_mlu_read_rewrite(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number size_of_tag,
                                    cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len,
                                    cmsUInt32Number* pos_after, cmsUInt32Number* n_items)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    void* p;
    *out_len = 0;
    if (io == NULL) return -1;
    p = Type_MLU_Read(&mlu_self, io, n_items, size_of_tag);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;
    {
        cmsIOHANDLER* w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
        cmsBool ok = Type_MLU_Write(&mlu_self, w, p, 1);
        *out_len = w->Tell(w);
        cmsCloseIOhandler(w);
        cmsMLUfree((cmsMLU*) p);
        return ok ? 1 : 2;
    }
}

/* Builds an MLU from n wide strings (lang/country 2 chars each, packed; strs concatenated with lens), writes it. */
cmsInt32Number ref_mlu_build_write(cmsUInt32Number n, const char* langs, const char* countries,
                                   const cmsInt32Number* wide, const cmsUInt32Number* lens,
                                   cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len,
                                   cmsInt32Number* dup_ok)
{
    cmsMLU* m = cmsMLUalloc(NULL, n);
    cmsUInt32Number i, k = 0;
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsMLU* d;
    for (i = 0; i < n; i++) {
        char l[3] = { langs[2*i], langs[2*i+1], 0 }, c[3] = { countries[2*i], countries[2*i+1], 0 };
        wchar_t* tmp = (wchar_t*) calloc(lens[i] + 1, sizeof(wchar_t));
        cmsUInt32Number j;
        for (j = 0; j < lens[i]; j++) tmp[j] = wide[k + j];
        k += lens[i];
        cmsMLUsetWide(m, l, c, tmp);
        free(tmp);
    }
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = Type_MLU_Write(&mlu_self, w, m, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    d = (cmsMLU*) Type_MLU_Dup(&mlu_self, m, 1);
    *dup_ok = d != NULL;
    if (d) cmsMLUfree(d);
    cmsMLUfree(m);
    return ok;
}

/* ---- types-named-color ----
 * kind 0 = colorantTableType ('clrt'), kind 1 = namedColor2Type ('ncl2').
 * The dump format (all integers big-endian, byte strings length-prefixed):
 *   u32 ColorantCount; u32 len, prefix bytes; u32 len, suffix bytes; u32 nColors;
 *   per color: u32 len, name bytes; 3 x u16 PCS; ColorantCount x u16 colorants.
 */
typedef struct { cmsUInt8Number* out; cmsUInt32Number cap, pos; int overflow; } NcDump;

static void nc_put(NcDump* d, const cmsUInt8Number* p, cmsUInt32Number n)
{
    if (d->overflow || n > d->cap - d->pos) { d->overflow = 1; return; }
    memcpy(d->out + d->pos, p, n);
    d->pos += n;
}
static void nc_u32(NcDump* d, cmsUInt32Number v)
{
    cmsUInt8Number b[4];
    b[0] = (cmsUInt8Number)(v >> 24); b[1] = (cmsUInt8Number)(v >> 16);
    b[2] = (cmsUInt8Number)(v >> 8);  b[3] = (cmsUInt8Number)v;
    nc_put(d, b, 4);
}
static void nc_u16(NcDump* d, cmsUInt16Number v)
{
    cmsUInt8Number b[2];
    b[0] = (cmsUInt8Number)(v >> 8); b[1] = (cmsUInt8Number)v;
    nc_put(d, b, 2);
}
static void nc_str(NcDump* d, const char* s)
{
    cmsUInt32Number n = (cmsUInt32Number) strlen(s);
    nc_u32(d, n);
    nc_put(d, (const cmsUInt8Number*) s, n);
}

static void nc_dump_list(NcDump* d, const cmsNAMEDCOLORLIST* l)
{
    cmsUInt32Number i, k;
    nc_u32(d, l->ColorantCount);
    nc_str(d, l->Prefix);
    nc_str(d, l->Suffix);
    nc_u32(d, l->nColors);
    for (i = 0; i < l->nColors; i++) {
        nc_str(d, l->List[i].Name);
        for (k = 0; k < 3; k++) nc_u16(d, l->List[i].PCS[k]);
        for (k = 0; k < l->ColorantCount; k++) nc_u16(d, l->List[i].DeviceColorant[k]);
    }
}

/* Reads with the C handler. Returns 1 if the handler gave a list, 0 if NULL, -1 if the io handler could not
 * be opened. *dump_len is the dump size, or 0xFFFFFFFF on overflow of dump. *pos_after is io->Tell. */
cmsInt32Number ref_nc_read(cmsUInt32Number kind, const cmsUInt8Number* buf, cmsUInt32Number size,
                           cmsUInt32Number size_of_tag, cmsUInt8Number* dump, cmsUInt32Number dumpcap,
                           cmsUInt32Number* dump_len, cmsUInt32Number* pos_after)
{
    struct _cms_typehandler_struct self;
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsNAMEDCOLORLIST* list;
    cmsUInt32Number n_items = 0;
    NcDump d;
    int ret;

    if (io == NULL) return -1;
    memset(&self, 0, sizeof(self));
    if (kind == 0)
        list = (cmsNAMEDCOLORLIST*) Type_ColorantTable_Read(&self, io, &n_items, size_of_tag);
    else
        list = (cmsNAMEDCOLORLIST*) Type_NamedColor_Read(&self, io, &n_items, size_of_tag);
    *pos_after = io->Tell(io);
    *dump_len = 0;
    ret = 0;
    if (list != NULL) {
        ret = 1;
        d.out = dump; d.cap = dumpcap; d.pos = 0; d.overflow = 0;
        nc_dump_list(&d, list);
        *dump_len = d.overflow ? 0xFFFFFFFFu : d.pos;
        cmsFreeNamedColorList(list);
    }
    cmsCloseIOhandler(io);
    return ret;
}

/* Builds a list with the public API from a description, then writes it with the C handler.
 * names: n slots of 256 bytes (NUL-terminated); pcs: n*3; colorant: n*16 (only cc used per color).
 * prefix/suffix: 256-byte NUL-terminated slots. Returns the write result, -1 if the list could not be built. */
cmsInt32Number ref_nc_write(cmsUInt32Number kind, cmsUInt32Number n, cmsUInt32Number cc,
                            const cmsUInt8Number* prefix, const cmsUInt8Number* suffix,
                            const cmsUInt8Number* names, const cmsUInt16Number* pcs,
                            const cmsUInt16Number* colorant,
                            cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* pos_after)
{
    struct _cms_typehandler_struct self;
    cmsIOHANDLER* io;
    cmsNAMEDCOLORLIST* list;
    cmsUInt32Number i, cc_eff = (kind == 0) ? 0 : cc;
    cmsBool ok = TRUE;

    list = cmsAllocNamedColorList(NULL, n, cc_eff, (const char*) prefix, (const char*) suffix);
    if (list == NULL) return -1;
    for (i = 0; i < n; i++) {
        cmsBool app = cmsAppendNamedColor(list, (const char*) (names + 256 * i), (cmsUInt16Number*) (pcs + 3 * i),
                                          kind == 0 ? NULL : (cmsUInt16Number*) (colorant + 16 * i));
        if (!app) { cmsFreeNamedColorList(list); return -1; }
    }

    io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    if (io == NULL) { cmsFreeNamedColorList(list); return -1; }
    memset(&self, 0, sizeof(self));
    if (kind == 0)
        ok = Type_ColorantTable_Write(&self, io, list, 1);
    else
        ok = Type_NamedColor_Write(&self, io, list, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    cmsFreeNamedColorList(list);
    return ok ? 1 : 0;
}

/* ---- types-text-desc ---- */

static struct _cms_typehandler_struct td_self;

static cmsBool td_write(int kind, cmsIOHANDLER* w, cmsMLU* m)
{
    return kind == 0 ? Type_Text_Write(&td_self, w, m, 1) : Type_Text_Description_Write(&td_self, w, m, 1);
}

/* kind 0 = text, 1 = textDescription. Reads with the C handler, dumps the MLU (wide strings for the
 * no-language and v2-unicode lookups, translation count) and re-serializes it.
 * Returns -1 (no io), 0 (read failed), 1 (ok, rewrite ok), 2 (ok, rewrite failed). */
cmsInt32Number ref_td_read(cmsInt32Number kind, const cmsUInt8Number* buf, cmsUInt32Number size,
                           cmsUInt32Number size_of_tag, cmsUInt8Number* out, cmsUInt32Number outsize,
                           cmsUInt32Number* out_len, cmsUInt32Number* pos_after, cmsUInt32Number* n_items,
                           cmsInt32Number* w0, cmsUInt32Number* w0_bytes, cmsInt32Number* w1,
                           cmsUInt32Number* w1_bytes, cmsUInt32Number wcap, cmsUInt32Number* ntrans)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    void* p;
    *out_len = 0; *n_items = 0;
    if (io == NULL) return -1;
    p = kind == 0 ? Type_Text_Read(&td_self, io, n_items, size_of_tag)
                  : Type_Text_Description_Read(&td_self, io, n_items, size_of_tag);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;
    {
        cmsMLU* m = (cmsMLU*) p;
        cmsIOHANDLER* w;
        cmsBool ok;
        *w0_bytes = cmsMLUgetWide(m, cmsNoLanguage, cmsNoCountry, (wchar_t*) w0, wcap * sizeof(wchar_t));
        *w1_bytes = cmsMLUgetWide(m, cmsV2Unicode, cmsV2Unicode, (wchar_t*) w1, wcap * sizeof(wchar_t));
        *ntrans = cmsMLUtranslationsCount(m);
        w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
        ok = td_write(kind, w, m);
        *out_len = w->Tell(w);
        cmsCloseIOhandler(w);
        cmsMLUfree(m);
        return ok ? 1 : 2;
    }
}

/* Builds an MLU: ascii entry (NULL = none) in no-language, optional wide entries for no-language and
 * v2-unicode; writes with the C handler. Returns write result. */
cmsInt32Number ref_td_build_write(cmsInt32Number kind, const char* ascii, const cmsInt32Number* wnone,
                                  cmsUInt32Number nnone, const cmsInt32Number* wuni, cmsUInt32Number nuni,
                                  cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    cmsMLU* m = cmsMLUalloc(NULL, 2);
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsUInt32Number j;
    if (ascii) cmsMLUsetASCII(m, cmsNoLanguage, cmsNoCountry, ascii);
    if (wnone) {
        wchar_t* t = (wchar_t*) calloc(nnone + 1, sizeof(wchar_t));
        for (j = 0; j < nnone; j++) t[j] = wnone[j];
        cmsMLUsetWide(m, cmsNoLanguage, cmsNoCountry, t);
        free(t);
    }
    if (wuni) {
        wchar_t* t = (wchar_t*) calloc(nuni + 1, sizeof(wchar_t));
        for (j = 0; j < nuni; j++) t[j] = wuni[j];
        cmsMLUsetWide(m, cmsV2Unicode, cmsV2Unicode, t);
        free(t);
    }
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = td_write(kind, w, m);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsMLUfree(m);
    return ok;
}

cmsInt32Number ref_td_decide(cmsInt32Number kind, double v)
{
    return (cmsInt32Number) (kind == 0 ? DecideTextType(v, NULL) : DecideTextDescType(v, NULL));
}

/* ---- types-mpe-curves ---- */

/* Reads a `cvst` element body at `start` (just after the 8-byte base) with Type_MPEcurve_Read. On success
 * rewrites it with Type_MPEcurve_Write into wout (written from offset 8), reports per-channel
 * Table16 (stride 4096, count in ntab[]) and float evaluations at xs (nchan <= 4). */
cmsInt32Number ref_mpec_stage(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number start,
                              cmsUInt8Number* wout, cmsUInt32Number woutsize, cmsUInt32Number* wlen,
                              cmsUInt32Number* pos, cmsUInt32Number* nchan, cmsUInt32Number* nitems,
                              cmsUInt16Number* tab, cmsUInt32Number* ntab,
                              const cmsFloat32Number* xs, cmsUInt32Number nx, cmsFloat32Number* ev)
{
    struct _cms_typehandler_struct h;
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsStage* s;
    cmsUInt32Number i, c;
    memset(&h, 0, sizeof(h));
    if (io == NULL) return -1;
    io->Seek(io, start);
    s = (cmsStage*) Type_MPEcurve_Read(&h, io, nitems, size);
    *pos = io->Tell(io);
    cmsCloseIOhandler(io);
    if (s == NULL) return 0;
    *nchan = cmsStageInputChannels(s);
    {
        _cmsStageToneCurvesData* d = (_cmsStageToneCurvesData*) cmsStageData(s);
        for (c = 0; c < *nchan && c < 4; c++) {
            cmsToneCurve* g = d->TheCurves[c];
            const cmsUInt16Number* t = cmsGetToneCurveEstimatedTable(g);
            ntab[c] = cmsGetToneCurveEstimatedTableEntries(g);
            for (i = 0; i < ntab[c] && i < 4096; i++) tab[c*4096+i] = t[i];
            for (i = 0; i < nx; i++) ev[c*nx+i] = cmsEvalToneCurveFloat(g, xs[i]);
        }
    }
    io = cmsOpenIOhandlerFromMem(NULL, wout, woutsize, "w");
    io->Seek(io, 8);
    {
        cmsBool ok = Type_MPEcurve_Write(&h, io, s, 1);
        *wlen = io->Tell(io);
        cmsCloseIOhandler(io);
        cmsStageFree(s);
        return ok ? 1 : 2;
    }
}

/* WriteSegmentedCurve on a parametric curve (type, params[10]) */
cmsInt32Number ref_mpec_write_param(cmsInt32Number type, const cmsFloat64Number* params,
                                    cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* wlen)
{
    cmsToneCurve* g = cmsBuildParametricToneCurve(NULL, type, params);
    cmsIOHANDLER* io;
    cmsBool ok;
    if (g == NULL) return -1;
    io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = WriteSegmentedCurve(io, g);
    *wlen = io->Tell(io);
    cmsCloseIOhandler(io);
    cmsFreeToneCurve(g);
    return ok;
}

/* ---- types-scalars-1 ----
 * Handlers are called with a zeroed cmsTagTypeHandler (ContextID NULL = default context). */

static void ts1_init(struct _cms_typehandler_struct* h) { memset(h, 0, sizeof(*h)); }

/* XYZ: out3 = X, Y, Z. Returns 1 when the C reader succeeded. */
cmsInt32Number ref_ts1_xyz_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                                cmsFloat64Number* out3, cmsUInt32Number* nitems, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    struct _cms_typehandler_struct self;
    cmsUInt32Number n = 0;
    void* p;
    if (io == NULL) return -1;
    ts1_init(&self);
    p = Type_XYZ_Read(&self, io, &n, sot);
    *nitems = n;
    *pos_after = io->Tell(io);
    if (p != NULL) {
        out3[0] = ((cmsCIEXYZ*) p)->X; out3[1] = ((cmsCIEXYZ*) p)->Y; out3[2] = ((cmsCIEXYZ*) p)->Z;
        Type_XYZ_Free(&self, p);
    }
    cmsCloseIOhandler(io);
    return p != NULL;
}

cmsInt32Number ref_ts1_xyz_write(const cmsFloat64Number* in3, cmsUInt8Number* out, cmsUInt32Number outsize,
                                 cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    struct _cms_typehandler_struct self;
    cmsCIEXYZ xyz;
    cmsBool ok;
    if (io == NULL) return -1;
    ts1_init(&self);
    xyz.X = in3[0]; xyz.Y = in3[1]; xyz.Z = in3[2];
    ok = Type_XYZ_Write(&self, io, &xyz, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_ts1_xyz_dup(const cmsFloat64Number* in3, cmsFloat64Number* out3)
{
    struct _cms_typehandler_struct self;
    cmsCIEXYZ xyz;
    void* p;
    ts1_init(&self);
    xyz.X = in3[0]; xyz.Y = in3[1]; xyz.Z = in3[2];
    p = Type_XYZ_Dup(&self, &xyz, 1);
    if (p == NULL) return 0;
    out3[0] = ((cmsCIEXYZ*) p)->X; out3[1] = ((cmsCIEXYZ*) p)->Y; out3[2] = ((cmsCIEXYZ*) p)->Z;
    Type_XYZ_Free(&self, p);
    return 1;
}

/* Chromaticity: out9 = Red.x, Red.y, Red.Y, Green.x, Green.y, Green.Y, Blue.x, Blue.y, Blue.Y. */
cmsInt32Number ref_ts1_chrm_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                                 cmsFloat64Number* out9, cmsUInt32Number* nitems, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    struct _cms_typehandler_struct self;
    cmsUInt32Number n = 0;
    cmsCIExyYTRIPLE* t;
    if (io == NULL) return -1;
    ts1_init(&self);
    t = (cmsCIExyYTRIPLE*) Type_Chromaticity_Read(&self, io, &n, sot);
    *nitems = n;
    *pos_after = io->Tell(io);
    if (t != NULL) {
        out9[0] = t->Red.x; out9[1] = t->Red.y; out9[2] = t->Red.Y;
        out9[3] = t->Green.x; out9[4] = t->Green.y; out9[5] = t->Green.Y;
        out9[6] = t->Blue.x; out9[7] = t->Blue.y; out9[8] = t->Blue.Y;
        Type_Chromaticity_Free(&self, t);
    }
    cmsCloseIOhandler(io);
    return t != NULL;
}

cmsInt32Number ref_ts1_chrm_write(const cmsFloat64Number* in9, cmsUInt8Number* out, cmsUInt32Number outsize,
                                  cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    struct _cms_typehandler_struct self;
    cmsCIExyYTRIPLE t;
    cmsBool ok;
    if (io == NULL) return -1;
    ts1_init(&self);
    t.Red.x = in9[0]; t.Red.y = in9[1]; t.Red.Y = in9[2];
    t.Green.x = in9[3]; t.Green.y = in9[4]; t.Green.Y = in9[5];
    t.Blue.x = in9[6]; t.Blue.y = in9[7]; t.Blue.Y = in9[8];
    ok = Type_Chromaticity_Write(&self, io, &t, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_ts1_chrm_dup(const cmsFloat64Number* in9, cmsFloat64Number* out9)
{
    struct _cms_typehandler_struct self;
    cmsCIExyYTRIPLE t;
    cmsCIExyYTRIPLE* p;
    ts1_init(&self);
    t.Red.x = in9[0]; t.Red.y = in9[1]; t.Red.Y = in9[2];
    t.Green.x = in9[3]; t.Green.y = in9[4]; t.Green.Y = in9[5];
    t.Blue.x = in9[6]; t.Blue.y = in9[7]; t.Blue.Y = in9[8];
    p = (cmsCIExyYTRIPLE*) Type_Chromaticity_Dup(&self, &t, 1);
    if (p == NULL) return 0;
    out9[0] = p->Red.x; out9[1] = p->Red.y; out9[2] = p->Red.Y;
    out9[3] = p->Green.x; out9[4] = p->Green.y; out9[5] = p->Green.Y;
    out9[6] = p->Blue.x; out9[7] = p->Blue.y; out9[8] = p->Blue.Y;
    Type_Chromaticity_Free(&self, p);
    return 1;
}

/* Colorant order: out16 holds the 16-byte buffer (0xFF filled). */
cmsInt32Number ref_ts1_clro_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                                 cmsUInt8Number* out16, cmsUInt32Number* nitems, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    struct _cms_typehandler_struct self;
    cmsUInt32Number n = 0;
    cmsUInt8Number* p;
    if (io == NULL) return -1;
    ts1_init(&self);
    p = (cmsUInt8Number*) Type_ColorantOrderType_Read(&self, io, &n, sot);
    *nitems = n;
    *pos_after = io->Tell(io);
    if (p != NULL) {
        memcpy(out16, p, cmsMAXCHANNELS);
        Type_ColorantOrderType_Free(&self, p);
    }
    cmsCloseIOhandler(io);
    return p != NULL;
}

cmsInt32Number ref_ts1_clro_write(const cmsUInt8Number* in16, cmsUInt8Number* out, cmsUInt32Number outsize,
                                  cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    struct _cms_typehandler_struct self;
    cmsBool ok;
    if (io == NULL) return -1;
    ts1_init(&self);
    ok = Type_ColorantOrderType_Write(&self, io, (void*) in16, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_ts1_clro_dup(const cmsUInt8Number* in16, cmsUInt8Number* out16)
{
    struct _cms_typehandler_struct self;
    cmsUInt8Number* p;
    ts1_init(&self);
    p = (cmsUInt8Number*) Type_ColorantOrderType_Dup(&self, in16, 1);
    if (p == NULL) return 0;
    memcpy(out16, p, cmsMAXCHANNELS);
    Type_ColorantOrderType_Free(&self, p);
    return 1;
}

/* uInt8 / uInt32 / uInt64 arrays. The read output buffer must hold at least size/item items. */
#define TS1_ARRAY(NAME, T, FN)                                                                          \
cmsInt32Number ref_ts1_##NAME##_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot, \
                                     T* out, cmsUInt32Number outcap, cmsUInt32Number* nitems,          \
                                     cmsUInt32Number* pos_after)                                       \
{                                                                                                       \
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");                           \
    struct _cms_typehandler_struct self;                                                                \
    cmsUInt32Number n = 0, k;                                                                           \
    T* p;                                                                                               \
    if (io == NULL) return -1;                                                                          \
    ts1_init(&self);                                                                                    \
    p = (T*) Type_##FN##_Read(&self, io, &n, sot);                                                      \
    *nitems = n;                                                                                        \
    *pos_after = io->Tell(io);                                                                          \
    if (p != NULL) {                                                                                    \
        for (k = 0; k < n && k < outcap; k++) out[k] = p[k];                                            \
        Type_##FN##_Free(&self, p);                                                                     \
    }                                                                                                   \
    cmsCloseIOhandler(io);                                                                              \
    return p != NULL;                                                                                   \
}                                                                                                       \
cmsInt32Number ref_ts1_##NAME##_write(const T* in, cmsUInt32Number n, cmsUInt8Number* out,             \
                                      cmsUInt32Number outsize, cmsUInt32Number* pos_after)              \
{                                                                                                       \
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");                                \
    struct _cms_typehandler_struct self;                                                                \
    cmsBool ok;                                                                                         \
    if (io == NULL) return -1;                                                                          \
    ts1_init(&self);                                                                                    \
    ok = Type_##FN##_Write(&self, io, (void*) in, n);                                                   \
    *pos_after = io->Tell(io);                                                                          \
    cmsCloseIOhandler(io);                                                                              \
    return ok;                                                                                          \
}                                                                                                       \
cmsInt32Number ref_ts1_##NAME##_dup(const T* in, cmsUInt32Number n, T* out)                             \
{                                                                                                       \
    struct _cms_typehandler_struct self;                                                                \
    T* p;                                                                                               \
    ts1_init(&self);                                                                                    \
    p = (T*) Type_##FN##_Dup(&self, in, n);                                                             \
    if (p == NULL) return 0;                                                                            \
    memcpy(out, p, n * sizeof(T));                                                                      \
    Type_##FN##_Free(&self, p);                                                                         \
    return 1;                                                                                           \
}

TS1_ARRAY(u8, cmsUInt8Number, UInt8)
TS1_ARRAY(u32, cmsUInt32Number, UInt32)
TS1_ARRAY(u64, cmsUInt64Number, UInt64)

/* ---- types-scalars-2 ---- */

static struct _cms_typehandler_struct sc2_self;

/* Read wrappers: return -1 (no io), 0 (read failed), 1 (ok). pos_after = Tell after the read. */

cmsInt32Number ref_s2_s15_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                               cmsFloat64Number* out, cmsUInt32Number cap, cmsUInt32Number* n_items,
                               cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsFloat64Number* p;
    cmsUInt32Number i;
    if (io == NULL) return -1;
    p = (cmsFloat64Number*) Type_S15Fixed16_Read(&sc2_self, io, n_items, sot);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;
    for (i = 0; i < *n_items && i < cap; i++) out[i] = p[i];
    Type_S15Fixed16_Free(&sc2_self, p);
    return 1;
}

cmsInt32Number ref_s2_u16f16_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                                  cmsFloat64Number* out, cmsUInt32Number cap, cmsUInt32Number* n_items,
                                  cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsFloat64Number* p;
    cmsUInt32Number i;
    if (io == NULL) return -1;
    p = (cmsFloat64Number*) Type_U16Fixed16_Read(&sc2_self, io, n_items, sot);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;
    for (i = 0; i < *n_items && i < cap; i++) out[i] = p[i];
    Type_U16Fixed16_Free(&sc2_self, p);
    return 1;
}

cmsInt32Number ref_s2_sig_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                               cmsUInt32Number* out, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n = 0;
    void* p;
    if (io == NULL) return -1;
    p = Type_Signature_Read(&sc2_self, io, &n, sot);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;
    *out = *(cmsUInt32Number*) p;
    Type_Signature_Free(&sc2_self, p);
    return 1;
}

cmsInt32Number ref_s2_data_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                                cmsUInt32Number* flag, cmsUInt8Number* out, cmsUInt32Number cap,
                                cmsUInt32Number* len, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n = 0, i;
    cmsICCData* d;
    if (io == NULL) return -1;
    d = (cmsICCData*) Type_Data_Read(&sc2_self, io, &n, sot);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (d == NULL) return 0;
    *flag = d->flag;
    *len = d->len;
    for (i = 0; i < d->len && i < cap; i++) out[i] = d->data[i];
    Type_Data_Free(&sc2_self, d);
    return 1;
}

cmsInt32Number ref_s2_dt_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                              cmsUInt32Number* f, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n = 0;
    struct tm* t;
    if (io == NULL) return -1;
    t = (struct tm*) Type_DateTime_Read(&sc2_self, io, &n, sot);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (t == NULL) return 0;
    f[0] = (cmsUInt32Number) (t->tm_year + 1900);
    f[1] = (cmsUInt32Number) (t->tm_mon + 1);
    f[2] = (cmsUInt32Number) t->tm_mday;
    f[3] = (cmsUInt32Number) t->tm_hour;
    f[4] = (cmsUInt32Number) t->tm_min;
    f[5] = (cmsUInt32Number) t->tm_sec;
    Type_DateTime_Free(&sc2_self, t);
    return 1;
}

cmsInt32Number ref_s2_mc_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                              cmsUInt32Number* u, cmsFloat64Number* d, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n = 0;
    cmsICCMeasurementConditions* m;
    if (io == NULL) return -1;
    m = (cmsICCMeasurementConditions*) Type_Measurement_Read(&sc2_self, io, &n, sot);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (m == NULL) return 0;
    u[0] = m->Observer; u[1] = m->Geometry; u[2] = m->IlluminantType;
    d[0] = m->Backing.X; d[1] = m->Backing.Y; d[2] = m->Backing.Z; d[3] = m->Flare;
    Type_Measurement_Free(&sc2_self, m);
    return 1;
}

/* Write wrappers: return the C result (cmsBool), pos_after = Tell after the write. out is outsize bytes. */

cmsInt32Number ref_s2_s15_write(const cmsFloat64Number* in, cmsUInt32Number n, cmsUInt8Number* out,
                                cmsUInt32Number outsize, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsBool ok;
    if (io == NULL) return -1;
    ok = Type_S15Fixed16_Write(&sc2_self, io, (void*) in, n);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_s2_u16f16_write(const cmsFloat64Number* in, cmsUInt32Number n, cmsUInt8Number* out,
                                   cmsUInt32Number outsize, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsBool ok;
    if (io == NULL) return -1;
    ok = Type_U16Fixed16_Write(&sc2_self, io, (void*) in, n);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_s2_sig_write(cmsUInt32Number v, cmsUInt8Number* out, cmsUInt32Number outsize,
                                cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsBool ok;
    cmsUInt32Number x = v;
    if (io == NULL) return -1;
    ok = Type_Signature_Write(&sc2_self, io, &x, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_s2_data_write(cmsUInt32Number flag, const cmsUInt8Number* data, cmsUInt32Number len,
                                 cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsICCData* d;
    cmsBool ok;
    if (io == NULL) return -1;
    d = (cmsICCData*) malloc(sizeof(cmsICCData) + len);
    d->len = len;
    d->flag = flag;
    if (len) memcpy(d->data, data, len);
    ok = Type_Data_Write(&sc2_self, io, d, 1);
    free(d);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_s2_dt_write(const cmsUInt32Number* f, cmsUInt8Number* out, cmsUInt32Number outsize,
                               cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    struct tm t;
    cmsBool ok;
    if (io == NULL) return -1;
    memset(&t, 0, sizeof(t));
    t.tm_year = (int) f[0] - 1900;
    t.tm_mon = (int) f[1] - 1;
    t.tm_mday = (int) f[2];
    t.tm_hour = (int) f[3];
    t.tm_min = (int) f[4];
    t.tm_sec = (int) f[5];
    ok = Type_DateTime_Write(&sc2_self, io, &t, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_s2_mc_write(const cmsUInt32Number* u, const cmsFloat64Number* d, cmsUInt8Number* out,
                               cmsUInt32Number outsize, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsICCMeasurementConditions m;
    cmsBool ok;
    if (io == NULL) return -1;
    memset(&m, 0, sizeof(m));
    m.Observer = u[0]; m.Geometry = u[1]; m.IlluminantType = u[2];
    m.Backing.X = d[0]; m.Backing.Y = d[1]; m.Backing.Z = d[2]; m.Flare = d[3];
    ok = Type_Measurement_Write(&sc2_self, io, &m, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

/* Dup wrappers: return 0 when C returns NULL. Copies the result into out. */

cmsInt32Number ref_s2_dup_f64(cmsInt32Number which, const cmsFloat64Number* in, cmsUInt32Number n,
                              cmsFloat64Number* out)
{
    void* p = which == 0 ? Type_S15Fixed16_Dup(&sc2_self, in, n) : Type_U16Fixed16_Dup(&sc2_self, in, n);
    cmsUInt32Number i;
    if (p == NULL) return 0;
    for (i = 0; i < n; i++) out[i] = ((cmsFloat64Number*) p)[i];
    if (which == 0) Type_S15Fixed16_Free(&sc2_self, p); else Type_U16Fixed16_Free(&sc2_self, p);
    return 1;
}

cmsInt32Number ref_s2_dup_sig(cmsUInt32Number v, cmsUInt32Number n, cmsUInt32Number* out)
{
    cmsUInt32Number x = v;
    void* p = Type_Signature_Dup(&sc2_self, &x, n);
    if (p == NULL) return 0;
    *out = *(cmsUInt32Number*) p;
    Type_Signature_Free(&sc2_self, p);
    return 1;
}

cmsInt32Number ref_s2_dup_data(cmsUInt32Number flag, const cmsUInt8Number* data, cmsUInt32Number len,
                               cmsUInt32Number* out_flag, cmsUInt8Number* out, cmsUInt32Number cap,
                               cmsUInt32Number* out_len)
{
    cmsICCData* d = (cmsICCData*) malloc(sizeof(cmsICCData) + len);
    cmsICCData* p;
    cmsUInt32Number i;
    d->len = len;
    d->flag = flag;
    if (len) memcpy(d->data, data, len);
    p = (cmsICCData*) Type_Data_Dup(&sc2_self, d, 1);
    free(d);
    if (p == NULL) return 0;
    *out_flag = p->flag;
    *out_len = p->len;
    for (i = 0; i < p->len && i < cap; i++) out[i] = p->data[i];
    Type_Data_Free(&sc2_self, p);
    return 1;
}

cmsInt32Number ref_s2_dup_dt(const cmsUInt32Number* f, cmsUInt32Number* out)
{
    struct tm t;
    struct tm* p;
    memset(&t, 0, sizeof(t));
    t.tm_year = (int) f[0] - 1900;
    t.tm_mon = (int) f[1] - 1;
    t.tm_mday = (int) f[2];
    t.tm_hour = (int) f[3];
    t.tm_min = (int) f[4];
    t.tm_sec = (int) f[5];
    p = (struct tm*) Type_DateTime_Dup(&sc2_self, &t, 1);
    if (p == NULL) return 0;
    out[0] = (cmsUInt32Number) (p->tm_year + 1900);
    out[1] = (cmsUInt32Number) (p->tm_mon + 1);
    out[2] = (cmsUInt32Number) p->tm_mday;
    out[3] = (cmsUInt32Number) p->tm_hour;
    out[4] = (cmsUInt32Number) p->tm_min;
    out[5] = (cmsUInt32Number) p->tm_sec;
    Type_DateTime_Free(&sc2_self, p);
    return 1;
}

cmsInt32Number ref_s2_dup_mc(const cmsUInt32Number* u, const cmsFloat64Number* d, cmsUInt32Number* uo,
                             cmsFloat64Number* dout)
{
    cmsICCMeasurementConditions m;
    cmsICCMeasurementConditions* p;
    memset(&m, 0, sizeof(m));
    m.Observer = u[0]; m.Geometry = u[1]; m.IlluminantType = u[2];
    m.Backing.X = d[0]; m.Backing.Y = d[1]; m.Backing.Z = d[2]; m.Flare = d[3];
    p = (cmsICCMeasurementConditions*) Type_Measurement_Dup(&sc2_self, &m, 1);
    if (p == NULL) return 0;
    uo[0] = p->Observer; uo[1] = p->Geometry; uo[2] = p->IlluminantType;
    dout[0] = p->Backing.X; dout[1] = p->Backing.Y; dout[2] = p->Backing.Z; dout[3] = p->Flare;
    Type_Measurement_Free(&sc2_self, p);
    return 1;
}

/* ---- types-curves ---- */
/* Handler self pointer for the curve readers/writers: zero-initialised, so ContextID is NULL (default context). */
static cmsTagTypeHandler ref_tcv_self;

/* Reads `curv` (para == 0) or `para` (para != 0) from a memory block. Returns the curve (caller frees it with
   cmsFreeToneCurve) or NULL. *ok is 1 on success, 0 on failure, -1 if the io could not be opened. */
void* ref_curve_read(const cmsUInt8Number* buf, cmsUInt32Number size, int para, cmsUInt32Number* pos_after,
                     cmsUInt32Number* nitems, cmsInt32Number* ok)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n = 0;
    void* p;
    if (io == NULL) { *ok = -1; *pos_after = 0; *nitems = 0; return NULL; }
    p = para ? Type_ParametricCurve_Read(&ref_tcv_self, io, &n, size)
             : Type_Curve_Read(&ref_tcv_self, io, &n, size);
    *pos_after = io->Tell(io);
    *nitems = n;
    *ok = (p != NULL);
    cmsCloseIOhandler(io);
    return p;
}

/* Writes a curve (para == 0: Type_Curve_Write, para != 0: Type_ParametricCurve_Write) into a memory block. */
cmsInt32Number ref_curve_write(const void* curve, int para, cmsUInt8Number* out, cmsUInt32Number outsize,
                               cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsBool ok;
    if (io == NULL) return -1;
    ok = para ? Type_ParametricCurve_Write(&ref_tcv_self, io, (void*) curve, 1)
              : Type_Curve_Write(&ref_tcv_self, io, (void*) curve, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

cmsUInt32Number ref_decide_curve_type(cmsFloat64Number ver, const void* curve)
{
    return DecideCurveType(ver, curve);
}

/* ---- types-ps-misc ---- */

static struct _cms_typehandler_struct psm_self;

/* kind: 0 UcrBg, 1 CrdInfo, 2 Screening, 3 ViewingConditions. */
static void* psm_read(cmsUInt32Number kind, cmsIOHANDLER* io, cmsUInt32Number* n_items, cmsUInt32Number size_of_tag)
{
    switch (kind) {
    case 0:  return Type_UcrBg_Read(&psm_self, io, n_items, size_of_tag);
    case 1:  return Type_CrdInfo_Read(&psm_self, io, n_items, size_of_tag);
    case 2:  return Type_Screening_Read(&psm_self, io, n_items, size_of_tag);
    default: return Type_ViewingConditions_Read(&psm_self, io, n_items, size_of_tag);
    }
}

static cmsBool psm_write(cmsUInt32Number kind, cmsIOHANDLER* io, void* p)
{
    switch (kind) {
    case 0:  return Type_UcrBg_Write(&psm_self, io, p, 1);
    case 1:  return Type_CrdInfo_Write(&psm_self, io, p, 1);
    case 2:  return Type_Screening_Write(&psm_self, io, p, 1);
    default: return Type_ViewingConditions_Write(&psm_self, io, p, 1);
    }
}

static void* psm_dup(cmsUInt32Number kind, const void* p)
{
    switch (kind) {
    case 0:  return Type_UcrBg_Dup(&psm_self, p, 1);
    case 1:  return Type_CrdInfo_Dup(&psm_self, p, 1);
    case 2:  return Type_Screening_Dup(&psm_self, p, 1);
    default: return Type_ViewingConditions_Dup(&psm_self, p, 1);
    }
}

static void psm_free(cmsUInt32Number kind, void* p)
{
    switch (kind) {
    case 0:  Type_UcrBg_Free(&psm_self, p); break;
    case 1:  Type_CrdInfo_Free(&psm_self, p); break;
    case 2:  Type_Screening_Free(&psm_self, p); break;
    default: Type_ViewingConditions_Free(&psm_self, p); break;
    }
}

/* Reads a tag of the given kind with the C handler and re-serializes it with the C writer into out.
 * Returns -1 (no io), 0 (read failed), 1 (ok), 2 (write failed). out_len = bytes written; pos_after = Tell after the read. */
cmsInt32Number ref_psm_read_rewrite(cmsUInt32Number kind, const cmsUInt8Number* buf, cmsUInt32Number size,
                                    cmsUInt32Number size_of_tag, cmsUInt8Number* out, cmsUInt32Number outsize,
                                    cmsUInt32Number* out_len, cmsUInt32Number* pos_after, cmsUInt32Number* n_items)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    void* p;
    cmsBool ok;
    cmsIOHANDLER* w;
    *out_len = 0;
    if (io == NULL) return -1;
    p = psm_read(kind, io, n_items, size_of_tag);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = psm_write(kind, w, p);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    psm_free(kind, p);
    return ok ? 1 : 2;
}

/* Reads a tag, duplicates it with the C Dup, and writes the duplicate into out.
 * Returns -1 (no io), 0 (read failed), 3 (dup failed), 1 (ok), 2 (write failed). */
cmsInt32Number ref_psm_dup_write(cmsUInt32Number kind, const cmsUInt8Number* buf, cmsUInt32Number size,
                                 cmsUInt32Number size_of_tag, cmsUInt8Number* out, cmsUInt32Number outsize,
                                 cmsUInt32Number* out_len)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n_items = 0;
    void* p;
    void* d;
    cmsBool ok;
    cmsIOHANDLER* w;
    *out_len = 0;
    if (io == NULL) return -1;
    p = psm_read(kind, io, &n_items, size_of_tag);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;
    d = psm_dup(kind, p);
    if (d == NULL) { psm_free(kind, p); return 3; }
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = psm_write(kind, w, d);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    psm_free(kind, d);
    psm_free(kind, p);
    return ok ? 1 : 2;
}

/* UcrBg from raw curve data (nu, nb >= 1 and <= 32760). text is NUL-terminated; has_desc 0 leaves the MLU empty.
 * Returns 1 (ok), 2 (write failed). */
cmsInt32Number ref_psm_ucrbg_build_write(cmsUInt32Number nu, const cmsUInt16Number* ucr, cmsUInt32Number nb,
                                         const cmsUInt16Number* bg, const char* text, cmsUInt32Number has_desc,
                                         cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    cmsUcrBg n;
    cmsIOHANDLER* w;
    cmsBool ok;
    n.Ucr = cmsBuildTabulatedToneCurve16(NULL, nu, ucr);
    n.Bg = cmsBuildTabulatedToneCurve16(NULL, nb, bg);
    n.Desc = cmsMLUalloc(NULL, 1);
    if (has_desc) cmsMLUsetASCII(n.Desc, cmsNoLanguage, cmsNoCountry, text);
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = Type_UcrBg_Write(&psm_self, w, &n, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsFreeToneCurve(n.Ucr);
    cmsFreeToneCurve(n.Bg);
    cmsMLUfree(n.Desc);
    return ok ? 1 : 2;
}

/* CrdInfo from five NUL-terminated strings of 64 bytes each (section i present when bit i of mask is set).
 * Returns 1 (ok), 2 (write failed). */
cmsInt32Number ref_psm_crdinfo_build_write(const char* strs, cmsUInt32Number mask, cmsUInt8Number* out,
                                           cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    static const char* secs[5] = { "nm", "#0", "#1", "#2", "#3" };
    cmsMLU* m = cmsMLUalloc(NULL, 5);
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsUInt32Number i;
    for (i = 0; i < 5; i++)
        if (mask & (1u << i)) cmsMLUsetASCII(m, "PS", secs[i], strs + 64 * i);
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = Type_CrdInfo_Write(&psm_self, w, m, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsMLUfree(m);
    return ok ? 1 : 2;
}

/* Screening from raw channel arrays (n <= 16). Returns 1 (ok), 2 (write failed). */
cmsInt32Number ref_psm_screening_build_write(cmsUInt32Number flag, cmsUInt32Number n, const cmsFloat64Number* freq,
                                             const cmsFloat64Number* angle, const cmsUInt32Number* spot,
                                             cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    cmsScreening sc;
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsUInt32Number i;
    memset(&sc, 0, sizeof(sc));
    sc.Flag = flag;
    sc.nChannels = n;
    for (i = 0; i < n; i++) {
        sc.Channels[i].Frequency = freq[i];
        sc.Channels[i].ScreenAngle = angle[i];
        sc.Channels[i].SpotShape = spot[i];
    }
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = Type_Screening_Write(&psm_self, w, &sc, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    return ok ? 1 : 2;
}

/* ViewingConditions from 6 XYZ doubles and the illuminant type. Returns 1 (ok), 2 (write failed). */
cmsInt32Number ref_psm_viewing_build_write(const cmsFloat64Number* xyz, cmsUInt32Number illum, cmsUInt8Number* out,
                                           cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    cmsICCViewingConditions vc;
    cmsIOHANDLER* w;
    cmsBool ok;
    vc.IlluminantXYZ.X = xyz[0]; vc.IlluminantXYZ.Y = xyz[1]; vc.IlluminantXYZ.Z = xyz[2];
    vc.SurroundXYZ.X = xyz[3]; vc.SurroundXYZ.Y = xyz[4]; vc.SurroundXYZ.Z = xyz[5];
    vc.IlluminantType = illum;
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = Type_ViewingConditions_Write(&psm_self, w, &vc, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    return ok ? 1 : 2;
}

/* ---- types-mpe-matrix-clut ----
 * Element handlers of the MPE dispatcher. The stage they return is inspected through the internal structs. */
static struct _cms_typehandler_struct mpemc_self;

/* Reads a matf element with Type_MPEmatrix_Read. Returns -1 (no io), 0 (read failed), 1 (ok).
 * On success: *rows = OutputChannels, *cols = InputChannels, *has_off = Offset != NULL,
 * vals = nElems coefficients (row-major) followed by Rows offsets (vals must hold vcap entries).
 * *pos_after = Tell after the read. */
cmsInt32Number ref_mpem_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number size_of_tag,
                             cmsFloat64Number* vals, cmsUInt32Number vcap, cmsUInt32Number* rows,
                             cmsUInt32Number* cols, cmsUInt32Number* has_off, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n_items = 0, i, n;
    cmsStage* mpe;
    _cmsStageMatrixData* d;
    void* p;

    if (io == NULL) return -1;
    p = Type_MPEmatrix_Read(&mpemc_self, io, &n_items, size_of_tag);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;

    mpe = (cmsStage*) p;
    d = (_cmsStageMatrixData*) mpe->Data;
    *rows = mpe->OutputChannels;
    *cols = mpe->InputChannels;
    *has_off = d->Offset != NULL;
    n = mpe->InputChannels * mpe->OutputChannels;
    for (i = 0; i < n && i < vcap; i++) vals[i] = d->Double[i];
    for (i = 0; i < mpe->OutputChannels && n + i < vcap; i++)
        vals[n + i] = d->Offset != NULL ? d->Offset[i] : 0.0;
    cmsStageFree(mpe);
    return 1;
}

/* Builds a matrix with the public API (offsets NULL means no offsets) and writes it with Type_MPEmatrix_Write.
 * Returns the write result, or -1 when the stage cannot be built. *out_len = bytes written. */
cmsInt32Number ref_mpem_write(const cmsFloat64Number* m, cmsUInt32Number rows, cmsUInt32Number cols,
                              const cmsFloat64Number* off, cmsUInt8Number* buf, cmsUInt32Number bufsize,
                              cmsUInt32Number* out_len)
{
    cmsStage* mpe = cmsStageAllocMatrix(NULL, rows, cols, m, off);
    cmsIOHANDLER* w;
    cmsBool ok;

    *out_len = 0;
    if (mpe == NULL) return -1;
    w = cmsOpenIOhandlerFromMem(NULL, buf, bufsize, "w");
    ok = Type_MPEmatrix_Write(&mpemc_self, w, mpe, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsStageFree(mpe);
    return ok;
}

/* Reads a clut element with Type_MPEclut_Read. Returns -1 (no io), 0 (read failed), 1 (ok).
 * On success: *in, *out = channels, dims[0..in] = Params->nSamples, *n_entries = nEntries,
 * vals = nEntries float values (vals must hold vcap entries). *pos_after = Tell. */
cmsInt32Number ref_mpec_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number size_of_tag,
                             cmsUInt32Number* dims, cmsFloat32Number* vals, cmsUInt32Number vcap,
                             cmsUInt32Number* in, cmsUInt32Number* out, cmsUInt32Number* n_entries,
                             cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n_items = 0, i;
    cmsStage* mpe;
    _cmsStageCLutData* c;
    void* p;

    if (io == NULL) return -1;
    p = Type_MPEclut_Read(&mpemc_self, io, &n_items, size_of_tag);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;

    mpe = (cmsStage*) p;
    c = (_cmsStageCLutData*) mpe->Data;
    *in = mpe->InputChannels;
    *out = mpe->OutputChannels;
    *n_entries = c->nEntries;
    for (i = 0; i < mpe->InputChannels; i++) dims[i] = c->Params->nSamples[i];
    for (i = 0; i < c->nEntries && i < vcap; i++) vals[i] = c->Tab.TFloat[i];
    cmsStageFree(mpe);
    return 1;
}

/* Builds a float CLUT with cmsStageAllocCLutFloatGranular and writes it with Type_MPEclut_Write.
 * Returns the write result, or -1 when the stage cannot be built. *out_len = bytes written. */
cmsInt32Number ref_mpec_write(const cmsUInt32Number* dims, cmsUInt32Number in, cmsUInt32Number out,
                              const cmsFloat32Number* table, cmsUInt8Number* buf, cmsUInt32Number bufsize,
                              cmsUInt32Number* out_len)
{
    cmsStage* mpe = cmsStageAllocCLutFloatGranular(NULL, dims, in, out, table);
    cmsIOHANDLER* w;
    cmsBool ok;

    *out_len = 0;
    if (mpe == NULL) return -1;
    w = cmsOpenIOhandlerFromMem(NULL, buf, bufsize, "w");
    ok = Type_MPEclut_Write(&mpemc_self, w, mpe, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsStageFree(mpe);
    return ok;
}

/* ---- types-cicp-mhc2 ----
 * MHC2 handlers are entered the way the tag reader/writer enters them: after the 8-byte _cmsTagBase. The
 * flat double layout shared with Rust is [min, peak, matrix 3x4 row-major, red[CAP], green[CAP], blue[CAP]]. */

#define CM_MHC2_CAP 4096

static void cm_init(struct _cms_typehandler_struct* h) { memset(h, 0, sizeof(*h)); }

/* cicp read: 1 on success (out4 = the four bytes), 0 on failure, -1 if the handle cannot be opened. */
cmsInt32Number ref_cm_cicp_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                                cmsUInt8Number* out4, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    struct _cms_typehandler_struct self;
    cmsUInt32Number n = 0;
    cmsVideoSignalType* c;
    if (io == NULL) return -1;
    cm_init(&self);
    *pos_after = 0;
    c = (cmsVideoSignalType*) Type_VideoSignal_Read(&self, io, &n, sot);
    *pos_after = io->Tell(io);
    if (c == NULL) { cmsCloseIOhandler(io); return 0; }
    out4[0] = c->ColourPrimaries; out4[1] = c->TransferCharacteristics;
    out4[2] = c->MatrixCoefficients; out4[3] = c->VideoFullRangeFlag;
    Type_VideoSignal_Free(&self, c);
    cmsCloseIOhandler(io);
    return (cmsInt32Number) n;
}

/* cicp write: 1 on success. */
cmsInt32Number ref_cm_cicp_write(const cmsUInt8Number* in4, cmsUInt8Number* out, cmsUInt32Number outsize,
                                 cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    struct _cms_typehandler_struct self;
    cmsVideoSignalType c;
    cmsBool ok;
    if (io == NULL) return -1;
    cm_init(&self);
    c.ColourPrimaries = in4[0]; c.TransferCharacteristics = in4[1];
    c.MatrixCoefficients = in4[2]; c.VideoFullRangeFlag = in4[3];
    ok = Type_VideoSignal_Write(&self, io, &c, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

/* cicp dup: 1 on success. */
cmsInt32Number ref_cm_cicp_dup(const cmsUInt8Number* in4, cmsUInt8Number* out4)
{
    struct _cms_typehandler_struct self;
    cmsVideoSignalType c, *p;
    cm_init(&self);
    c.ColourPrimaries = in4[0]; c.TransferCharacteristics = in4[1];
    c.MatrixCoefficients = in4[2]; c.VideoFullRangeFlag = in4[3];
    p = (cmsVideoSignalType*) Type_VideoSignal_Dup(&self, &c, 1);
    if (p == NULL) return 0;
    out4[0] = p->ColourPrimaries; out4[1] = p->TransferCharacteristics;
    out4[2] = p->MatrixCoefficients; out4[3] = p->VideoFullRangeFlag;
    Type_VideoSignal_Free(&self, p);
    return 1;
}

/* MHC2 read: buf holds the whole tag including its 8-byte base. The reader seeks to 8 and calls the handler.
 * Returns 1 on success; then *n_out is CurveEntries and d_out holds the flat layout above (curve values only
 * up to CurveEntries are written, the rest stay as the caller set them). */
cmsInt32Number ref_cm_mhc2_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number* n_out,
                                cmsFloat64Number* d_out, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    struct _cms_typehandler_struct self;
    cmsUInt32Number n = 0, i, j, k;
    cmsMHC2Type* m;
    if (io == NULL) return -1;
    *pos_after = 0;
    if (!io->Seek(io, 8)) { cmsCloseIOhandler(io); return 0; }
    cm_init(&self);
    m = (cmsMHC2Type*) Type_MHC2_Read(&self, io, &n, 0);
    *pos_after = io->Tell(io);
    if (m == NULL) { cmsCloseIOhandler(io); return 0; }
    *n_out = m->CurveEntries;
    d_out[0] = m->MinLuminance; d_out[1] = m->PeakLuminance;
    for (i = 0; i < 3; i++)
        for (j = 0; j < 4; j++)
            d_out[2 + i * 4 + j] = m->XYZ2XYZmatrix[i][j];
    for (k = 0; k < m->CurveEntries; k++) {
        d_out[14 + k] = m->RedCurve[k];
        d_out[14 + CM_MHC2_CAP + k] = m->GreenCurve[k];
        d_out[14 + 2 * CM_MHC2_CAP + k] = m->BlueCurve[k];
    }
    Type_MHC2_Free(&self, m);
    cmsCloseIOhandler(io);
    return 1;
}

/* MHC2 write: writes the 8-byte base, then Type_MHC2_Write, as cmsWriteTag does. 1 on success. */
cmsInt32Number ref_cm_mhc2_write(cmsUInt32Number n, const cmsFloat64Number* d_in, cmsUInt8Number* out,
                                 cmsUInt32Number outsize, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    struct _cms_typehandler_struct self;
    cmsMHC2Type m;
    cmsBool ok;
    cmsUInt32Number i, j;
    if (io == NULL) return -1;
    cm_init(&self);
    memset(&m, 0, sizeof(m));
    m.CurveEntries = n;
    m.MinLuminance = d_in[0]; m.PeakLuminance = d_in[1];
    for (i = 0; i < 3; i++)
        for (j = 0; j < 4; j++)
            m.XYZ2XYZmatrix[i][j] = d_in[2 + i * 4 + j];
    m.RedCurve = (cmsFloat64Number*) (d_in + 14);
    m.GreenCurve = (cmsFloat64Number*) (d_in + 14 + CM_MHC2_CAP);
    m.BlueCurve = (cmsFloat64Number*) (d_in + 14 + 2 * CM_MHC2_CAP);
    ok = _cmsWriteTypeBase(io, cmsSigMHC2Type);
    if (ok) ok = Type_MHC2_Write(&self, io, &m, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

/* MHC2 dup: 1 on success (copy into d_out / *n_out), 0 when C's Type_MHC2_Dup returns NULL. */
cmsInt32Number ref_cm_mhc2_dup(cmsUInt32Number n, const cmsFloat64Number* d_in, cmsUInt32Number* n_out,
                               cmsFloat64Number* d_out)
{
    struct _cms_typehandler_struct self;
    cmsMHC2Type m, *p;
    cmsUInt32Number i, j, k;
    cm_init(&self);
    memset(&m, 0, sizeof(m));
    m.CurveEntries = n;
    m.MinLuminance = d_in[0]; m.PeakLuminance = d_in[1];
    for (i = 0; i < 3; i++)
        for (j = 0; j < 4; j++)
            m.XYZ2XYZmatrix[i][j] = d_in[2 + i * 4 + j];
    m.RedCurve = (cmsFloat64Number*) (d_in + 14);
    m.GreenCurve = (cmsFloat64Number*) (d_in + 14 + CM_MHC2_CAP);
    m.BlueCurve = (cmsFloat64Number*) (d_in + 14 + 2 * CM_MHC2_CAP);
    p = (cmsMHC2Type*) Type_MHC2_Dup(&self, &m, 1);
    if (p == NULL) return 0;
    *n_out = p->CurveEntries;
    d_out[0] = p->MinLuminance; d_out[1] = p->PeakLuminance;
    for (i = 0; i < 3; i++)
        for (j = 0; j < 4; j++)
            d_out[2 + i * 4 + j] = p->XYZ2XYZmatrix[i][j];
    for (k = 0; k < p->CurveEntries; k++) {
        d_out[14 + k] = p->RedCurve[k];
        d_out[14 + CM_MHC2_CAP + k] = p->GreenCurve[k];
        d_out[14 + 2 * CM_MHC2_CAP + k] = p->BlueCurve[k];
    }
    Type_MHC2_Free(&self, p);
    return 1;
}

/* IsIdentity on a flat 3x4 row-major matrix. */
cmsInt32Number ref_cm_is_identity(const cmsFloat64Number* m12)
{
    cmsFloat64Number m[3][4];
    cmsUInt32Number i, j;
    for (i = 0; i < 3; i++)
        for (j = 0; j < 4; j++)
            m[i][j] = m12[i * 4 + j];
    return IsIdentity(m);
}

/* CloseEnough(a, b). */
cmsInt32Number ref_cm_close_enough(cmsFloat64Number a, cmsFloat64Number b)
{
    return CloseEnough(a, b);
}

/* ---- types-tag-registry ---- */

/* Number of built-in SupportedTags entries, walked through the C linked list. */
cmsUInt32Number ref_tg_builtin_count(void)
{
    cmsUInt32Number n = 0;
    const _cmsTagLinkedList* pt;
    for (pt = SupportedTags; pt != NULL; pt = pt->Next) n++;
    return n;
}

/* Signature of the i-th built-in entry (C list order). 0 if i is out of range. */
cmsUInt32Number ref_tg_builtin_sig(cmsUInt32Number i)
{
    const _cmsTagLinkedList* pt = SupportedTags;
    cmsUInt32Number k;
    for (k = 0; k < i && pt != NULL; k++) pt = pt->Next;
    return pt != NULL ? (cmsUInt32Number) pt->Signature : 0;
}

/* Identity of a DecideType pointer: 0 none, 1 A2B, 2 B2A, 3 XYZ, 4 curve, 5 text, 6 text description, -1 unknown. */
static cmsInt32Number tg_decide_index(const void* f)
{
    if (f == NULL) return 0;
    if (f == (const void*) DecideLUTtypeA2B) return 1;
    if (f == (const void*) DecideLUTtypeB2A) return 2;
    if (f == (const void*) DecideXYZtype) return 3;
    if (f == (const void*) DecideCurveType) return 4;
    if (f == (const void*) DecideTextType) return 5;
    if (f == (const void*) DecideTextDescType) return 6;
    return -1;
}

/* Same numbering as tg_decide_index, mapped back to a function pointer for registration. */
static cmsTagTypeSignature (*tg_decide_fn(cmsInt32Number idx))(cmsFloat64Number, const void*)
{
    switch (idx) {
    case 1: return DecideLUTtypeA2B;
    case 2: return DecideLUTtypeB2A;
    case 3: return DecideXYZtype;
    case 4: return DecideCurveType;
    case 5: return DecideTextType;
    case 6: return DecideTextDescType;
    default: return NULL;
    }
}

/* _cmsGetTagDescriptor. Returns 1 when found and fills the out parameters (types: MAX_TYPES_IN_LCMS_PLUGIN slots). */
cmsInt32Number ref_tg_lookup(cmsContext ctx, cmsUInt32Number sig, cmsUInt32Number* elem, cmsUInt32Number* nsupp,
                             cmsUInt32Number* types, cmsInt32Number* decide)
{
    cmsTagDescriptor* d = _cmsGetTagDescriptor(ctx, (cmsTagSignature) sig);
    cmsUInt32Number i;
    if (d == NULL) return 0;
    *elem = d->ElemCount;
    *nsupp = d->nSupportedTypes;
    for (i = 0; i < MAX_TYPES_IN_LCMS_PLUGIN; i++) types[i] = (cmsUInt32Number) d->SupportedTypes[i];
    *decide = tg_decide_index((const void*) d->DecideType);
    return 1;
}

/* _cmsRegisterTagPlugin with a descriptor built from scalar arguments. decide: index as above. */
cmsInt32Number ref_tg_register(cmsContext ctx, cmsUInt32Number sig, cmsUInt32Number elem, cmsUInt32Number nsupp,
                               const cmsUInt32Number* types, cmsInt32Number decide)
{
    cmsPluginTag p;
    cmsUInt32Number i;
    for (i = 0; i < sizeof(p); i++) ((cmsUInt8Number*) &p)[i] = 0;
    p.Signature = (cmsTagSignature) sig;
    p.Descriptor.ElemCount = elem;
    p.Descriptor.nSupportedTypes = nsupp;
    for (i = 0; i < MAX_TYPES_IN_LCMS_PLUGIN; i++)
        p.Descriptor.SupportedTypes[i] = (cmsTagTypeSignature) (i < nsupp ? types[i] : 0);
    p.Descriptor.DecideType = tg_decide_fn(decide);
    return _cmsRegisterTagPlugin(ctx, (cmsPluginBase*) &p);
}

/* _cmsRegisterTagPlugin(ctx, NULL): clears the plug-in tag list only. */
cmsInt32Number ref_tg_clear(cmsContext ctx)
{
    return _cmsRegisterTagPlugin(ctx, NULL);
}

/* _cmsAvoidTypeCheckOnTags. */
cmsInt32Number ref_tg_avoid(cmsContext ctx)
{
    return _cmsAvoidTypeCheckOnTags(ctx);
}

cmsContext ref_tg_ctx_new(void) { return cmsCreateContext(NULL, NULL); }
cmsContext ref_tg_ctx_dup(cmsContext ctx) { return cmsDupContext(ctx, NULL); }
void ref_tg_ctx_free(cmsContext ctx) { cmsDeleteContext(ctx); }

/* ---- registry-backfill-wave6 ----
 * Looks the handler of `sig` up through _cmsGetTagTypeHandler on the default context, reads `buf` with it and
 * writes the value back. Returns 0 when there is no handler or the read failed, 1 when only the write failed,
 * 2 when both worked. *nitems = items read, *rlen = bytes consumed, *wlen = bytes written. */
cmsInt32Number ref_treg_roundtrip(cmsUInt32Number sig, const cmsUInt8Number* buf, cmsUInt32Number size,
                                  cmsUInt32Number sot, cmsUInt8Number* out, cmsUInt32Number outsize,
                                  cmsUInt32Number* nitems, cmsUInt32Number* rlen, cmsUInt32Number* wlen)
{
    cmsTagTypeHandler* h = _cmsGetTagTypeHandler(NULL, (cmsTagTypeSignature) sig);
    cmsIOHANDLER* io;
    cmsIOHANDLER* wio;
    cmsUInt32Number n = 0;
    void* p;
    cmsBool ok;
    *nitems = 0; *rlen = 0; *wlen = 0;
    if (h == NULL) return 0;
    io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    if (io == NULL) return 0;
    p = h->ReadPtr(h, io, &n, sot);
    *nitems = n;
    *rlen = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;
    wio = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = h->WritePtr(h, wio, p, n);
    *wlen = wio->Tell(wio);
    cmsCloseIOhandler(wio);
    h->FreePtr(h, p);
    return ok ? 2 : 1;
}

/* ---- types-dict-elems ---- */

static struct _cms_typehandler_struct de_self;

/* Returns bitmask of allocated columns (bit0 Name, bit1 Value, bit2 DisplayName, bit3 DisplayValue); 0 on failure. */
cmsInt32Number ref_de_alloc(cmsUInt32Number count, cmsUInt32Number length)
{
    _cmsDICarray a;
    cmsInt32Number m = 0;
    if (!AllocArray(NULL, &a, count, length)) return 0;
    if (a.Name.Offsets && a.Name.Sizes) m |= 1;
    if (a.Value.Offsets && a.Value.Sizes) m |= 2;
    if (a.DisplayName.Offsets && a.DisplayName.Sizes) m |= 4;
    if (a.DisplayValue.Offsets && a.DisplayValue.Sizes) m |= 8;
    FreeArray(&a);
    return m;
}

/* Directory read. out: 4 columns x (count offsets + count sizes) u32 (col-major: off then size), zero-filled by caller. */
cmsInt32Number ref_de_read_dir(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number count,
                               cmsUInt32Number length, cmsUInt32Number base, cmsInt32Number sot_in,
                               cmsUInt32Number* out, cmsInt32Number* sot_out, cmsUInt32Number* pos_after)
{
    _cmsDICarray a;
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsInt32Number sot = sot_in, ok, c;
    _cmsDICelem* cols[4];
    if (io == NULL) return -1;
    if (!AllocArray(NULL, &a, count, length)) { cmsCloseIOhandler(io); return -2; }
    ok = ReadOffsetArray(io, &a, count, length, base, &sot);
    *sot_out = sot;
    *pos_after = io->Tell(io);
    cols[0] = &a.Name; cols[1] = &a.Value; cols[2] = &a.DisplayName; cols[3] = &a.DisplayValue;
    for (c = 0; c < 4; c++) {
        if (cols[c]->Offsets) {
            memcpy(out + (2*c) * count, cols[c]->Offsets, count * 4);
            memcpy(out + (2*c+1) * count, cols[c]->Sizes, count * 4);
        }
    }
    FreeArray(&a);
    cmsCloseIOhandler(io);
    return ok;
}

cmsInt32Number ref_de_write_dir(const cmsUInt32Number* in, cmsUInt32Number count, cmsUInt32Number length,
                                cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* len)
{
    _cmsDICarray a;
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsInt32Number ok, c;
    _cmsDICelem* cols[4];
    if (io == NULL) return -1;
    if (!AllocArray(NULL, &a, count, length)) { cmsCloseIOhandler(io); return -2; }
    cols[0] = &a.Name; cols[1] = &a.Value; cols[2] = &a.DisplayName; cols[3] = &a.DisplayValue;
    for (c = 0; c < 4; c++) {
        if (cols[c]->Offsets) {
            memcpy(cols[c]->Offsets, in + (2*c) * count, count * 4);
            memcpy(cols[c]->Sizes, in + (2*c+1) * count, count * 4);
        }
    }
    ok = WriteOffsetArray(io, &a, count, length);
    *len = io->Tell(io);
    FreeArray(&a);
    cmsCloseIOhandler(io);
    return ok;
}

/* Reads string 0 of a one-entry column. Returns -1 no io, 0 fail, 1 ok-NULL string, 2 ok string.
 * out receives up to cap wchars (wcslen of the result is *n). */
cmsInt32Number ref_de_read_wchar(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number off,
                                 cmsUInt32Number sz, cmsInt32Number* out, cmsUInt32Number cap,
                                 cmsUInt32Number* n, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number offs[1], sizes[1];
    _cmsDICelem e;
    wchar_t* s = NULL;
    cmsBool ok;
    *n = 0;
    if (io == NULL) return -1;
    offs[0] = off; sizes[0] = sz;
    e.ContextID = NULL; e.Offsets = offs; e.Sizes = sizes;
    ok = ReadOneWChar(io, &e, 0, &s);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (!ok) return 0;
    if (s == NULL) return 1;
    *n = mywcslen(s);
    memcpy(out, s, (*n < cap ? *n : cap) * sizeof(wchar_t));
    _cmsFree(NULL, s);
    return 2;
}

/* Writes (after `pre` zero bytes) the string; wnull != 0 => NULL string. */
cmsInt32Number ref_de_write_wchar(const cmsInt32Number* w, cmsUInt32Number nw, cmsInt32Number wnull,
                                  cmsUInt32Number pre, cmsUInt32Number base, cmsUInt8Number* out,
                                  cmsUInt32Number outsize, cmsUInt32Number* len,
                                  cmsUInt32Number* off, cmsUInt32Number* sz)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsUInt32Number offs[1] = {0xdead}, sizes[1] = {0xbeef}, i;
    _cmsDICelem e;
    wchar_t* s = (wchar_t*) calloc(nw + 1, sizeof(wchar_t));
    cmsBool ok;
    if (io == NULL) return -1;
    for (i = 0; i < nw; i++) s[i] = w[i];
    for (i = 0; i < pre; i++) io->Write(io, 1, "\0");
    e.ContextID = NULL; e.Offsets = offs; e.Sizes = sizes;
    ok = WriteOneWChar(io, &e, 0, wnull ? NULL : s, base);
    *len = io->Tell(io); *off = offs[0]; *sz = sizes[0];
    free(s);
    cmsCloseIOhandler(io);
    return ok;
}

/* Reads MLU of one-entry column, re-serialises it. 0 fail, 1 ok-NULL, 2 ok. */
cmsInt32Number ref_de_read_mluc(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number off,
                                cmsUInt32Number sz, cmsUInt8Number* out, cmsUInt32Number outsize,
                                cmsUInt32Number* len, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number offs[1], sizes[1];
    _cmsDICelem e;
    cmsMLU* m = NULL;
    cmsBool ok;
    *len = 0;
    if (io == NULL) return -1;
    offs[0] = off; sizes[0] = sz;
    e.ContextID = NULL; e.Offsets = offs; e.Sizes = sizes;
    ok = ReadOneMLUC(&de_self, io, &e, 0, &m);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (!ok) return 0;
    if (m == NULL) return 1;
    {
        cmsIOHANDLER* w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
        Type_MLU_Write(&de_self, w, m, 1);
        *len = w->Tell(w);
        cmsCloseIOhandler(w);
    }
    cmsMLUfree(m);
    return 2;
}

/* Builds an MLU (one ascii entry en/US) and writes it with WriteOneMLUC after `pre` bytes.
 * mode: 0 = NULL mlu, 1 = mlu with column, 2 = mlu with column absent (Offsets/Sizes NULL). */
cmsInt32Number ref_de_write_mluc(const char* ascii, cmsInt32Number mode, cmsUInt32Number pre, cmsUInt32Number base,
                                 cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* len,
                                 cmsUInt32Number* off, cmsUInt32Number* sz)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsUInt32Number offs[1] = {0xdead}, sizes[1] = {0xbeef}, i;
    _cmsDICelem e;
    cmsMLU* m = NULL;
    cmsBool ok;
    if (io == NULL) return -1;
    if (mode != 0) { m = cmsMLUalloc(NULL, 1); cmsMLUsetASCII(m, "en", "US", ascii); }
    for (i = 0; i < pre; i++) io->Write(io, 1, "\0");
    e.ContextID = NULL;
    e.Offsets = mode == 2 ? NULL : offs; e.Sizes = mode == 2 ? NULL : sizes;
    ok = WriteOneMLUC(&de_self, io, &e, 0, m, base);
    *len = io->Tell(io); *off = offs[0]; *sz = sizes[0];
    if (m) cmsMLUfree(m);
    cmsCloseIOhandler(io);
    return ok;
}


/* ---- types-vcgt ---- */

static struct _cms_typehandler_struct vcgt_self;

/* Returns the array of 3 curves (free with ref_vcgt_free) or NULL; *ok as in ref_curve_read. */
void* ref_vcgt_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number size_of_tag,
                    cmsUInt32Number* pos_after, cmsUInt32Number* nitems, cmsInt32Number* ok)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n = 0;
    void* p;
    if (io == NULL) { *ok = -1; *pos_after = 0; *nitems = 0; return NULL; }
    p = Type_vcgt_Read(&vcgt_self, io, &n, size_of_tag);
    *pos_after = io->Tell(io);
    *nitems = n;
    *ok = (p != NULL);
    cmsCloseIOhandler(io);
    return p;
}

cmsInt32Number ref_vcgt_write(const void* curves, cmsUInt8Number* out, cmsUInt32Number outsize,
                              cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    cmsBool ok;
    if (io == NULL) return -1;
    ok = Type_vcgt_Write(&vcgt_self, io, (void*) curves, 1);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    return ok;
}

void* ref_vcgt_dup(const void* curves) { return Type_vcgt_Dup(&vcgt_self, curves, 1); }
void ref_vcgt_free(void* curves) { Type_vcgt_Free(&vcgt_self, curves); }

/* ---- types-profile-sequence ----
 * Kinds: 0 = pseq (Type_ProfileSequenceDesc_*), 1 = psid (Type_ProfileSequenceId_*). Every call handles the type
 * base the way the tag reader and writer do: the 8-byte base is consumed before the handler runs, and written
 * before it. */

static const char ps_nocode[3] = { 0, 0, 0 };

/* Reads a whole tag from buf with the C handler, then writes the value back with ICC version icc.
 * Returns -1 (no io), 0 (type base or handler read failed), 1 (ok, rewrite ok), 2 (ok, rewrite failed).
 * *n_items, *pos_after (after the read, valid when the read succeeded), *out_len (bytes written). */
cmsInt32Number ref_ps_read(cmsUInt32Number kind, const cmsUInt8Number* buf, cmsUInt32Number size,
                           cmsUInt32Number sot, cmsUInt32Number icc, cmsUInt8Number* out, cmsUInt32Number outsize,
                           cmsUInt32Number* out_len, cmsUInt32Number* pos_after, cmsUInt32Number* n_items)
{
    cmsIOHANDLER* io;
    cmsIOHANDLER* wio;
    cmsUInt8Number tb[8];
    cmsUInt32Number n = 0;
    void* p;
    cmsBool ok;
    cmsUInt32Number sig = kind == 0 ? cmsSigProfileSequenceDescType : cmsSigProfileSequenceIdType;
    struct _cms_typehandler_struct ps_self;

    memset(&ps_self, 0, sizeof(ps_self));
    ps_self.ContextID = NULL;
    ps_self.ICCVersion = icc;
    *out_len = 0; *pos_after = 0; *n_items = 0;

    io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    if (io == NULL) return -1;
    if (io->Read(io, tb, 8, 1) != 1) { cmsCloseIOhandler(io); return 0; }

    if (kind == 0) p = Type_ProfileSequenceDesc_Read(&ps_self, io, &n, sot);
    else           p = Type_ProfileSequenceId_Read(&ps_self, io, &n, sot);
    *n_items = n;
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;

    wio = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    if (wio == NULL) {
        if (kind == 0) Type_ProfileSequenceDesc_Free(&ps_self, p); else Type_ProfileSequenceId_Free(&ps_self, p);
        return -1;
    }
    _cmsWriteTypeBase(wio, sig);
    if (kind == 0) ok = Type_ProfileSequenceDesc_Write(&ps_self, wio, p, n);
    else           ok = Type_ProfileSequenceId_Write(&ps_self, wio, p, n);
    *out_len = wio->Tell(wio);
    cmsCloseIOhandler(wio);
    if (kind == 0) Type_ProfileSequenceDesc_Free(&ps_self, p); else Type_ProfileSequenceId_Free(&ps_self, p);
    return ok ? 1 : 2;
}

static cmsMLU* ps_mlu_or_null(const char* text)
{
    cmsMLU* m;
    if (text == NULL) return NULL;
    m = cmsMLUalloc(NULL, 1);
    if (m != NULL) cmsMLUsetASCII(m, ps_nocode, ps_nocode, text);
    return m;
}

/* Builds a cmsSEQ of n records from flat arrays (mfg, model, attr, tech: n entries; ids: 16n bytes;
 * texts: 3n entries, record i field k at texts[3*i+k], k = 0 manufacturer, 1 model, 2 description; NULL = absent
 * MLU), then writes it with the handler of kind and ICC version icc, type base included.
 * Returns -1 (alloc or io failure), 1 (ok), 2 (write failed). */
cmsInt32Number ref_ps_build_write(cmsUInt32Number kind, cmsUInt32Number icc, cmsUInt32Number n,
                                  const cmsUInt32Number* mfg, const cmsUInt32Number* model,
                                  const cmsUInt64Number* attr, const cmsUInt32Number* tech,
                                  const cmsUInt8Number* ids, const char* const* texts,
                                  cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    cmsSEQ* seq;
    cmsIOHANDLER* wio;
    cmsUInt32Number i;
    cmsBool ok;
    cmsUInt32Number sig = kind == 0 ? cmsSigProfileSequenceDescType : cmsSigProfileSequenceIdType;
    struct _cms_typehandler_struct ps_self;

    memset(&ps_self, 0, sizeof(ps_self));
    ps_self.ContextID = NULL;
    ps_self.ICCVersion = icc;
    *out_len = 0;

    seq = cmsAllocProfileSequenceDescription(NULL, n);
    if (seq == NULL) return -1;
    for (i = 0; i < n; i++) {
        cmsPSEQDESC* d = &seq->seq[i];
        d->deviceMfg = mfg[i];
        d->deviceModel = model[i];
        d->attributes = attr[i];
        d->technology = tech[i];
        memcpy(d->ProfileID.ID8, ids + 16 * i, 16);
        d->Manufacturer = ps_mlu_or_null(texts[3 * i + 0]);
        d->Model        = ps_mlu_or_null(texts[3 * i + 1]);
        d->Description  = ps_mlu_or_null(texts[3 * i + 2]);
    }

    wio = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    if (wio == NULL) { cmsFreeProfileSequenceDescription(seq); return -1; }
    _cmsWriteTypeBase(wio, sig);
    if (kind == 0) ok = Type_ProfileSequenceDesc_Write(&ps_self, wio, seq, n);
    else           ok = Type_ProfileSequenceId_Write(&ps_self, wio, seq, n);
    *out_len = wio->Tell(wio);
    cmsCloseIOhandler(wio);
    cmsFreeProfileSequenceDescription(seq);
    return ok ? 1 : 2;
}

/* ---- types-dictionary ----
 * The 8-byte type base is consumed before the handler runs and written before it, as the tag reader/writer do. */

/* Reads a dict tag from buf, dumps it (C list order) and writes it back with Type_Dictionary_Write.
 * dump (u32 words): per entry: nameLen, name chars, hasValue, valueLen, value chars, hasDN, hasDV.
 * Returns -1 (no io), 0 (base or read failed), 1 (ok), 2 (read ok, rewrite failed). */
cmsInt32Number ref_dict_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number sot,
                             cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len,
                             cmsUInt32Number* dump, cmsUInt32Number dumpcap, cmsUInt32Number* dump_len,
                             cmsUInt32Number* pos_after, cmsUInt32Number* n_items)
{
    cmsIOHANDLER* io;
    cmsIOHANDLER* wio;
    cmsUInt8Number tb[8];
    cmsUInt32Number n = 0, d = 0;
    void* p;
    cmsBool ok;
    const cmsDICTentry* e;
    struct _cms_typehandler_struct self;

    memset(&self, 0, sizeof(self));
    *out_len = 0; *pos_after = 0; *n_items = 0; *dump_len = 0;

    io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    if (io == NULL) return -1;
    if (io->Read(io, tb, 8, 1) != 1) { cmsCloseIOhandler(io); return 0; }
    p = Type_Dictionary_Read(&self, io, &n, sot);
    *n_items = n;
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (p == NULL) return 0;

    for (e = cmsDictGetEntryList((cmsHANDLE) p); e != NULL; e = cmsDictNextEntry(e)) {
        cmsUInt32Number nl = (cmsUInt32Number) mywcslen(e->Name), vl = e->Value ? (cmsUInt32Number) mywcslen(e->Value) : 0, k;
        if (d + nl + vl + 5 > dumpcap) break;
        dump[d++] = nl;
        for (k = 0; k < nl; k++) dump[d++] = (cmsUInt32Number) e->Name[k];
        dump[d++] = e->Value != NULL;
        dump[d++] = vl;
        for (k = 0; k < vl; k++) dump[d++] = (cmsUInt32Number) e->Value[k];
        dump[d++] = e->DisplayName != NULL;
        dump[d++] = e->DisplayValue != NULL;
    }
    *dump_len = d;

    wio = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    if (wio == NULL) { Type_Dictionary_Free(&self, p); return -1; }
    _cmsWriteTypeBase(wio, cmsSigDictType);
    ok = Type_Dictionary_Write(&self, wio, p, n);
    *out_len = wio->Tell(wio);
    cmsCloseIOhandler(wio);
    Type_Dictionary_Free(&self, p);
    return ok ? 1 : 2;
}

static cmsMLU* dc_mlu_or_null(const char* text)
{
    cmsMLU* m;
    if (text == NULL) return NULL;
    m = cmsMLUalloc(NULL, 1);
    if (m != NULL) cmsMLUsetASCII(m, "en", "US", text);
    return m;
}

/* Builds a dict of n entries (added in order) and writes it, then also writes its Dup. Names are flat i32 arrays
 * with lengths; values likewise (vlen 0xFFFFFFFF = NULL value). dn/dv: NULL = absent MLU.
 * out2 receives the write of Type_Dictionary_Dup(dict). Returns 1 ok, 2 write failed, -1 alloc/io failure. */
cmsInt32Number ref_dict_build_write(cmsUInt32Number n, const cmsUInt32Number* nlen, const cmsInt32Number* names,
                                    const cmsUInt32Number* vlen, const cmsInt32Number* values,
                                    const char* const* dn, const char* const* dv,
                                    cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len,
                                    cmsUInt8Number* out2, cmsUInt32Number* out2_len)
{
    cmsHANDLE h = cmsDictAlloc(NULL);
    cmsHANDLE h2;
    cmsIOHANDLER* wio;
    cmsUInt32Number i, no = 0, vo = 0;
    cmsBool ok;
    struct _cms_typehandler_struct self;
    memset(&self, 0, sizeof(self));
    if (h == NULL) return -1;
    for (i = 0; i < n; i++) {
        wchar_t* nm = (wchar_t*) calloc(nlen[i] + 1, sizeof(wchar_t));
        wchar_t* vl = NULL;
        cmsMLU* a = dc_mlu_or_null(dn[i]);
        cmsMLU* b = dc_mlu_or_null(dv[i]);
        cmsUInt32Number k;
        for (k = 0; k < nlen[i]; k++) nm[k] = (wchar_t) names[no + k];
        no += nlen[i];
        if (vlen[i] != 0xFFFFFFFFu) {
            vl = (wchar_t*) calloc(vlen[i] + 1, sizeof(wchar_t));
            for (k = 0; k < vlen[i]; k++) vl[k] = (wchar_t) values[vo + k];
            vo += vlen[i];
        }
        cmsDictAddEntry(h, nm, vl, a, b);
        free(nm); free(vl);
        if (a) cmsMLUfree(a);
        if (b) cmsMLUfree(b);
    }
    wio = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    if (wio == NULL) { cmsDictFree(h); return -1; }
    _cmsWriteTypeBase(wio, cmsSigDictType);
    ok = Type_Dictionary_Write(&self, wio, h, 1);
    *out_len = wio->Tell(wio);
    cmsCloseIOhandler(wio);

    *out2_len = 0;
    h2 = (cmsHANDLE) Type_Dictionary_Dup(&self, h, 1);
    if (h2 != NULL) {
        wio = cmsOpenIOhandlerFromMem(NULL, out2, outsize, "w");
        if (wio != NULL) {
            _cmsWriteTypeBase(wio, cmsSigDictType);
            Type_Dictionary_Write(&self, wio, h2, 1);
            *out2_len = wio->Tell(wio);
            cmsCloseIOhandler(wio);
        }
        Type_Dictionary_Free(&self, h2);
    }
    Type_Dictionary_Free(&self, h);
    return ok ? 1 : 2;
}

/* ---- types-lut-common ---- */

static struct _cms_typehandler_struct lutc_self;

cmsUInt32Number ref_lc_uipow(cmsUInt32Number n, cmsUInt32Number a, cmsUInt32Number b) { return uipow(n, a, b); }

/* Builds a pipeline with one curve-set stage via Read8bitTables. out must hold nch*256 words.
 * Returns 1 on success, 0 on failure. */
cmsInt32Number ref_lc_read8(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number nch,
                            cmsUInt16Number* out, cmsUInt32Number* pos_after, cmsUInt32Number* n_stages)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsPipeline* lut;
    cmsBool ok;
    cmsUInt32Number i, j;
    if (io == NULL) return -1;
    lut = cmsPipelineAlloc(NULL, 3, 3);
    ok = Read8bitTables(NULL, io, lut, nch);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    *n_stages = cmsPipelineStageCount(lut);
    if (ok && *n_stages == 1) {
        _cmsStageToneCurvesData* d = (_cmsStageToneCurvesData*) cmsPipelineGetPtrToFirstStage(lut)->Data;
        for (i = 0; i < nch; i++) for (j = 0; j < 256; j++) out[i*256+j] = d->TheCurves[i]->Table16[j];
    }
    cmsPipelineFree(lut);
    return ok;
}

cmsInt32Number ref_lc_read16(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number nch,
                             cmsUInt32Number nent, cmsUInt16Number* out, cmsUInt32Number* pos_after,
                             cmsUInt32Number* n_stages)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsPipeline* lut;
    cmsBool ok;
    cmsUInt32Number i, j;
    if (io == NULL) return -1;
    lut = cmsPipelineAlloc(NULL, 3, 3);
    ok = Read16bitTables(NULL, io, lut, nch, nent);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    *n_stages = cmsPipelineStageCount(lut);
    if (ok && *n_stages == 1) {
        _cmsStageToneCurvesData* d = (_cmsStageToneCurvesData*) cmsPipelineGetPtrToFirstStage(lut)->Data;
        for (i = 0; i < nch; i++) for (j = 0; j < nent; j++) out[i*nent+j] = d->TheCurves[i]->Table16[j];
    }
    cmsPipelineFree(lut);
    return ok;
}

/* Curves given as concatenated tables with lengths. mode 8: Write8bitTables(n = nc), 16: Write16bitTables. */
cmsInt32Number ref_lc_write_tables(cmsInt32Number mode, const cmsUInt16Number* tabs, const cmsUInt32Number* lens,
                                   cmsUInt32Number nc, cmsUInt8Number* buf, cmsUInt32Number bufsize,
                                   cmsUInt32Number* out_len)
{
    cmsToneCurve* cv[cmsMAXCHANNELS];
    cmsStage* st;
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsUInt32Number i, off = 0;
    *out_len = 0;
    for (i = 0; i < nc; i++) {
        cv[i] = cmsBuildTabulatedToneCurve16(NULL, lens[i], tabs + off);
        off += lens[i];
        if (cv[i] == NULL) return -1;
    }
    st = cmsStageAllocToneCurves(NULL, nc, cv);
    for (i = 0; i < nc; i++) cmsFreeToneCurve(cv[i]);
    if (st == NULL) return -1;
    w = cmsOpenIOhandlerFromMem(NULL, buf, bufsize, "w");
    if (mode == 8) ok = Write8bitTables(NULL, w, nc, (_cmsStageToneCurvesData*) st->Data);
    else ok = Write16bitTables(NULL, w, (_cmsStageToneCurvesData*) st->Data);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsStageFree(st);
    return ok;
}

/* Write8bitTables with Tables == NULL. */
cmsInt32Number ref_lc_write8_null(cmsUInt32Number n, cmsUInt32Number* out_len)
{
    cmsUInt8Number buf[16];
    cmsIOHANDLER* w = cmsOpenIOhandlerFromMem(NULL, buf, sizeof(buf), "w");
    cmsBool ok = Write8bitTables(NULL, w, n, NULL);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    return ok;
}

cmsInt32Number ref_lc_read_matrix(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number offset,
                                  cmsFloat64Number* vals /* 12 */, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsStage* s;
    _cmsStageMatrixData* d;
    cmsUInt32Number i;
    if (io == NULL) return -1;
    s = ReadMatrix(&lutc_self, io, offset);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (s == NULL) return 0;
    d = (_cmsStageMatrixData*) s->Data;
    for (i = 0; i < 9; i++) vals[i] = d->Double[i];
    for (i = 0; i < 3; i++) vals[9+i] = d->Offset[i];
    cmsStageFree(s);
    return 1;
}

/* off == NULL: matrix without offsets. */
cmsInt32Number ref_lc_write_matrix(const cmsFloat64Number* m, cmsUInt32Number rows, cmsUInt32Number cols,
                                   const cmsFloat64Number* off, cmsUInt8Number* buf, cmsUInt32Number bufsize,
                                   cmsUInt32Number* out_len)
{
    cmsStage* s = cmsStageAllocMatrix(NULL, rows, cols, m, off);
    cmsIOHANDLER* w;
    cmsBool ok;
    *out_len = 0;
    if (s == NULL) return -1;
    w = cmsOpenIOhandlerFromMem(NULL, buf, bufsize, "w");
    ok = WriteMatrix(&lutc_self, w, s);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsStageFree(s);
    return ok;
}

cmsUInt32Number ref_lc_decide(cmsInt32Number b2a, cmsFloat64Number ver, cmsInt32Number as8)
{
    cmsPipeline* lut = cmsPipelineAlloc(NULL, 3, 3);
    cmsUInt32Number r;
    lut->SaveAs8Bits = as8;
    r = b2a ? DecideLUTtypeB2A(ver, lut) : DecideLUTtypeA2B(ver, lut);
    cmsPipelineFree(lut);
    return r;
}

/* ---- types-mpe-dispatch ----
 * Type_MPE_Read on a read-only memory block (positioned at `start`, just after the 8-byte tag base), then
 * Type_MPE_Write of the result into a write block positioned at `start`. Returns -1 (no io), 0 (read failed),
 * 1 (read ok, write failed), 2 (both ok). */
static struct _cms_typehandler_struct mped_self;

cmsInt32Number ref_mpe_rw(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number start,
                          cmsUInt32Number size_of_tag, cmsUInt8Number* out, cmsUInt32Number outsize,
                          cmsUInt32Number* out_len, cmsUInt32Number* n_stages, cmsUInt32Number* n_in,
                          cmsUInt32Number* n_out, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsIOHANDLER* w;
    cmsUInt32Number n_items = 0;
    cmsPipeline* lut;
    cmsBool ok;

    *out_len = 0; *n_stages = 0; *n_in = 0; *n_out = 0;
    if (io == NULL) return -1;
    io->Seek(io, start);
    lut = (cmsPipeline*) Type_MPE_Read(&mped_self, io, &n_items, size_of_tag);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (lut == NULL) return 0;

    *n_stages = cmsPipelineStageCount(lut);
    *n_in = cmsPipelineInputChannels(lut);
    *n_out = cmsPipelineOutputChannels(lut);

    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    if (w == NULL) { cmsPipelineFree(lut); return -1; }
    w->Seek(w, start);
    ok = Type_MPE_Write(&mped_self, w, lut, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsPipelineFree(lut);
    return ok ? 2 : 1;
}

/* ---- types-lut-v4-parts ---- */
static cmsTagTypeHandler ref_v4_self;

/* ReadEmbeddedCurve. Returns 1/0, -1 if the io could not be opened. Estimated table copied to tab (cap entries). */
cmsInt32Number ref_v4_embedded_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt16Number* tab,
                                    cmsUInt32Number cap, cmsUInt32Number* nent, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsToneCurve* c;
    *nent = 0; *pos_after = 0;
    if (io == NULL) return -1;
    c = ReadEmbeddedCurve(&ref_v4_self, io);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (c == NULL) return 0;
    *nent = cmsGetToneCurveEstimatedTableEntries(c);
    if (*nent <= cap) memcpy(tab, cmsGetToneCurveEstimatedTable(c), *nent * sizeof(cmsUInt16Number));
    cmsFreeToneCurve(c);
    return 1;
}

/* ReadSetOfCurves. Tables are concatenated into tab, lens[i] = entries of curve i. Also rewrites the stage with
   WriteSetOfCurves(type) into out. */
cmsInt32Number ref_v4_curves_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number offset,
                                  cmsUInt32Number n, cmsUInt32Number wtype, cmsUInt16Number* tab,
                                  cmsUInt32Number cap, cmsUInt32Number* lens, cmsUInt8Number* out,
                                  cmsUInt32Number outsize, cmsUInt32Number* out_len, cmsUInt32Number* wok,
                                  cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsIOHANDLER* w;
    cmsStage* st;
    cmsToneCurve** cv;
    cmsUInt32Number i, off = 0, ne;
    *pos_after = 0; *out_len = 0; *wok = 0;
    if (io == NULL) return -1;
    st = ReadSetOfCurves(&ref_v4_self, io, offset, n);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (st == NULL) return 0;
    cv = _cmsStageGetPtrToCurveSet(st);
    for (i = 0; i < n; i++) {
        ne = cmsGetToneCurveEstimatedTableEntries(cv[i]);
        lens[i] = ne;
        if (off + ne <= cap) memcpy(tab + off, cmsGetToneCurveEstimatedTable(cv[i]), ne * 2);
        off += ne;
    }
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    *wok = WriteSetOfCurves(&ref_v4_self, w, (cmsTagTypeSignature) wtype, st);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsStageFree(st);
    return 1;
}

/* WriteSetOfCurves from a spec. kind: 0 = tab16 (tabs/lens), 1 = parametric (ptype, params[10]),
   2 = float tabulated (ftabs/lens), 3 = three-segment: parametric / sampled / parametric (ptype, params, ftabs) */
cmsInt32Number ref_v4_curves_write(cmsUInt32Number wtype, cmsUInt32Number n, const cmsInt32Number* kind,
                                   const cmsInt32Number* ptype, const cmsFloat64Number* params,
                                   const cmsUInt16Number* tabs, const cmsFloat32Number* ftabs,
                                   const cmsUInt32Number* lens, cmsUInt8Number* out, cmsUInt32Number outsize,
                                   cmsUInt32Number* out_len)
{
    cmsToneCurve* cv[cmsMAXCHANNELS];
    cmsStage* st;
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsUInt32Number i, off = 0, foff = 0;
    *out_len = 0;
    for (i = 0; i < n; i++) {
        if (kind[i] == 0) { cv[i] = cmsBuildTabulatedToneCurve16(NULL, lens[i], tabs + off); off += lens[i]; }
        else if (kind[i] == 1) cv[i] = cmsBuildParametricToneCurve(NULL, ptype[i], params + 10 * i);
        else if (kind[i] == 2) cv[i] = cmsBuildTabulatedToneCurveFloat(NULL, lens[i], ftabs + foff);
        else {
            cmsCurveSegment seg[3];
            memset(seg, 0, sizeof(seg));
            seg[0].x0 = -1e22f; seg[0].x1 = 0.25f; seg[0].Type = 1; seg[0].Params[0] = 2.0;
            seg[1].x0 = 0.25f; seg[1].x1 = 0.75f; seg[1].Type = 0; seg[1].nGridPoints = lens[i];
            seg[1].SampledPoints = (cmsFloat32Number*) (ftabs + foff);
            seg[2].x0 = 0.75f; seg[2].x1 = 1e22f; seg[2].Type = 1; seg[2].Params[0] = 2.0;
            cv[i] = cmsBuildSegmentedToneCurve(NULL, 3, seg);
        }
        if (kind[i] >= 2) foff += lens[i];
        if (cv[i] == NULL) return -1;
    }
    st = cmsStageAllocToneCurves(NULL, n, cv);
    for (i = 0; i < n; i++) cmsFreeToneCurve(cv[i]);
    if (st == NULL) return -1;
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = WriteSetOfCurves(&ref_v4_self, w, (cmsTagTypeSignature) wtype, st);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsStageFree(st);
    return ok;
}

/* ReadCLUT then rewrite with WriteCLUT(wprec). */
cmsInt32Number ref_v4_clut_read(const cmsUInt8Number* buf, cmsUInt32Number size, cmsUInt32Number offset,
                                cmsUInt32Number nin, cmsUInt32Number nout, cmsUInt32Number wprec,
                                cmsUInt16Number* tab, cmsUInt32Number cap, cmsUInt32Number* nent,
                                cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len,
                                cmsUInt32Number* wok, cmsUInt32Number* pos_after)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsIOHANDLER* w;
    cmsStage* st;
    _cmsStageCLutData* d;
    *pos_after = 0; *out_len = 0; *wok = 0; *nent = 0;
    if (io == NULL) return -1;
    st = ReadCLUT(&ref_v4_self, io, offset, nin, nout);
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    if (st == NULL) return 0;
    d = (_cmsStageCLutData*) st->Data;
    *nent = d->nEntries;
    if (d->nEntries <= cap) memcpy(tab, d->Tab.T, d->nEntries * 2);
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    *wok = WriteCLUT(&ref_v4_self, w, (cmsUInt8Number) wprec, st);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsStageFree(st);
    return 1;
}

/* WriteCLUT of a built CLUT (grid has nin used entries). float_clut != 0 builds a float CLUT. */
cmsInt32Number ref_v4_clut_write(const cmsUInt32Number* grid, cmsUInt32Number nin, cmsUInt32Number nout,
                                 const cmsUInt16Number* tab, cmsUInt32Number float_clut, cmsUInt32Number prec,
                                 cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    cmsUInt32Number g[cmsMAXCHANNELS];
    cmsStage* st;
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsUInt32Number i;
    for (i = 0; i < cmsMAXCHANNELS; i++) g[i] = i < nin ? grid[i] : 0;
    *out_len = 0;
    if (float_clut) st = cmsStageAllocCLutFloatGranular(NULL, g, nin, nout, NULL);
    else st = cmsStageAllocCLut16bitGranular(NULL, g, nin, nout, tab);
    if (st == NULL) return -1;
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = WriteCLUT(&ref_v4_self, w, (cmsUInt8Number) prec, st);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsStageFree(st);
    return ok;
}

/* ---- types-lut8-lut16 ---- */

static struct _cms_typehandler_struct l816_self;

/* Reads a LUT8 (is16 == 0) or LUT16 tag. Returns 1 on success, 0 on failure, -1 if the IO could not open.
 * On success fills info[0..4] = nin, nout, nstages, nItems; evaluates n_eval vectors (16 u16 slots each);
 * rewrites the pipeline with the C writer into wbuf (wok, wlen). */
cmsInt32Number ref_l816_read(cmsInt32Number is16, const cmsUInt8Number* buf, cmsUInt32Number size,
                             cmsUInt32Number* info, cmsUInt32Number* pos_after,
                             cmsUInt32Number n_eval, const cmsUInt16Number* ins, cmsUInt16Number* outs,
                             cmsUInt8Number* wbuf, cmsUInt32Number wsize, cmsUInt32Number* wlen,
                             cmsInt32Number* wok)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n = 0, i;
    cmsPipeline* lut;
    cmsIOHANDLER* w;
    if (io == NULL) return -1;
    lut = (cmsPipeline*) (is16 ? Type_LUT16_Read(&l816_self, io, &n, size) : Type_LUT8_Read(&l816_self, io, &n, size));
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    *wlen = 0; *wok = 0;
    if (lut == NULL) return 0;
    info[0] = cmsPipelineInputChannels(lut);
    info[1] = cmsPipelineOutputChannels(lut);
    info[2] = cmsPipelineStageCount(lut);
    info[3] = n;
    for (i = 0; i < n_eval; i++) cmsPipelineEval16(ins + i*16, outs + i*16, lut);
    w = cmsOpenIOhandlerFromMem(NULL, wbuf, wsize, "w");
    *wok = is16 ? Type_LUT16_Write(&l816_self, w, lut, 1) : Type_LUT8_Write(&l816_self, w, lut, 1);
    *wlen = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsPipelineFree(lut);
    return 1;
}

/* Builds a pipeline and writes it. mat: 9 doubles or NULL. pre/post: nentries (0 = none) and tabs (nch*nentries).
 * grid: per-input grid sizes or NULL (no CLUT); float_clut builds a float CLUT. extra != 0 appends an identity
 * stage (not suitable). flip != 0 puts the post curves before the CLUT (not suitable). */
cmsInt32Number ref_l816_write(cmsInt32Number is16, cmsUInt32Number nin, cmsUInt32Number nout,
                              const cmsFloat64Number* mat,
                              cmsUInt32Number pre_n, const cmsUInt16Number* pre_tabs,
                              const cmsUInt32Number* grid, const cmsUInt16Number* clut_tab, cmsInt32Number float_clut,
                              cmsUInt32Number post_n, const cmsUInt16Number* post_tabs,
                              cmsInt32Number extra, cmsInt32Number empty,
                              cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    cmsPipeline* lut = cmsPipelineAlloc(NULL, nin, nout);
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsUInt32Number i, g[cmsMAXCHANNELS];
    *out_len = 0;
    if (lut == NULL) return -1;
    if (!empty) {
        if (mat != NULL)
            cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocMatrix(NULL, 3, 3, mat, NULL));
        if (pre_n > 0) {
            cmsToneCurve* c[cmsMAXCHANNELS];
            for (i = 0; i < nin; i++) c[i] = cmsBuildTabulatedToneCurve16(NULL, pre_n, pre_tabs + i*pre_n);
            cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocToneCurves(NULL, nin, c));
            for (i = 0; i < nin; i++) cmsFreeToneCurve(c[i]);
        }
        if (grid != NULL) {
            for (i = 0; i < cmsMAXCHANNELS; i++) g[i] = i < nin ? grid[i] : 0;
            if (float_clut)
                cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocCLutFloatGranular(NULL, g, nin, nout, NULL));
            else
                cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocCLut16bitGranular(NULL, g, nin, nout, clut_tab));
        }
        if (post_n > 0) {
            cmsToneCurve* c[cmsMAXCHANNELS];
            for (i = 0; i < nout; i++) c[i] = cmsBuildTabulatedToneCurve16(NULL, post_n, post_tabs + i*post_n);
            cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocToneCurves(NULL, nout, c));
            for (i = 0; i < nout; i++) cmsFreeToneCurve(c[i]);
        }
        if (extra)
            cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocIdentity(NULL, nout));
    }
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    ok = is16 ? Type_LUT16_Write(&l816_self, w, lut, 1) : Type_LUT8_Write(&l816_self, w, lut, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsPipelineFree(lut);
    return ok;
}

/* ---- types-lut-atob-btoa: Type_LUTA2B_* / Type_LUTB2A_* ---- */

/* Reads an mAB (is_b2a == 0) or mBA tag. Mirrors ref_l816_read: info = nin, nout, nstages, nItems; evaluates n_eval
 * vectors; rewrites the pipeline with the C writer (wok, wlen, wbuf); also rewrites after SaveAs8Bits (w8*). */
cmsInt32Number ref_ab_read(cmsInt32Number is_b2a, const cmsUInt8Number* buf, cmsUInt32Number size,
                           cmsUInt32Number* info, cmsUInt32Number* pos_after,
                           cmsUInt32Number n_eval, const cmsUInt16Number* ins, cmsUInt16Number* outs,
                           cmsUInt8Number* wbuf, cmsUInt32Number wsize, cmsUInt32Number* wlen,
                           cmsInt32Number* wok)
{
    cmsIOHANDLER* io = cmsOpenIOhandlerFromMem(NULL, (void*) buf, size, "r");
    cmsUInt32Number n = 0, i;
    cmsPipeline* lut;
    cmsIOHANDLER* w;
    if (io == NULL) return -1;
    io->Seek(io, 8); /* the payload follows the 8-byte tag base */
    lut = (cmsPipeline*) (is_b2a ? Type_LUTB2A_Read(&l816_self, io, &n, size) : Type_LUTA2B_Read(&l816_self, io, &n, size));
    *pos_after = io->Tell(io);
    cmsCloseIOhandler(io);
    *wlen = 0; *wok = 0;
    if (lut == NULL) return 0;
    info[0] = cmsPipelineInputChannels(lut);
    info[1] = cmsPipelineOutputChannels(lut);
    info[2] = cmsPipelineStageCount(lut);
    info[3] = n;
    for (i = 0; i < n_eval; i++) cmsPipelineEval16(ins + i*16, outs + i*16, lut);
    w = cmsOpenIOhandlerFromMem(NULL, wbuf, wsize, "w");
    w->Write(w, 8, "mAB \0\0\0\0");
    *wok = is_b2a ? Type_LUTB2A_Write(&l816_self, w, lut, 1) : Type_LUTA2B_Write(&l816_self, w, lut, 1);
    *wlen = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsPipelineFree(lut);
    return 1;
}

/* Builds a pipeline from a stage list and writes it as mAB/mBA. kinds[i]: 0 tabulated curve set, 1 matrix with
 * offsets, 2 CLUT (16-bit), 3 parametric (type 1) curve set, 4 matrix without offsets. nins[i]/nouts[i] are the
 * channel counts (curves and matrices: nins == nouts for curves). pool supplies u16 table data (curves: ent
 * entries per channel; CLUT: all entries) and mats supplies 12 doubles per matrix. */
cmsInt32Number ref_ab_write(cmsInt32Number is_b2a, cmsUInt32Number pnin, cmsUInt32Number pnout, cmsUInt32Number ns,
                            const cmsUInt32Number* kinds, const cmsUInt32Number* nins, const cmsUInt32Number* nouts,
                            cmsUInt32Number ent, cmsUInt32Number grid, const cmsUInt16Number* pool,
                            const cmsFloat64Number* mats, cmsInt32Number save8, cmsInt32Number float_clut,
                            cmsUInt8Number* out, cmsUInt32Number outsize, cmsUInt32Number* out_len)
{
    cmsPipeline* lut = cmsPipelineAlloc(NULL, pnin, pnout);
    cmsIOHANDLER* w;
    cmsBool ok;
    cmsUInt32Number s, i, g[cmsMAXCHANNELS];
    const cmsUInt16Number* pp = pool;
    const cmsFloat64Number* mp = mats;
    *out_len = 0;
    if (lut == NULL) return -1;
    for (s = 0; s < ns; s++) {
        cmsStage* st = NULL;
        switch (kinds[s]) {
        case 0: case 3: {
            cmsToneCurve* c[cmsMAXCHANNELS];
            cmsUInt32Number n = nins[s];
            for (i = 0; i < n; i++) {
                if (kinds[s] == 0) { c[i] = cmsBuildTabulatedToneCurve16(NULL, ent, pp); pp += ent; }
                else { cmsFloat64Number p = 1.0 + 0.25 * (cmsFloat64Number) (i + 1); c[i] = cmsBuildParametricToneCurve(NULL, 1, &p); }
            }
            st = cmsStageAllocToneCurves(NULL, n, c);
            for (i = 0; i < n; i++) cmsFreeToneCurve(c[i]);
            break; }
        case 1: st = cmsStageAllocMatrix(NULL, 3, 3, mp, mp + 9); mp += 12; break;
        case 4: st = cmsStageAllocMatrix(NULL, 3, 3, mp, NULL); mp += 12; break;
        case 2: {
            cmsUInt32Number n;
            for (i = 0; i < cmsMAXCHANNELS; i++) g[i] = i < nins[s] ? grid : 0;
            if (float_clut) st = cmsStageAllocCLutFloatGranular(NULL, g, nins[s], nouts[s], NULL);
            else {
                st = cmsStageAllocCLut16bitGranular(NULL, g, nins[s], nouts[s], pp);
            }
            n = nouts[s]; for (i = 0; i < nins[s]; i++) n *= grid;
            pp += n;
            break; }
        }
        cmsPipelineInsertStage(lut, cmsAT_END, st);
    }
    cmsPipelineSetSaveAs8bitsFlag(lut, save8);
    w = cmsOpenIOhandlerFromMem(NULL, out, outsize, "w");
    w->Write(w, 8, "mAB \0\0\0\0");
    ok = is_b2a ? Type_LUTB2A_Write(&l816_self, w, lut, 1) : Type_LUTA2B_Write(&l816_self, w, lut, 1);
    *out_len = w->Tell(w);
    cmsCloseIOhandler(w);
    cmsPipelineFree(lut);
    return ok;
}
