/* Shim TU: REPLACES src/cmscgats.c in the build. Drives ReadReal / ParseFloatNumber / xpow10. */
#include "../../littlecms/src/cmscgats.c"

cmsFloat64Number ref_xpow10(int n) { return xpow10(n); }
cmsFloat64Number ref_ParseFloatNumber(const char* b) { return ParseFloatNumber(b); }

/* Runs ReadReal on a memory source (Stream == NULL path of NextCh). The first character is loaded as the
 * lexer would have it; *consumed receives the number of source bytes read, *last_ch the final it8->ch. */
cmsFloat64Number ref_ReadReal(const char* src, cmsInt32Number inum, cmsInt32Number* consumed, cmsInt32Number* last_ch)
{
    cmsIT8* it8 = (cmsIT8*) calloc(1, sizeof(cmsIT8));
    FILECTX* f = (FILECTX*) calloc(1, sizeof(FILECTX));
    cmsFloat64Number r;
    it8->FileStack[0] = f;
    it8->IncludeSP = 0;
    it8->Source = src;
    NextCh(it8);
    ReadReal(it8, inum);
    r = it8->dnum;
    *consumed = (cmsInt32Number) (it8->Source - src);
    *last_ch = it8->ch;
    free(f);
    free(it8);
    return r;
}

/* cgats-types-tables: static tables and BinSrchKey for lcms-diff/tests/cgats_types.rs.
 * which: 0 TabKeysIT8, 1 TabKeysCUBE, 2 PredefinedProperties, 3 PredefinedSampleID. */
cmsInt32Number ref_cgats_table_len(cmsInt32Number which)
{
    switch (which) {
    case 0:  return (cmsInt32Number) NUMKEYS_IT8;
    case 1:  return (cmsInt32Number) NUMKEYS_CUBE;
    case 2:  return (cmsInt32Number) NUMPREDEFINEDPROPS;
    default: return (cmsInt32Number) NUMPREDEFINEDSAMPLEID;
    }
}

/* Entry i of table `which`: returns its name and stores its symbol or write mode (0 for sample IDs). */
const char* ref_cgats_table_entry(cmsInt32Number which, cmsInt32Number i, cmsInt32Number* val)
{
    *val = 0;
    switch (which) {
    case 0:  *val = (cmsInt32Number) TabKeysIT8[i].sy; return TabKeysIT8[i].id;
    case 1:  *val = (cmsInt32Number) TabKeysCUBE[i].sy; return TabKeysCUBE[i].id;
    case 2:  *val = (cmsInt32Number) PredefinedProperties[i].as; return PredefinedProperties[i].id;
    default: return PredefinedSampleID[i];
    }
}

/* BinSrchKey over TabKeysIT8 (cube == 0) or TabKeysCUBE (cube != 0). */
cmsInt32Number ref_BinSrchKey(const char* id, cmsInt32Number cube)
{
    if (cube)
        return (cmsInt32Number) BinSrchKey(id, (int) NUMKEYS_CUBE, TabKeysCUBE);
    return (cmsInt32Number) BinSrchKey(id, (int) NUMKEYS_IT8, TabKeysIT8);
}

/* cgats-charclass-strings: character classes, isabsolutepath, BuildAbsolutePath, NoMeta, atoi and satoi for
 * lcms-diff/tests/cgats_strings.rs. */
cmsInt32Number ref_isseparator(cmsInt32Number c) { return (cmsInt32Number) isseparator((int) c); }
cmsInt32Number ref_ismiddle(cmsInt32Number c) { return (cmsInt32Number) ismiddle((int) c); }
cmsInt32Number ref_isidchar(cmsInt32Number c) { return (cmsInt32Number) isidchar((int) c); }
cmsInt32Number ref_isfirstidchar(cmsInt32Number c) { return (cmsInt32Number) isfirstidchar((int) c); }
cmsInt32Number ref_isabsolutepath(const char* path) { return (cmsInt32Number) isabsolutepath(path); }
const char* ref_NoMeta(const char* str) { return NoMeta(str); }
cmsInt32Number ref_atoi(const char* b) { return (cmsInt32Number) atoi(b); }
cmsInt32Number ref_satoi(const char* b) { return (cmsInt32Number) satoi(b); }
cmsInt32Number ref_BuildAbsolutePath(const char* rel, const char* base, char* buffer, cmsUInt32Number MaxLen)
{
    return (cmsInt32Number) BuildAbsolutePath(rel, base, buffer, MaxLen);
}

/* cgats-keylist: drives AddToList, IsAvailableOnList, AddAvailableProperty and AddAvailableSampleID on a fresh
 * it8 for lcms-diff/tests/cgats_keylist.rs, and dumps the resulting lists in Next order with NextSubkey positions. */
static int kl_index(KEYVALUE* head, KEYVALUE* p)
{
    int i = 0;
    for (; head != NULL; head = head->Next, i++) if (head == p) return i;
    return -1;
}

void* ref_kl_new(void)
{
    cmsIT8* it8 = (cmsIT8*) calloc(1, sizeof(cmsIT8));
    FILECTX* f = (FILECTX*) calloc(1, sizeof(FILECTX));
    it8->FileStack[0] = f;
    return it8;
}

void ref_kl_free(void* h)
{
    cmsIT8* it8 = (cmsIT8*) h;
    free(it8->FileStack[0]);
    free(it8);
}

/* op 0 = IsAvailableOnList, 1 = AddToList, 2 = AddAvailableProperty / AddAvailableSampleID. Returns found (op 0) or node index (>= 0, -1 on error) for adds. *last receives the LastPtr index (-2 NULL). */
cmsInt32Number ref_kl_op(void* h, cmsInt32Number list_sel, cmsInt32Number op, const char* key, const char* subkey,
                         const char* value, cmsInt32Number mode, cmsInt32Number* last)
{
    cmsIT8* it8 = (cmsIT8*) h;
    KEYVALUE** head = list_sel == 0 ? &it8->ValidKeywords : &it8->ValidSampleID;
    KEYVALUE* p = NULL;
    if (op == 0) {
        cmsBool r = IsAvailableOnList(*head, key, subkey, &p);
        *last = p == NULL ? -2 : kl_index(*head, p);
        return (cmsInt32Number) r;
    }
    if (op == 1) p = AddToList(it8, head, key, subkey, value, (WRITEMODE) mode);
    else if (list_sel == 0) p = AddAvailableProperty(it8, key, (WRITEMODE) mode);
    else p = AddAvailableSampleID(it8, key);
    *last = (cmsInt32Number) it8->sy;
    return p == NULL ? -1 : kl_index(*head, p);
}

/* Node i of the list in Next order: returns 0 when absent. Strings may be NULL (reported as empty + flag). */
cmsInt32Number ref_kl_node(void* h, cmsInt32Number list_sel, cmsInt32Number i, const char** kw, const char** sub,
                           const char** val, cmsInt32Number* mode, cmsInt32Number* next_sub)
{
    cmsIT8* it8 = (cmsIT8*) h;
    KEYVALUE* head = list_sel == 0 ? it8->ValidKeywords : it8->ValidSampleID;
    KEYVALUE* p = head;
    int k;
    for (k = 0; p != NULL && k < i; k++) p = p->Next;
    if (p == NULL) return 0;
    *kw = p->Keyword; *sub = p->Subkey; *val = p->Value; *mode = (cmsInt32Number) p->WriteAs;
    *next_sub = p->NextSubkey == NULL ? -1 : kl_index(head, p->NextSubkey);
    return 1;
}

/* cgats-lexer: drives InSymbol on a memory source and records every token. Includes use real fopen (the Rust
 * side reads the same files). The last SynError text is captured through the global log handler. */
static char lex_last_err[2048];
static void lex_log(cmsContext c, cmsUInt32Number code, const char* text)
{
    (void) c; (void) code;
    strncpy(lex_last_err, text, sizeof(lex_last_err) - 1);
    lex_last_err[sizeof(lex_last_err) - 1] = 0;
}

static void lex_hex(char* out, size_t cap, size_t* n, const char* s)
{
    for (; *s; s++) *n += (size_t) snprintf(out + *n, cap - *n, "%02x", (unsigned char) *s);
}

/* Returns the number of bytes written to out (token lines then "ERR:<text>" if an error was logged). */
cmsInt32Number ref_lex_trace(const char* src, cmsInt32Number cube, const char* fname, cmsInt32Number maxtok,
                             char* out, cmsInt32Number cap)
{
    cmsIT8* it8 = (cmsIT8*) cmsIT8Alloc(NULL);
    size_t n = 0;
    int i;
    lex_last_err[0] = 0;
    cmsSetLogErrorHandler(lex_log);
    it8->Source = src;
    it8->IsCUBE = cube;
    strncpy(it8->FileStack[0]->FileName, fname, cmsMAX_PATH - 1);
    out[0] = 0;
    for (i = 0; i < maxtok; i++) {
        unsigned long long bits;
        cmsFloat64Number d;
        InSymbol(it8);
        d = it8->dnum;
        memcpy(&bits, &d, 8);
        n += (size_t) snprintf(out + n, cap - n, "%d %d %llx %d %d id=", (int) it8->sy, it8->inum, bits,
                               it8->lineno, it8->IncludeSP);
        lex_hex(out, cap, &n, StringPtr(it8->id));
        n += (size_t) snprintf(out + n, cap - n, " str=");
        lex_hex(out, cap, &n, StringPtr(it8->str));
        n += (size_t) snprintf(out + n, cap - n, " ch=%d\n", it8->ch);
        if (it8->sy == SEOF || it8->sy == SSYNERROR) break;
    }
    n += (size_t) snprintf(out + n, cap - n, "ERR:%s", lex_last_err);
    while (it8->IncludeSP > 0) { fclose(it8->FileStack[it8->IncludeSP]->Stream); it8->IncludeSP--; }
    cmsIT8Free(it8);
    cmsSetLogErrorHandler(NULL);
    return (cmsInt32Number) n;
}

/* GetVal with a prepared state. out must hold max+1 bytes. Returns the GetVal result; *err gets the log text. */
cmsInt32Number ref_GetVal(cmsInt32Number sy, cmsInt32Number inum, cmsFloat64Number dnum, const char* id,
                          const char* str, const char* fmt, cmsUInt32Number max, char* out, char* err)
{
    cmsIT8* it8 = (cmsIT8*) cmsIT8Alloc(NULL);
    cmsBool r;
    lex_last_err[0] = 0;
    cmsSetLogErrorHandler(lex_log);
    it8->sy = (SYMBOL) sy; it8->inum = inum; it8->dnum = dnum;
    StringClear(it8->id); StringCat(it8->id, id);
    StringClear(it8->str); StringCat(it8->str, str);
    strncpy(it8->DoubleFormatter, fmt, sizeof(it8->DoubleFormatter) - 1);
    strncpy(it8->FileStack[0]->FileName, "f", cmsMAX_PATH - 1);
    memset(out, 'Z', max + 1);
    r = GetVal(it8, out, max, "bad value");
    strcpy(err, lex_last_err);
    cmsIT8Free(it8);
    cmsSetLogErrorHandler(NULL);
    return r;
}

/* GetTable with nTable / TablesCount set; returns the index, *err the log text. */
cmsInt32Number ref_GetTable(cmsUInt32Number nTable, cmsInt32Number* sy, char* err)
{
    cmsIT8* it8 = (cmsIT8*) cmsIT8Alloc(NULL);
    TABLE* t;
    cmsInt32Number idx;
    lex_last_err[0] = 0;
    cmsSetLogErrorHandler(lex_log);
    it8->nTable = nTable;
    strncpy(it8->FileStack[0]->FileName, "g", cmsMAX_PATH - 1);
    t = GetTable(it8);
    idx = (cmsInt32Number) (t - it8->Tab);
    *sy = (cmsInt32Number) it8->sy;
    strcpy(err, lex_last_err);
    cmsIT8Free(it8);
    cmsSetLogErrorHandler(NULL);
    return idx;
}

/* cgats-container-api: drives the public container API (cmsIT8*) and the static AllocateDataFormat / GetDataFormat
 * for lcms-diff/tests/cgats_api.rs. The log handler installed here records every SynError text until it is taken. */
void* ref_api_new(void)
{
    lex_last_err[0] = 0;
    cmsSetLogErrorHandler(lex_log);
    return cmsIT8Alloc(NULL);
}

void ref_api_free(void* h)
{
    cmsIT8Free((cmsHANDLE) h);
    cmsSetLogErrorHandler(NULL);
}

/* Copies and clears the logged SynError text. Returns its length. */
cmsInt32Number ref_api_take_err(char* out, cmsInt32Number cap)
{
    snprintf(out, (size_t) cap, "%s", lex_last_err);
    lex_last_err[0] = 0;
    return (cmsInt32Number) strlen(out);
}

cmsInt32Number ref_api_sy(void* h) { return (cmsInt32Number) ((cmsIT8*) h)->sy; }
cmsInt32Number ref_api_ntables(void* h) { return (cmsInt32Number) ((cmsIT8*) h)->TablesCount; }

cmsInt32Number ref_api_alloc_df(void* h) { return (cmsInt32Number) AllocateDataFormat((cmsIT8*) h); }

/* Returns 1 when DataFormat is allocated; *n_samples receives nSamples of the current table. */
cmsInt32Number ref_api_df_info(void* h, cmsInt32Number* n_samples)
{
    cmsIT8* it8 = (cmsIT8*) h;
    TABLE* t = GetTable(it8);
    *n_samples = (cmsInt32Number) t->nSamples;
    return t->DataFormat != NULL;
}

/* GetDataFormat(n) for in-range n only (0..=nSamples). Other n give NULL, where C would read past the array. */
const char* ref_api_get_df(void* h, cmsInt32Number n)
{
    cmsIT8* it8 = (cmsIT8*) h;
    TABLE* t = GetTable(it8);
    if (t->DataFormat == NULL || n < 0 || n > t->nSamples) return NULL;
    return GetDataFormat(it8, (int) n);
}

/* cgats-dataset: satob (static), the enumerations as flat lists, and the table state, for
 * lcms-diff/tests/cgats_dataset.rs. The list shims copy the C pointers (NULL allowed) into out[0..n), at most cap. */
const char* ref_satob(const char* v) { return satob(v); }

cmsInt32Number ref_enum_df(void* h, const char** out, cmsInt32Number cap, cmsInt32Number* present)
{
    char** names = NULL;
    cmsInt32Number n = (cmsInt32Number) cmsIT8EnumDataFormat((cmsHANDLE) h, &names);
    cmsInt32Number i;
    *present = names != NULL;
    for (i = 0; names != NULL && i < n && i < cap; i++) out[i] = names[i];
    return n;
}

cmsInt32Number ref_enum_props(void* h, const char** out, cmsInt32Number cap)
{
    char** props = NULL;
    cmsUInt32Number n = cmsIT8EnumProperties((cmsHANDLE) h, &props);
    cmsUInt32Number i;
    for (i = 0; i < n && (cmsInt32Number) i < cap; i++) out[i] = props[i];
    return (cmsInt32Number) n;
}

cmsInt32Number ref_enum_multi(void* h, const char* prop, const char** out, cmsInt32Number cap)
{
    const char** subs = NULL;
    cmsUInt32Number n = cmsIT8EnumPropertyMulti((cmsHANDLE) h, prop, &subs);
    cmsUInt32Number i;
    for (i = 0; i < n && (cmsInt32Number) i < cap; i++) out[i] = subs[i];
    return (cmsInt32Number) n;
}

/* v[0..7) = nTable, SampleID, nSamples, nPatches, DataFormat != NULL, Data != NULL, TablesCount. */
void ref_ds_info(void* h, cmsInt32Number* v)
{
    cmsIT8* it8 = (cmsIT8*) h;
    TABLE* t = &it8->Tab[it8->nTable];
    v[0] = (cmsInt32Number) it8->nTable;
    v[1] = (cmsInt32Number) t->SampleID;
    v[2] = (cmsInt32Number) t->nSamples;
    v[3] = (cmsInt32Number) t->nPatches;
    v[4] = t->DataFormat != NULL;
    v[5] = t->Data != NULL;
    v[6] = (cmsInt32Number) it8->TablesCount;
}

/* cgats-parser: IsMyBlock and a full dump of the state cmsIT8LoadFromMem builds, for tests/cgats_parser.rs. */
cmsInt32Number ref_IsMyBlock(const cmsUInt8Number* b, cmsUInt32Number n) { return (cmsInt32Number) IsMyBlock(b, n); }

typedef struct { char* p; size_t n, cap; } dumpbuf;

static void dput(dumpbuf* d, const char* s, size_t len)
{
    if (d->n + len + 1 > d->cap) {
        d->cap = (d->n + len + 1) * 2;
        d->p = (char*) realloc(d->p, d->cap);
    }
    memcpy(d->p + d->n, s, len);
    d->n += len;
    d->p[d->n] = 0;
}

static void dfmt(dumpbuf* d, const char* fmt, long v)
{
    char tmp[64];
    snprintf(tmp, sizeof(tmp), fmt, v);
    dput(d, tmp, strlen(tmp));
}

static void dstr(dumpbuf* d, const char* s)
{
    const char* q;
    if (s == NULL) { dput(d, "NULL", 4); return; }
    dput(d, "\"", 1);
    for (q = s; *q; q++) {
        unsigned char c = (unsigned char) *q;
        if (c >= 32 && c < 127 && c != '"' && c != '\\') dput(d, (const char*) &c, 1);
        else { char tmp[8]; snprintf(tmp, sizeof(tmp), "\\x%02x", c); dput(d, tmp, 4); }
    }
    dput(d, "\"", 1);
}

static void dlist(dumpbuf* d, KEYVALUE* p)
{
    for (; p != NULL; p = p->Next) {
        dput(d, "(", 1); dstr(d, p->Keyword); dput(d, ",", 1); dstr(d, p->Subkey); dput(d, ",", 1);
        dstr(d, p->Value); dfmt(d, ",%ld)", (long) p->WriteAs);
    }
    dput(d, "\n", 1);
}

/* Returns a malloc'd dump, or NULL when the load failed. The SynError text stays available to ref_api_take_err. */
char* ref_parse_dump(const char* data, cmsUInt32Number len)
{
    dumpbuf d = { NULL, 0, 0 };
    cmsIT8* it8;
    cmsUInt32Number j;
    int r, c;

    lex_last_err[0] = 0;
    cmsSetLogErrorHandler(lex_log);
    it8 = (cmsIT8*) cmsIT8LoadFromMem(NULL, data, len);
    cmsSetLogErrorHandler(NULL);
    if (it8 == NULL) return NULL;

    dput(&d, "", 0);
    dfmt(&d, "tables %ld ", (long) it8->TablesCount); dfmt(&d, "cur %ld ", (long) it8->nTable);
    dfmt(&d, "sy %ld\n", (long) it8->sy);
    dput(&d, "VK ", 3); dlist(&d, it8->ValidKeywords);
    dput(&d, "VS ", 3); dlist(&d, it8->ValidSampleID);
    for (j = 0; j < it8->TablesCount; j++) {
        TABLE* t = it8->Tab + j;
        dfmt(&d, "T %ld ", (long) j); dstr(&d, t->SheetType);
        dfmt(&d, " ns=%ld", (long) t->nSamples); dfmt(&d, " np=%ld", (long) t->nPatches);
        dfmt(&d, " sid=%ld\n", (long) t->SampleID);
        dput(&d, "H ", 2); dlist(&d, t->HeaderList);
        dput(&d, "DF ", 3);
        if (t->DataFormat == NULL) dput(&d, "NULL", 4);
        else for (c = 0; c < t->nSamples; c++) { dstr(&d, t->DataFormat[c]); dput(&d, " ", 1); }
        dput(&d, "\nD ", 3);
        if (t->Data == NULL) dput(&d, "NULL", 4);
        else for (r = 0; r < t->nPatches; r++) for (c = 0; c < t->nSamples; c++) {
            dstr(&d, t->Data[r * t->nSamples + c]); dput(&d, " ", 1);
        }
        dput(&d, "\n", 1);
    }
    cmsIT8Free(it8);
    return d.p;
}

void ref_parse_free(char* p) { free(p); }
