#include "cups3_shim.h"

#include <cups/cups.h>
#include <cups/dnssd.h>
#include <cups/http.h>
#include <cups/ipp.h>
#include <cups/pwg.h>
#include <cups/raster.h>

#include <arpa/inet.h>
#include <ctype.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <time.h>
#include <unistd.h>

static char *xstrdup(const char *s) {
    if (!s) {
        return NULL;
    }
    return strdup(s);
}

static void set_err(char *err_buf, size_t err_buf_len, const char *msg) {
    if (!err_buf || err_buf_len == 0) {
        return;
    }
    snprintf(err_buf, err_buf_len, "%s", msg ? msg : "Unknown error");
}

static long long now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000LL + (long long)(ts.tv_nsec / 1000000LL);
}

const char *imprint_cups_version(void) {
    static char ver_buf[32];
    snprintf(
        ver_buf,
        sizeof(ver_buf),
        "%d.%d.%d",
        CUPS_VERSION_MAJOR,
        CUPS_VERSION_MINOR,
        CUPS_VERSION_PATCH
    );
    return ver_buf;
}

/* ---------- DNS-SD Discovery ---------- */

typedef struct {
    char *name;
    char *regtype;
    char *domain;
    uint32_t if_index;
} PendingService;

typedef struct {
    char *name;
    char *regtype;
    char *domain;
    char *host;
    int port;
    char *uri;
    char *resource;
    char *make_and_model;
    char *uuid;
    char *location;
    char *admin_url;
    char *pdl;
    int supports_color;
    int supports_duplex;
    int is_ipps;
} ResolvedRecord;

typedef struct {
    pthread_mutex_t mutex;
    PendingService *seen;
    size_t seen_count;
    size_t seen_cap;

    PendingService *pending;
    size_t pending_count;
    size_t pending_cap;

    ResolvedRecord *resolved;
    size_t resolved_count;
    size_t resolved_cap;

    size_t active_resolves;
    long long last_event_ms;
    char last_error[256];
} DiscoveryCtx;

static void free_pending_service(PendingService *p) {
    free(p->name);
    free(p->regtype);
    free(p->domain);
}

static void free_resolved_record(ResolvedRecord *r) {
    free(r->name);
    free(r->regtype);
    free(r->domain);
    free(r->host);
    free(r->uri);
    free(r->resource);
    free(r->make_and_model);
    free(r->uuid);
    free(r->location);
    free(r->admin_url);
    free(r->pdl);
}

static bool same_service_key(const PendingService *a, const char *name, const char *regtype, const char *domain) {
    if (!a->name || !a->regtype || !a->domain) {
        return false;
    }
    return strcasecmp(a->name, name) == 0 &&
           strcasecmp(a->regtype, regtype) == 0 &&
           strcasecmp(a->domain, domain) == 0;
}

static void dnssd_error_cb(void *cb_data, const char *message) {
    DiscoveryCtx *ctx = (DiscoveryCtx *)cb_data;
    if (!ctx || !message) {
        return;
    }
    pthread_mutex_lock(&ctx->mutex);
    snprintf(ctx->last_error, sizeof(ctx->last_error), "%s", message);
    pthread_mutex_unlock(&ctx->mutex);
}

static void dnssd_browse_cb(
    cups_dnssd_browse_t *browse,
    void *cb_data,
    cups_dnssd_flags_t flags,
    uint32_t if_index,
    const char *name,
    const char *regtype,
    const char *domain
) {
    (void)browse;
    DiscoveryCtx *ctx = (DiscoveryCtx *)cb_data;
    if (!ctx || !name || !regtype || !domain) {
        return;
    }
    if ((flags & CUPS_DNSSD_FLAGS_ADD) == 0) {
        return;
    }

    pthread_mutex_lock(&ctx->mutex);
    ctx->last_event_ms = now_ms();

    for (size_t i = 0; i < ctx->seen_count; i++) {
        if (same_service_key(&ctx->seen[i], name, regtype, domain)) {
            pthread_mutex_unlock(&ctx->mutex);
            return;
        }
    }

    if (ctx->seen_count == ctx->seen_cap) {
        size_t new_cap = ctx->seen_cap ? ctx->seen_cap * 2 : 16;
        PendingService *arr = realloc(ctx->seen, new_cap * sizeof(PendingService));
        if (!arr) {
            pthread_mutex_unlock(&ctx->mutex);
            return;
        }
        ctx->seen = arr;
        ctx->seen_cap = new_cap;
    }
    ctx->seen[ctx->seen_count].name = xstrdup(name);
    ctx->seen[ctx->seen_count].regtype = xstrdup(regtype);
    ctx->seen[ctx->seen_count].domain = xstrdup(domain);
    ctx->seen[ctx->seen_count].if_index = if_index;
    ctx->seen_count++;

    if (ctx->pending_count == ctx->pending_cap) {
        size_t new_cap = ctx->pending_cap ? ctx->pending_cap * 2 : 16;
        PendingService *arr = realloc(ctx->pending, new_cap * sizeof(PendingService));
        if (!arr) {
            pthread_mutex_unlock(&ctx->mutex);
            return;
        }
        ctx->pending = arr;
        ctx->pending_cap = new_cap;
    }
    ctx->pending[ctx->pending_count].name = xstrdup(name);
    ctx->pending[ctx->pending_count].regtype = xstrdup(regtype);
    ctx->pending[ctx->pending_count].domain = xstrdup(domain);
    ctx->pending[ctx->pending_count].if_index = if_index;
    ctx->pending_count++;

    pthread_mutex_unlock(&ctx->mutex);
}

typedef struct {
    DiscoveryCtx *ctx;
    char *name;
    char *regtype;
    char *domain;
    bool completed;
} ResolveJobData;

static void strip_trailing_dot(char *s) {
    if (!s) {
        return;
    }
    size_t len = strlen(s);
    if (len > 1 && s[len - 1] == '.') {
        s[len - 1] = '\0';
    }
}

static void dnssd_resolve_cb(
    cups_dnssd_resolve_t *res,
    void *cb_data,
    cups_dnssd_flags_t flags,
    uint32_t if_index,
    const char *fullname,
    const char *host,
    uint16_t port,
    size_t num_txt,
    cups_option_t *txt
) {
    (void)res;
    (void)if_index;
    (void)fullname;
    ResolveJobData *job = (ResolveJobData *)cb_data;
    if (!job || !job->ctx) {
        return;
    }
    DiscoveryCtx *ctx = job->ctx;

    pthread_mutex_lock(&ctx->mutex);
    ctx->last_event_ms = now_ms();

    if (!job->completed) {
        job->completed = true;
        if (ctx->active_resolves > 0) {
            ctx->active_resolves--;
        }
    }

    if ((flags & CUPS_DNSSD_FLAGS_ERROR) == 0 && host && host[0] && port > 0) {
        char host_clean[512];
        snprintf(host_clean, sizeof(host_clean), "%s", host);
        strip_trailing_dot(host_clean);

        const char *rp = cupsGetOption("rp", num_txt, txt);
        char resource[512];
        if (rp && rp[0]) {
            if (rp[0] == '/') {
                snprintf(resource, sizeof(resource), "%s", rp);
            } else {
                snprintf(resource, sizeof(resource), "/%s", rp);
            }
        } else {
            snprintf(resource, sizeof(resource), "/ipp/print");
        }

        bool is_ipps = strstr(job->regtype ? job->regtype : "", "_ipps.") != NULL;
        const char *scheme = is_ipps ? "ipps" : "ipp";
        char uri_buf[1024];
        uri_buf[0] = '\0';
        httpAssembleURI(
            HTTP_URI_CODING_ALL,
            uri_buf,
            sizeof(uri_buf),
            scheme,
            NULL,
            host_clean,
            (int)port,
            resource
        );

        const char *ty = cupsGetOption("ty", num_txt, txt);
        const char *product = cupsGetOption("product", num_txt, txt);
        const char *uuid = cupsGetOption("UUID", num_txt, txt);
        if (!uuid || !uuid[0]) {
            uuid = cupsGetOption("uuid", num_txt, txt);
        }
        const char *note = cupsGetOption("note", num_txt, txt);
        const char *adminurl = cupsGetOption("adminurl", num_txt, txt);
        const char *pdl = cupsGetOption("pdl", num_txt, txt);
        const char *color = cupsGetOption("Color", num_txt, txt);
        const char *duplex = cupsGetOption("Duplex", num_txt, txt);

        if (ctx->resolved_count == ctx->resolved_cap) {
            size_t new_cap = ctx->resolved_cap ? ctx->resolved_cap * 2 : 16;
            ResolvedRecord *arr = realloc(ctx->resolved, new_cap * sizeof(ResolvedRecord));
            if (arr) {
                ctx->resolved = arr;
                ctx->resolved_cap = new_cap;
            }
        }
        if (ctx->resolved_count < ctx->resolved_cap) {
            ResolvedRecord *rec = &ctx->resolved[ctx->resolved_count++];
            memset(rec, 0, sizeof(*rec));
            rec->name = xstrdup(job->name);
            rec->regtype = xstrdup(job->regtype);
            rec->domain = xstrdup(job->domain);
            rec->host = xstrdup(host_clean);
            rec->port = (int)port;
            rec->uri = xstrdup(uri_buf);
            rec->resource = xstrdup(resource);
            rec->make_and_model = xstrdup(ty && ty[0] ? ty : (product && product[0] ? product : NULL));
            rec->uuid = xstrdup(uuid && uuid[0] ? uuid : NULL);
            rec->location = xstrdup(note && note[0] ? note : NULL);
            rec->admin_url = xstrdup(adminurl && adminurl[0] ? adminurl : NULL);
            rec->pdl = xstrdup(pdl && pdl[0] ? pdl : NULL);
            rec->supports_color = (color && (color[0] == 'T' || color[0] == 't' || color[0] == '1')) ? 1 : 0;
            rec->supports_duplex = (duplex && (duplex[0] == 'T' || duplex[0] == 't' || duplex[0] == '1')) ? 1 : 0;
            rec->is_ipps = is_ipps ? 1 : 0;
        }
    }

    pthread_mutex_unlock(&ctx->mutex);
}

static bool same_printer_identity(const ImprintDiscoveredPrinter *a, const ResolvedRecord *b) {
    if (a->uuid && b->uuid && a->uuid[0] && b->uuid[0]) {
        return strcasecmp(a->uuid, b->uuid) == 0;
    }
    if (a->host && b->host && a->name && b->name) {
        return strcasecmp(a->host, b->host) == 0 && strcasecmp(a->name, b->name) == 0;
    }
    return false;
}

static void fill_missing_str(char **dst, const char *src) {
    if ((!*dst || !(*dst)[0]) && src && src[0]) {
        free(*dst);
        *dst = xstrdup(src);
    }
}

int imprint_discover_printers(
    int timeout_ms,
    ImprintDiscoveredList *out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!out) {
        set_err(err_buf, err_buf_len, "Output pointer is NULL");
        return -1;
    }
    memset(out, 0, sizeof(*out));

    if (timeout_ms <= 0) {
        timeout_ms = 5000;
    }

    DiscoveryCtx ctx;
    memset(&ctx, 0, sizeof(ctx));
    pthread_mutex_init(&ctx.mutex, NULL);
    ctx.last_event_ms = now_ms();

    cups_dnssd_t *dnssd = cupsDNSSDNew(dnssd_error_cb, &ctx);
    if (!dnssd) {
        set_err(err_buf, err_buf_len, ctx.last_error[0] ? ctx.last_error : "Failed to initialize DNS-SD context (is Avahi running?)");
        pthread_mutex_destroy(&ctx.mutex);
        return -1;
    }

    cups_dnssd_browse_t *browse_ipps = cupsDNSSDBrowseNew(dnssd, CUPS_DNSSD_IF_INDEX_ANY, "_ipps._tcp", NULL, dnssd_browse_cb, &ctx);
    cups_dnssd_browse_t *browse_ipp = cupsDNSSDBrowseNew(dnssd, CUPS_DNSSD_IF_INDEX_ANY, "_ipp._tcp", NULL, dnssd_browse_cb, &ctx);

    if (!browse_ipps && !browse_ipp) {
        set_err(err_buf, err_buf_len, ctx.last_error[0] ? ctx.last_error : "Failed to start IPP/IPPS DNS-SD browsers");
        cupsDNSSDDelete(dnssd);
        pthread_mutex_destroy(&ctx.mutex);
        return -1;
    }

    cups_dnssd_resolve_t **resolve_handles = NULL;
    ResolveJobData **resolve_jobs = NULL;
    size_t resolve_count = 0;
    size_t resolve_cap = 0;

    long long start_ms = now_ms();
    long long deadline_ms = start_ms + timeout_ms;

    while (now_ms() < deadline_ms) {
        /* Drain pending resolves under lock, then invoke cupsDNSSDResolveNew outside lock */
        PendingService *batch = NULL;
        size_t batch_count = 0;

        pthread_mutex_lock(&ctx.mutex);
        if (ctx.pending_count > 0) {
            batch = ctx.pending;
            batch_count = ctx.pending_count;
            ctx.pending = NULL;
            ctx.pending_count = 0;
            ctx.pending_cap = 0;
        }
        pthread_mutex_unlock(&ctx.mutex);

        for (size_t i = 0; i < batch_count; i++) {
            ResolveJobData *job = calloc(1, sizeof(ResolveJobData));
            if (job) {
                job->ctx = &ctx;
                job->name = xstrdup(batch[i].name);
                job->regtype = xstrdup(batch[i].regtype);
                job->domain = xstrdup(batch[i].domain);

                pthread_mutex_lock(&ctx.mutex);
                ctx.active_resolves++;
                pthread_mutex_unlock(&ctx.mutex);

                cups_dnssd_resolve_t *res = cupsDNSSDResolveNew(
                    dnssd,
                    CUPS_DNSSD_IF_INDEX_ANY,
                    batch[i].name,
                    batch[i].regtype,
                    batch[i].domain,
                    dnssd_resolve_cb,
                    job
                );
                if (res) {
                    if (resolve_count == resolve_cap) {
                        size_t new_cap = resolve_cap ? resolve_cap * 2 : 16;
                        cups_dnssd_resolve_t **new_h = realloc(resolve_handles, new_cap * sizeof(cups_dnssd_resolve_t *));
                        ResolveJobData **new_j = realloc(resolve_jobs, new_cap * sizeof(ResolveJobData *));
                        if (new_h && new_j) {
                            resolve_handles = new_h;
                            resolve_jobs = new_j;
                            resolve_cap = new_cap;
                        }
                    }
                    if (resolve_count < resolve_cap) {
                        resolve_handles[resolve_count] = res;
                        resolve_jobs[resolve_count] = job;
                        resolve_count++;
                    } else {
                        cupsDNSSDResolveDelete(res);
                        free(job->name);
                        free(job->regtype);
                        free(job->domain);
                        free(job);
                    }
                } else {
                    pthread_mutex_lock(&ctx.mutex);
                    if (ctx.active_resolves > 0) {
                        ctx.active_resolves--;
                    }
                    pthread_mutex_unlock(&ctx.mutex);
                    free(job->name);
                    free(job->regtype);
                    free(job->domain);
                    free(job);
                }
            }
            free_pending_service(&batch[i]);
        }
        free(batch);

        usleep(50000);

        long long now = now_ms();
        pthread_mutex_lock(&ctx.mutex);
        size_t active = ctx.active_resolves;
        size_t pending = ctx.pending_count;
        long long idle_ms = now - ctx.last_event_ms;
        size_t resolved_n = ctx.resolved_count;
        pthread_mutex_unlock(&ctx.mutex);

        if ((now - start_ms) >= 800 && active == 0 && pending == 0 && resolved_n > 0 && idle_ms >= 500) {
            break;
        }
    }

    for (size_t i = 0; i < resolve_count; i++) {
        cupsDNSSDResolveDelete(resolve_handles[i]);
    }
    if (browse_ipps) {
        cupsDNSSDBrowseDelete(browse_ipps);
    }
    if (browse_ipp) {
        cupsDNSSDBrowseDelete(browse_ipp);
    }
    cupsDNSSDDelete(dnssd);

    for (size_t i = 0; i < resolve_count; i++) {
        free(resolve_jobs[i]->name);
        free(resolve_jobs[i]->regtype);
        free(resolve_jobs[i]->domain);
        free(resolve_jobs[i]);
    }
    free(resolve_jobs);
    free(resolve_handles);

    /* Deduplicate resolved records by UUID or (host, name), preferring ipps:// */
    ImprintDiscoveredPrinter *items = NULL;
    size_t count = 0;
    size_t cap = 0;

    for (size_t i = 0; i < ctx.resolved_count; i++) {
        const ResolvedRecord *rec = &ctx.resolved[i];
        ImprintDiscoveredPrinter *existing = NULL;

        for (size_t j = 0; j < count; j++) {
            if (same_printer_identity(&items[j], rec)) {
                existing = &items[j];
                break;
            }
        }

        if (!existing) {
            if (count == cap) {
                size_t new_cap = cap ? cap * 2 : 8;
                ImprintDiscoveredPrinter *arr = realloc(items, new_cap * sizeof(ImprintDiscoveredPrinter));
                if (!arr) {
                    continue;
                }
                items = arr;
                cap = new_cap;
            }
            ImprintDiscoveredPrinter *dst = &items[count++];
            memset(dst, 0, sizeof(*dst));
            dst->name = xstrdup(rec->name);
            dst->uri = xstrdup(rec->uri);
            dst->fallback_uri = NULL;
            dst->host = xstrdup(rec->host);
            dst->port = rec->port;
            dst->resource = xstrdup(rec->resource);
            dst->make_and_model = xstrdup(rec->make_and_model);
            dst->uuid = xstrdup(rec->uuid);
            dst->location = xstrdup(rec->location);
            dst->admin_url = xstrdup(rec->admin_url);
            dst->pdl = xstrdup(rec->pdl);
            dst->supports_color = rec->supports_color;
            dst->supports_duplex = rec->supports_duplex;
            dst->is_ipps = rec->is_ipps;
        } else {
            if (rec->is_ipps && !existing->is_ipps) {
                free(existing->fallback_uri);
                existing->fallback_uri = existing->uri;
                existing->uri = xstrdup(rec->uri);
                existing->port = rec->port;
                existing->is_ipps = 1;
            } else if (!rec->is_ipps && existing->is_ipps && !existing->fallback_uri) {
                existing->fallback_uri = xstrdup(rec->uri);
            }
            fill_missing_str(&existing->make_and_model, rec->make_and_model);
            fill_missing_str(&existing->uuid, rec->uuid);
            fill_missing_str(&existing->location, rec->location);
            fill_missing_str(&existing->admin_url, rec->admin_url);
            fill_missing_str(&existing->pdl, rec->pdl);
            if (rec->supports_color) {
                existing->supports_color = 1;
            }
            if (rec->supports_duplex) {
                existing->supports_duplex = 1;
            }
        }
    }

    for (size_t i = 0; i < ctx.seen_count; i++) {
        free_pending_service(&ctx.seen[i]);
    }
    free(ctx.seen);
    for (size_t i = 0; i < ctx.pending_count; i++) {
        free_pending_service(&ctx.pending[i]);
    }
    free(ctx.pending);
    for (size_t i = 0; i < ctx.resolved_count; i++) {
        free_resolved_record(&ctx.resolved[i]);
    }
    free(ctx.resolved);
    pthread_mutex_destroy(&ctx.mutex);

    out->items = items;
    out->count = count;
    return 0;
}

void imprint_free_discovered_list(ImprintDiscoveredList *list) {
    if (!list) {
        return;
    }
    for (size_t i = 0; i < list->count; i++) {
        ImprintDiscoveredPrinter *p = &list->items[i];
        free(p->name);
        free(p->uri);
        free(p->fallback_uri);
        free(p->host);
        free(p->resource);
        free(p->make_and_model);
        free(p->uuid);
        free(p->location);
        free(p->admin_url);
        free(p->pdl);
    }
    free(list->items);
    list->items = NULL;
    list->count = 0;
}

/* ---------- IPP Attribute Probing ---------- */

typedef struct {
    char *data;
    size_t len;
    size_t cap;
} StrBuf;

static void sb_append(StrBuf *sb, const char *s) {
    if (!s || !s[0]) {
        return;
    }
    size_t slen = strlen(s);
    size_t sep = sb->len > 0 ? 2 : 0; /* ", " */
    if (sb->len + sep + slen + 1 > sb->cap) {
        size_t new_cap = sb->cap ? sb->cap * 2 : 256;
        while (new_cap < sb->len + sep + slen + 1) {
            new_cap *= 2;
        }
        char *nb = realloc(sb->data, new_cap);
        if (!nb) {
            return;
        }
        sb->data = nb;
        sb->cap = new_cap;
    }
    if (sep) {
        memcpy(sb->data + sb->len, ", ", 2);
        sb->len += 2;
    }
    memcpy(sb->data + sb->len, s, slen);
    sb->len += slen;
    sb->data[sb->len] = '\0';
}

static char *sb_take(StrBuf *sb) {
    char *res = sb->data;
    sb->data = NULL;
    sb->len = 0;
    sb->cap = 0;
    return res;
}

static char *dup_attr_first_string(ipp_t *resp, const char *name) {
    ipp_attribute_t *attr = ippFindAttribute(resp, name, IPP_TAG_ZERO);
    if (!attr || ippGetCount(attr) == 0) {
        return NULL;
    }
    const char *val = ippGetString(attr, 0, NULL);
    if (val) {
        return xstrdup(val);
    }
    char buf[512];
    if (ippAttributeString(attr, buf, sizeof(buf)) > 0) {
        return xstrdup(buf);
    }
    return NULL;
}

static char *dup_attr_joined_strings(ipp_t *resp, const char *name) {
    ipp_attribute_t *attr = ippFindAttribute(resp, name, IPP_TAG_ZERO);
    if (!attr) {
        return NULL;
    }
    size_t n = ippGetCount(attr);
    StrBuf sb = {0};
    for (size_t i = 0; i < n; i++) {
        const char *val = ippGetString(attr, i, NULL);
        if (val) {
            sb_append(&sb, val);
        }
    }
    return sb_take(&sb);
}

static char *dup_attr_resolutions(ipp_t *resp, const char *name) {
    ipp_attribute_t *attr = ippFindAttribute(resp, name, IPP_TAG_ZERO);
    if (!attr) {
        return NULL;
    }
    size_t n = ippGetCount(attr);
    StrBuf sb = {0};
    for (size_t i = 0; i < n; i++) {
        int yres = 0;
        ipp_res_t units = IPP_RES_PER_INCH;
        int xres = ippGetResolution(attr, i, &yres, &units);
        if (xres > 0) {
            char buf[64];
            const char *unit_str = (units == IPP_RES_PER_CM) ? "dpcm" : "dpi";
            if (xres == yres || yres <= 0) {
                snprintf(buf, sizeof(buf), "%d%s", xres, unit_str);
            } else {
                snprintf(buf, sizeof(buf), "%dx%d%s", xres, yres, unit_str);
            }
            sb_append(&sb, buf);
        }
    }
    return sb_take(&sb);
}

static char *dup_attr_enums(ipp_t *resp, const char *name) {
    ipp_attribute_t *attr = ippFindAttribute(resp, name, IPP_TAG_ZERO);
    if (!attr) {
        return NULL;
    }
    size_t n = ippGetCount(attr);
    StrBuf sb = {0};
    for (size_t i = 0; i < n; i++) {
        int val = ippGetInteger(attr, i);
        const char *s = ippEnumString(name, val);
        if (s && s[0]) {
            sb_append(&sb, s);
        } else {
            char buf[32];
            snprintf(buf, sizeof(buf), "%d", val);
            sb_append(&sb, buf);
        }
    }
    return sb_take(&sb);
}

static bool ends_with_local(const char *host) {
    if (!host) {
        return false;
    }
    size_t len = strlen(host);
    if (len >= 6 && strcasecmp(host + len - 6, ".local") == 0) {
        return true;
    }
    if (len >= 7 && strcasecmp(host + len - 7, ".local.") == 0) {
        return true;
    }
    return false;
}

typedef struct {
    pthread_mutex_t mutex;
    char ipv4[INET_ADDRSTRLEN];
    char ipv6[INET6_ADDRSTRLEN];
    bool has_ipv4;
    bool has_ipv6;
} HostQueryCtx;

static void host_query_cb(
    cups_dnssd_query_t *query,
    void *cb_data,
    cups_dnssd_flags_t flags,
    uint32_t if_index,
    const char *fullname,
    uint16_t rrtype,
    const void *qdata,
    uint16_t qlen
) {
    (void)query;
    (void)if_index;
    (void)fullname;
    HostQueryCtx *qctx = (HostQueryCtx *)cb_data;
    if (!qctx || !qdata) {
        return;
    }
    if ((flags & CUPS_DNSSD_FLAGS_ADD) == 0 || (flags & CUPS_DNSSD_FLAGS_ERROR) != 0) {
        return;
    }

    pthread_mutex_lock(&qctx->mutex);
    if (rrtype == CUPS_DNSSD_RRTYPE_A && qlen == 4 && !qctx->has_ipv4) {
        if (inet_ntop(AF_INET, qdata, qctx->ipv4, sizeof(qctx->ipv4)) != NULL) {
            qctx->has_ipv4 = true;
        }
    } else if (rrtype == CUPS_DNSSD_RRTYPE_AAAA && qlen == 16 && !qctx->has_ipv6) {
        const uint8_t *b = (const uint8_t *)qdata;
        /* Skip link-local fe80:: addresses since URI lacks zone scope */
        if (!(b[0] == 0xfe && (b[1] & 0xc0) == 0x80)) {
            if (inet_ntop(AF_INET6, qdata, qctx->ipv6, sizeof(qctx->ipv6)) != NULL) {
                qctx->has_ipv6 = true;
            }
        }
    }
    pthread_mutex_unlock(&qctx->mutex);
}

static bool resolve_mdns_host(const char *host, int timeout_ms, char *ip_out, size_t ip_out_len) {
    if (!ends_with_local(host) || !ip_out || ip_out_len == 0) {
        return false;
    }

    char clean_host[512];
    snprintf(clean_host, sizeof(clean_host), "%s", host);
    strip_trailing_dot(clean_host);

    HostQueryCtx qctx;
    memset(&qctx, 0, sizeof(qctx));
    pthread_mutex_init(&qctx.mutex, NULL);

    cups_dnssd_t *dnssd = cupsDNSSDNew(NULL, NULL);
    if (!dnssd) {
        pthread_mutex_destroy(&qctx.mutex);
        return false;
    }

    cups_dnssd_query_t *qa = cupsDNSSDQueryNew(
        dnssd, CUPS_DNSSD_IF_INDEX_ANY, clean_host, CUPS_DNSSD_RRTYPE_A, host_query_cb, &qctx
    );
    cups_dnssd_query_t *qaaaa = cupsDNSSDQueryNew(
        dnssd, CUPS_DNSSD_IF_INDEX_ANY, clean_host, CUPS_DNSSD_RRTYPE_AAAA, host_query_cb, &qctx
    );

    if (!qa && !qaaaa) {
        cupsDNSSDDelete(dnssd);
        pthread_mutex_destroy(&qctx.mutex);
        return false;
    }

    long long start = now_ms();
    long long deadline = start + (timeout_ms > 0 ? timeout_ms : 1500);
    while (now_ms() < deadline) {
        usleep(25000);
        pthread_mutex_lock(&qctx.mutex);
        bool got_v4 = qctx.has_ipv4;
        bool got_v6 = qctx.has_ipv6;
        pthread_mutex_unlock(&qctx.mutex);

        if (got_v4) {
            break;
        }
        if (got_v6 && (now_ms() - start) >= 400) {
            break;
        }
    }

    if (qa) {
        cupsDNSSDQueryDelete(qa);
    }
    if (qaaaa) {
        cupsDNSSDQueryDelete(qaaaa);
    }
    cupsDNSSDDelete(dnssd);

    bool ok = false;
    pthread_mutex_lock(&qctx.mutex);
    if (qctx.has_ipv4) {
        snprintf(ip_out, ip_out_len, "%s", qctx.ipv4);
        ok = true;
    } else if (qctx.has_ipv6) {
        snprintf(ip_out, ip_out_len, "%s", qctx.ipv6);
        ok = true;
    }
    pthread_mutex_unlock(&qctx.mutex);

    pthread_mutex_destroy(&qctx.mutex);
    return ok;
}

static http_t *connect_uri_mdns_aware(
    const char *uri,
    int timeout_ms,
    char *host_out,
    size_t host_len,
    int *port_out,
    char *resource_out,
    size_t resource_len,
    char *connect_uri_out,
    size_t connect_uri_len
) {
    char scheme[32] = {0};
    char user[128] = {0};
    char host[256] = {0};
    int port = 631;
    char resource[512] = {0};

    snprintf(connect_uri_out, connect_uri_len, "%s", uri);

    if (httpSeparateURI(
            HTTP_URI_CODING_ALL,
            uri,
            scheme,
            sizeof(scheme),
            user,
            sizeof(user),
            host,
            sizeof(host),
            &port,
            resource,
            sizeof(resource)
        ) >= HTTP_URI_STATUS_OK) {
        if (ends_with_local(host)) {
            char ip_buf[128] = {0};
            if (resolve_mdns_host(host, 2500, ip_buf, sizeof(ip_buf))) {
                httpAssembleURI(
                    HTTP_URI_CODING_ALL,
                    connect_uri_out,
                    connect_uri_len,
                    scheme,
                    user[0] ? user : NULL,
                    ip_buf,
                    port,
                    resource[0] ? resource : "/ipp/print"
                );
            }
        }
    }

    http_t *http = httpConnectURI(
        connect_uri_out,
        host_out,
        host_len,
        port_out,
        resource_out,
        resource_len,
        true,
        timeout_ms,
        NULL,
        false
    );
    if (http && timeout_ms > 0) {
        /* httpConnectURI only bounds TCP connect; also bound HTTP reads/writes/flushes. */
        double timeout_sec = (double)timeout_ms / 1000.0;
        if (timeout_sec < 0.1) {
            timeout_sec = 0.1;
        }
        httpSetTimeout(http, timeout_sec, NULL, NULL);
    }
    return http;
}

static http_t *connect_uri_with_fallback(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    char *host_out,
    size_t host_len,
    int *port_out,
    char *resource_out,
    size_t resource_len,
    char *connect_uri_out,
    size_t connect_uri_len,
    const char **active_uri_out,
    char *err_buf,
    size_t err_buf_len
) {
    const char *active_uri = uri;
    http_t *http = connect_uri_mdns_aware(
        uri, timeout_ms, host_out, host_len, port_out, resource_out, resource_len, connect_uri_out, connect_uri_len
    );
    if (!http && fallback_uri && fallback_uri[0]) {
        active_uri = fallback_uri;
        http = connect_uri_mdns_aware(
            fallback_uri, timeout_ms, host_out, host_len, port_out, resource_out, resource_len, connect_uri_out, connect_uri_len
        );
    }
    if (!http) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : "Unable to connect to printer via IPP");
        return NULL;
    }
    if (active_uri_out) {
        *active_uri_out = active_uri;
    }
    return http;
}

static bool attr_contains_int(ipp_t *resp, const char *name, int target) {
    ipp_attribute_t *attr = ippFindAttribute(resp, name, IPP_TAG_INTEGER);
    if (!attr) {
        return false;
    }
    size_t n = ippGetCount(attr);
    for (size_t i = 0; i < n; i++) {
        if (ippGetInteger(attr, i) == target) {
            return true;
        }
    }
    return false;
}

static int extract_hardware_margin_mm100(
    ipp_t *resp,
    ipp_t *media_col_def,
    const char *supported_attr,
    const char *col_member
) {
    bool has_zero = false;
    if (media_col_def) {
        ipp_attribute_t *def_m = ippFindAttribute(media_col_def, col_member, IPP_TAG_INTEGER);
        if (def_m && ippGetCount(def_m) > 0) {
            int val = ippGetInteger(def_m, 0);
            if (val > 0) {
                return val;
            }
            if (val == 0) {
                has_zero = true;
            }
        }
    }

    ipp_attribute_t *sup_m = ippFindAttribute(resp, supported_attr, IPP_TAG_INTEGER);
    int min_pos = -1;
    if (sup_m) {
        size_t n = ippGetCount(sup_m);
        for (size_t i = 0; i < n; i++) {
            int val = ippGetInteger(sup_m, i);
            if (val > 0 && (min_pos < 0 || val < min_pos)) {
                min_pos = val;
            } else if (val == 0) {
                has_zero = true;
            }
        }
    }
    if (min_pos > 0) {
        return min_pos;
    }
    if (has_zero) {
        return 0;
    }
    return -1;
}

int imprint_probe_printer(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    ImprintPrinterDetails *out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!uri || !uri[0] || !out) {
        set_err(err_buf, err_buf_len, "Invalid arguments to probe printer");
        return -1;
    }
    memset(out, 0, sizeof(*out));
    out->margin_top_mm100 = -1;
    out->margin_bottom_mm100 = -1;
    out->margin_left_mm100 = -1;
    out->margin_right_mm100 = -1;
    if (timeout_ms <= 0) {
        timeout_ms = 5000;
    }

    char host[256];
    int port = 631;
    char resource[512];
    char connect_uri[1024];
    const char *active_uri = uri;

    http_t *http = connect_uri_with_fallback(
        uri,
        fallback_uri,
        timeout_ms,
        host,
        sizeof(host),
        &port,
        resource,
        sizeof(resource),
        connect_uri,
        sizeof(connect_uri),
        &active_uri,
        err_buf,
        err_buf_len
    );
    if (!http) {
        return -1;
    }

    const http_addr_t *addr = httpGetAddress(http);
    char ip_buf[128];
    ip_buf[0] = '\0';
    if (addr) {
        httpAddrGetString(addr, ip_buf, sizeof(ip_buf));
    }

    ipp_t *req = ippNewRequest(IPP_OP_GET_PRINTER_ATTRIBUTES);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_URI, "printer-uri", NULL, connect_uri);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_KEYWORD, "requested-attributes", NULL, "all");

    ipp_t *resp = cupsDoRequest(http, req, resource);
    if (!resp) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : "IPP Get-Printer-Attributes request failed");
        httpClose(http);
        return -1;
    }

    ipp_status_t status = ippGetStatusCode(resp);
    if (status > IPP_STATUS_OK_EVENTS_COMPLETE) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : ippErrorString(status));
        ippDelete(resp);
        httpClose(http);
        return -1;
    }

    out->active_uri = xstrdup(active_uri);
    out->resolved_ip = xstrdup(ip_buf[0] ? ip_buf : host);
    out->name = dup_attr_first_string(resp, "printer-name");
    out->make_and_model = dup_attr_first_string(resp, "printer-make-and-model");
    out->info = dup_attr_first_string(resp, "printer-info");
    out->location = dup_attr_first_string(resp, "printer-location");
    out->uuid = dup_attr_first_string(resp, "printer-uuid");
    out->firmware = dup_attr_first_string(resp, "printer-firmware-string-version");
    out->supply_info_uri = dup_attr_first_string(resp, "printer-supply-info-uri");
    out->more_info_uri = dup_attr_first_string(resp, "printer-more-info");
    out->color_mode_default = dup_attr_first_string(resp, "print-color-mode-default");

    ipp_attribute_t *state_attr = ippFindAttribute(resp, "printer-state", IPP_TAG_ENUM);
    out->state = state_attr ? ippGetInteger(state_attr, 0) : 0;
    out->state_reasons = dup_attr_joined_strings(resp, "printer-state-reasons");

    out->document_formats = dup_attr_joined_strings(resp, "document-format-supported");
    out->pwg_resolutions = dup_attr_resolutions(resp, "pwg-raster-document-resolution-supported");
    out->printer_resolutions = dup_attr_resolutions(resp, "printer-resolution-supported");
    out->urf_supported = dup_attr_joined_strings(resp, "urf-supported");
    out->color_modes = dup_attr_joined_strings(resp, "print-color-mode-supported");
    out->sides_supported = dup_attr_joined_strings(resp, "sides-supported");
    out->sides_default = dup_attr_first_string(resp, "sides-default");
    out->print_qualities = dup_attr_enums(resp, "print-quality-supported");
    out->print_quality_default = dup_attr_enums(resp, "print-quality-default");
    out->media_types = dup_attr_joined_strings(resp, "media-type-supported");
    out->media_type_default = dup_attr_first_string(resp, "media-type-default");
    out->media_sources = dup_attr_joined_strings(resp, "media-source-supported");
    ipp_attribute_t *media_col_def_attr = ippFindAttribute(resp, "media-col-default", IPP_TAG_BEGIN_COLLECTION);
    ipp_t *media_col_def = (media_col_def_attr && ippGetCount(media_col_def_attr) > 0)
        ? ippGetCollection(media_col_def_attr, 0)
        : NULL;
    out->media_source_default = dup_attr_first_string(resp, "media-source-default");
    if (!out->media_source_default && media_col_def) {
        out->media_source_default = dup_attr_first_string(media_col_def, "media-source");
    }
    out->media_supported = dup_attr_joined_strings(resp, "media-supported");
    out->media_ready = dup_attr_joined_strings(resp, "media-ready");
    out->media_default = dup_attr_first_string(resp, "media-default");
    bool top_has_0 = attr_contains_int(resp, "media-top-margin-supported", 0);
    bool bottom_has_0 = attr_contains_int(resp, "media-bottom-margin-supported", 0);
    bool left_has_0 = attr_contains_int(resp, "media-left-margin-supported", 0);
    bool right_has_0 = attr_contains_int(resp, "media-right-margin-supported", 0);
    out->supports_borderless = (top_has_0 && bottom_has_0 && left_has_0 && right_has_0) ? 1 : 0;
    out->margin_top_mm100 = extract_hardware_margin_mm100(
        resp, media_col_def, "media-top-margin-supported", "media-top-margin"
    );
    out->margin_bottom_mm100 = extract_hardware_margin_mm100(
        resp, media_col_def, "media-bottom-margin-supported", "media-bottom-margin"
    );
    out->margin_left_mm100 = extract_hardware_margin_mm100(
        resp, media_col_def, "media-left-margin-supported", "media-left-margin"
    );
    out->margin_right_mm100 = extract_hardware_margin_mm100(
        resp, media_col_def, "media-right-margin-supported", "media-right-margin"
    );
    out->pwg_raster_types = dup_attr_joined_strings(resp, "pwg-raster-document-type-supported");
    out->operations_supported = dup_attr_enums(resp, "operations-supported");
    out->identify_actions = dup_attr_joined_strings(resp, "identify-actions-supported");

    ipp_attribute_t *copies_attr = ippFindAttribute(resp, "copies-supported", IPP_TAG_RANGE);
    int copies_max = 99;
    if (copies_attr && ippGetCount(copies_attr) > 0) {
        int upper = 1;
        int lower = ippGetRange(copies_attr, 0, &upper);
        (void)lower;
        if (upper >= 1) {
            copies_max = upper;
        }
    }
    out->copies_max = copies_max;

    int supports_create_job = 1;
    int supports_identify_printer = 0;
    ipp_attribute_t *ops_attr = ippFindAttribute(resp, "operations-supported", IPP_TAG_ENUM);
    if (ops_attr) {
        size_t op_count = ippGetCount(ops_attr);
        bool has_cj = false;
        bool has_sd = false;
        for (size_t i = 0; i < op_count; i++) {
            int op = ippGetInteger(ops_attr, i);
            if (op == IPP_OP_CREATE_JOB) {
                has_cj = true;
            } else if (op == IPP_OP_SEND_DOCUMENT) {
                has_sd = true;
            } else if (op == IPP_OP_IDENTIFY_PRINTER) {
                supports_identify_printer = 1;
            }
        }
        supports_create_job = (has_cj && has_sd) ? 1 : 0;
    }
    out->supports_create_job = supports_create_job;
    out->supports_identify_printer = supports_identify_printer;

    /* Markers */
    ipp_attribute_t *m_names = ippFindAttribute(resp, "marker-names", IPP_TAG_ZERO);
    ipp_attribute_t *m_colors = ippFindAttribute(resp, "marker-colors", IPP_TAG_ZERO);
    ipp_attribute_t *m_types = ippFindAttribute(resp, "marker-types", IPP_TAG_ZERO);
    ipp_attribute_t *m_levels = ippFindAttribute(resp, "marker-levels", IPP_TAG_ZERO);
    ipp_attribute_t *m_lows = ippFindAttribute(resp, "marker-low-levels", IPP_TAG_ZERO);
    ipp_attribute_t *m_highs = ippFindAttribute(resp, "marker-high-levels", IPP_TAG_ZERO);

    size_t n_names = m_names ? ippGetCount(m_names) : 0;
    size_t n_levels = m_levels ? ippGetCount(m_levels) : 0;
    size_t n_markers = n_names > 0 ? n_names : n_levels;

    if (n_markers > 0) {
        out->markers = calloc(n_markers, sizeof(ImprintMarker));
        if (out->markers) {
            out->num_markers = n_markers;
            size_t n_colors = m_colors ? ippGetCount(m_colors) : 0;
            size_t n_types = m_types ? ippGetCount(m_types) : 0;
            size_t n_lows = m_lows ? ippGetCount(m_lows) : 0;
            size_t n_highs = m_highs ? ippGetCount(m_highs) : 0;

            for (size_t i = 0; i < n_markers; i++) {
                ImprintMarker *mk = &out->markers[i];
                const char *nm = (i < n_names) ? ippGetString(m_names, i, NULL) : NULL;
                const char *col = (i < n_colors) ? ippGetString(m_colors, i, NULL) : NULL;
                const char *tp = (i < n_types) ? ippGetString(m_types, i, NULL) : NULL;

                mk->name = xstrdup(nm ? nm : "Supply");
                mk->color = xstrdup(col ? col : "#77767b");
                mk->marker_type = xstrdup(tp ? tp : "unknown");
                mk->level = (i < n_levels) ? ippGetInteger(m_levels, i) : -1;
                mk->low_level = (i < n_lows) ? ippGetInteger(m_lows, i) : 15;
                mk->high_level = (i < n_highs) ? ippGetInteger(m_highs, i) : 100;
            }
        }
    }

    ippDelete(resp);
    httpClose(http);
    return 0;
}

void imprint_free_printer_details(ImprintPrinterDetails *details) {
    if (!details) {
        return;
    }
    free(details->active_uri);
    free(details->resolved_ip);
    free(details->name);
    free(details->make_and_model);
    free(details->info);
    free(details->location);
    free(details->uuid);
    free(details->firmware);
    free(details->supply_info_uri);
    free(details->more_info_uri);
    free(details->state_reasons);
    free(details->color_mode_default);
    free(details->document_formats);
    free(details->pwg_resolutions);
    free(details->printer_resolutions);
    free(details->urf_supported);
    free(details->color_modes);
    free(details->sides_supported);
    free(details->sides_default);
    free(details->print_qualities);
    free(details->print_quality_default);
    free(details->media_types);
    free(details->media_type_default);
    free(details->media_sources);
    free(details->media_source_default);
    free(details->media_supported);
    free(details->media_ready);
    free(details->media_default);
    free(details->pwg_raster_types);
    free(details->operations_supported);
    free(details->identify_actions);

    for (size_t i = 0; i < details->num_markers; i++) {
        free(details->markers[i].name);
        free(details->markers[i].color);
        free(details->markers[i].marker_type);
    }
    free(details->markers);
    memset(details, 0, sizeof(*details));
}

/* ---------- Raster Negotiation, Encoding & Job Submission ---------- */

static int res_to_dpi(int value, ipp_res_t units) {
    if (units == IPP_RES_PER_CM) {
        return (int)(value * 2.54 + 0.5);
    }
    return value;
}

static bool attr_contains_ci(ipp_attribute_t *attr, const char *value) {
    if (!attr || !value) {
        return false;
    }
    size_t n = ippGetCount(attr);
    for (size_t i = 0; i < n; i++) {
        const char *s = ippGetString(attr, i, NULL);
        if (s && strcasecmp(s, value) == 0) {
            return true;
        }
    }
    return false;
}

static bool attr_contains_op(ipp_attribute_t *attr, int op) {
    if (!attr) {
        return false;
    }
    size_t n = ippGetCount(attr);
    for (size_t i = 0; i < n; i++) {
        if (ippGetInteger(attr, i) == op) {
            return true;
        }
    }
    return false;
}

static bool raster_type_is_color(const char *raster_type) {
    if (!raster_type) {
        return true;
    }
    if (strcmp(raster_type, "sgray_8") == 0 ||
        strcmp(raster_type, "sgray_1") == 0 ||
        strcmp(raster_type, "sgray_16") == 0 ||
        strcmp(raster_type, "black_8") == 0 ||
        strcmp(raster_type, "black_1") == 0 ||
        strcmp(raster_type, "black_16") == 0) {
        return false;
    }
    return true;
}

int imprint_resolve_media_dimensions(
    const char *media_name,
    int *width_mm100,
    int *length_mm100
) {
    if (!media_name || !media_name[0] || !width_mm100 || !length_mm100) {
        return -1;
    }
    const pwg_media_t *pwg = pwgMediaForPWG(media_name);
    if (!pwg || pwg->width <= 0 || pwg->length <= 0) {
        return -1;
    }
    *width_mm100 = pwg->width;
    *length_mm100 = pwg->length;
    return 0;
}

static const pwg_media_t *select_raster_media(ipp_t *resp, const char *preferred_media) {
    const pwg_media_t *pwg = NULL;
    if (preferred_media && preferred_media[0]) {
        pwg = pwgMediaForPWG(preferred_media);
        if (pwg && pwg->pwg && pwg->width > 0 && pwg->length > 0) {
            return pwg;
        }
    }

    ipp_attribute_t *ready = ippFindAttribute(resp, "media-ready", IPP_TAG_ZERO);
    ipp_attribute_t *def_attr = ippFindAttribute(resp, "media-default", IPP_TAG_ZERO);
    const char *def_media = def_attr ? ippGetString(def_attr, 0, NULL) : NULL;

    /* 1. Prefer media-default if it is also in media-ready */
    if (def_media && def_media[0] && attr_contains_ci(ready, def_media)) {
        pwg = pwgMediaForPWG(def_media);
        if (pwg) {
            return pwg;
        }
    }

    /* 2. Search media-ready for A4, Letter, or first valid PWG media */
    if (ready) {
        if (attr_contains_ci(ready, "iso_a4_210x297mm")) {
            pwg = pwgMediaForPWG("iso_a4_210x297mm");
            if (pwg) {
                return pwg;
            }
        }
        if (attr_contains_ci(ready, "na_letter_8.5x11in")) {
            pwg = pwgMediaForPWG("na_letter_8.5x11in");
            if (pwg) {
                return pwg;
            }
        }
        size_t n = ippGetCount(ready);
        for (size_t i = 0; i < n; i++) {
            const char *val = ippGetString(ready, i, NULL);
            if (val && val[0]) {
                pwg = pwgMediaForPWG(val);
                if (pwg) {
                    return pwg;
                }
            }
        }
    }

    /* 3. Fallback to media-default */
    if (def_media && def_media[0]) {
        pwg = pwgMediaForPWG(def_media);
        if (pwg) {
            return pwg;
        }
    }

    /* 4. Final fallback to ISO A4 */
    return pwgMediaForPWG("iso_a4_210x297mm");
}

static void select_pwg_resolution(ipp_t *resp, int desired_dpi, int *xdpi_out, int *ydpi_out) {
    ipp_attribute_t *attr = ippFindAttribute(resp, "pwg-raster-document-resolution-supported", IPP_TAG_RESOLUTION);
    if (!attr) {
        attr = ippFindAttribute(resp, "printer-resolution-supported", IPP_TAG_RESOLUTION);
    }
    if (!attr || ippGetCount(attr) == 0) {
        int fallback = desired_dpi > 0 ? desired_dpi : 300;
        *xdpi_out = fallback;
        *ydpi_out = fallback;
        return;
    }

    int best_ge300_x = 0, best_ge300_y = 0;
    int max_x = 0, max_y = 0;
    int closest_x = 0, closest_y = 0;
    int closest_diff = 1000000;
    size_t n = ippGetCount(attr);
    for (size_t i = 0; i < n; i++) {
        int raw_y = 0;
        ipp_res_t units = IPP_RES_PER_INCH;
        int raw_x = ippGetResolution(attr, i, &raw_y, &units);
        if (raw_x <= 0) {
            continue;
        }
        if (raw_y <= 0) {
            raw_y = raw_x;
        }
        int xdpi = res_to_dpi(raw_x, units);
        int ydpi = res_to_dpi(raw_y, units);

        if (desired_dpi > 0) {
            if (xdpi == desired_dpi && ydpi == desired_dpi) {
                *xdpi_out = xdpi;
                *ydpi_out = ydpi;
                return;
            }
            int diff = abs(xdpi - desired_dpi) + abs(ydpi - desired_dpi);
            if (diff < closest_diff) {
                closest_diff = diff;
                closest_x = xdpi;
                closest_y = ydpi;
            }
        } else {
            if (xdpi == 300 && ydpi == 300) {
                *xdpi_out = 300;
                *ydpi_out = 300;
                return;
            }
            if (xdpi >= 300 && ydpi >= 300) {
                if (best_ge300_x == 0 || (xdpi + ydpi) < (best_ge300_x + best_ge300_y)) {
                    best_ge300_x = xdpi;
                    best_ge300_y = ydpi;
                }
            }
            if ((xdpi + ydpi) > (max_x + max_y)) {
                max_x = xdpi;
                max_y = ydpi;
            }
        }
    }

    if (desired_dpi > 0 && closest_x > 0) {
        *xdpi_out = closest_x;
        *ydpi_out = closest_y;
    } else if (best_ge300_x > 0) {
        *xdpi_out = best_ge300_x;
        *ydpi_out = best_ge300_y;
    } else if (max_x > 0) {
        *xdpi_out = max_x;
        *ydpi_out = max_y;
    } else {
        *xdpi_out = 300;
        *ydpi_out = 300;
    }
}

static void select_urf_resolution(ipp_attribute_t *urf_attr, int desired_dpi, int *xdpi_out, int *ydpi_out) {
    if (!urf_attr) {
        int fallback = desired_dpi > 0 ? desired_dpi : 300;
        *xdpi_out = fallback;
        *ydpi_out = fallback;
        return;
    }

    int best_ge300 = 0;
    int max_dpi = 0;
    int closest_dpi = 0;
    int closest_diff = 1000000;
    size_t n = ippGetCount(urf_attr);
    for (size_t i = 0; i < n; i++) {
        const char *val = ippGetString(urf_attr, i, NULL);
        if (!val || strncmp(val, "RS", 2) != 0) {
            continue;
        }
        const char *p = val + 2;
        while (*p) {
            while (*p && !isdigit((unsigned char)*p)) {
                p++;
            }
            if (!*p) {
                break;
            }
            char *endp = NULL;
            long dpi = strtol(p, &endp, 10);
            if (dpi > 0 && dpi < 10000) {
                if (desired_dpi > 0) {
                    if (dpi == desired_dpi) {
                        *xdpi_out = (int)dpi;
                        *ydpi_out = (int)dpi;
                        return;
                    }
                    int diff = abs((int)dpi - desired_dpi);
                    if (diff < closest_diff) {
                        closest_diff = diff;
                        closest_dpi = (int)dpi;
                    }
                } else {
                    if (dpi == 300) {
                        *xdpi_out = 300;
                        *ydpi_out = 300;
                        return;
                    }
                    if (dpi >= 300 && (best_ge300 == 0 || dpi < best_ge300)) {
                        best_ge300 = (int)dpi;
                    }
                    if (dpi > max_dpi) {
                        max_dpi = (int)dpi;
                    }
                }
            }
            p = endp ? endp : p + 1;
        }
    }

    int chosen = (desired_dpi > 0 && closest_dpi > 0)
        ? closest_dpi
        : (best_ge300 > 0 ? best_ge300 : (max_dpi > 0 ? max_dpi : 300));
    *xdpi_out = chosen;
    *ydpi_out = chosen;
}

static bool connect_and_get_attrs(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    http_t **http_out,
    const char **active_uri_out,
    char *connect_uri_out,
    size_t connect_uri_len,
    char *resource_out,
    size_t resource_len,
    ipp_t **resp_out,
    char *err_buf,
    size_t err_buf_len
) {
    char host[256];
    int port = 631;
    const char *active_uri = uri;

    http_t *http = connect_uri_with_fallback(
        uri,
        fallback_uri,
        timeout_ms,
        host,
        sizeof(host),
        &port,
        resource_out,
        resource_len,
        connect_uri_out,
        connect_uri_len,
        &active_uri,
        err_buf,
        err_buf_len
    );
    if (!http) {
        return false;
    }

    ipp_t *req = ippNewRequest(IPP_OP_GET_PRINTER_ATTRIBUTES);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_URI, "printer-uri", NULL, connect_uri_out);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_KEYWORD, "requested-attributes", NULL, "all");

    ipp_t *resp = cupsDoRequest(http, req, resource_out);
    if (!resp) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : "IPP Get-Printer-Attributes request failed");
        httpClose(http);
        return false;
    }

    ipp_status_t status = ippGetStatusCode(resp);
    if (status > IPP_STATUS_OK_EVENTS_COMPLETE) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : ippErrorString(status));
        ippDelete(resp);
        httpClose(http);
        return false;
    }

    *http_out = http;
    *active_uri_out = active_uri;
    *resp_out = resp;
    return true;
}

static bool color_mode_requests_mono(const char *color_mode) {
    if (!color_mode || !color_mode[0]) {
        return false;
    }
    return strcasecmp(color_mode, "monochrome") == 0 ||
           strcasecmp(color_mode, "auto-monochrome") == 0 ||
           strcasecmp(color_mode, "process-monochrome") == 0;
}

static int normalize_quality(int q) {
    if (q == IPP_QUALITY_DRAFT || q == IPP_QUALITY_NORMAL || q == IPP_QUALITY_HIGH) {
        return q;
    }
    return IPP_QUALITY_NORMAL;
}

int imprint_query_raster_config_with_options(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    const ImprintPrintOptions *opts,
    ImprintRasterConfig *out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!uri || !uri[0] || !out) {
        set_err(err_buf, err_buf_len, "Invalid arguments to query raster config");
        return -1;
    }
    memset(out, 0, sizeof(*out));
    if (timeout_ms <= 0) {
        timeout_ms = 5000;
    }

    http_t *http = NULL;
    const char *active_uri = uri;
    char connect_uri[1024];
    char resource[512];
    ipp_t *resp = NULL;

    if (!connect_and_get_attrs(
            uri,
            fallback_uri,
            timeout_ms,
            &http,
            &active_uri,
            connect_uri,
            sizeof(connect_uri),
            resource,
            sizeof(resource),
            &resp,
            err_buf,
            err_buf_len
        )) {
        return -1;
    }

    ipp_attribute_t *formats = ippFindAttribute(resp, "document-format-supported", IPP_TAG_ZERO);
    const char *doc_format = NULL;
    if (attr_contains_ci(formats, "image/pwg-raster")) {
        doc_format = "image/pwg-raster";
    } else if (attr_contains_ci(formats, "image/urf")) {
        doc_format = "image/urf";
    } else {
        set_err(err_buf, err_buf_len, "Printer does not advertise image/pwg-raster or image/urf");
        ippDelete(resp);
        httpClose(http);
        return -1;
    }

    const pwg_media_t *pwg = select_raster_media(resp, opts ? opts->media_name : NULL);
    if (!pwg || !pwg->pwg || pwg->width <= 0 || pwg->length <= 0) {
        set_err(err_buf, err_buf_len, "Failed to resolve supported PWG media dimensions");
        ippDelete(resp);
        httpClose(http);
        return -1;
    }

    int desired_dpi = opts ? opts->resolution_dpi : 0;
    bool wants_mono = color_mode_requests_mono(opts ? opts->color_mode : NULL);

    int xdpi = 300;
    int ydpi = 300;
    const char *raster_type = NULL;

    if (strcmp(doc_format, "image/pwg-raster") == 0) {
        select_pwg_resolution(resp, desired_dpi, &xdpi, &ydpi);
        ipp_attribute_t *types = ippFindAttribute(resp, "pwg-raster-document-type-supported", IPP_TAG_ZERO);
        if (wants_mono) {
            if (types && attr_contains_ci(types, "sgray_8")) {
                raster_type = "sgray_8";
            } else if (types && attr_contains_ci(types, "black_8")) {
                raster_type = "black_8";
            } else {
                raster_type = "sgray_8";
            }
        } else {
            if (types) {
                if (attr_contains_ci(types, "srgb_8")) {
                    raster_type = "srgb_8";
                } else if (attr_contains_ci(types, "rgb_8")) {
                    raster_type = "rgb_8";
                } else if (attr_contains_ci(types, "cmyk_8")) {
                    raster_type = "cmyk_8";
                } else if (attr_contains_ci(types, "sgray_8")) {
                    raster_type = "sgray_8";
                } else if (attr_contains_ci(types, "black_8")) {
                    raster_type = "black_8";
                }
            }
            if (!raster_type) {
                ipp_attribute_t *cmodes = ippFindAttribute(resp, "print-color-mode-supported", IPP_TAG_ZERO);
                raster_type = attr_contains_ci(cmodes, "color") ? "srgb_8" : "sgray_8";
            }
        }
    } else {
        ipp_attribute_t *urf = ippFindAttribute(resp, "urf-supported", IPP_TAG_ZERO);
        select_urf_resolution(urf, desired_dpi, &xdpi, &ydpi);
        if (wants_mono) {
            raster_type = "sgray_8";
        } else if (attr_contains_ci(urf, "SRGB24")) {
            raster_type = "srgb_8";
        } else if (attr_contains_ci(urf, "ADOBERGB24")) {
            raster_type = "adobe-rgb_8";
        } else if (attr_contains_ci(urf, "W8")) {
            raster_type = "sgray_8";
        } else {
            ipp_attribute_t *cmodes = ippFindAttribute(resp, "print-color-mode-supported", IPP_TAG_ZERO);
            raster_type = (cmodes && !attr_contains_ci(cmodes, "color")) ? "sgray_8" : "srgb_8";
        }
    }

    int supports_create_job = 1;
    ipp_attribute_t *ops = ippFindAttribute(resp, "operations-supported", IPP_TAG_ENUM);
    if (ops) {
        supports_create_job =
            (attr_contains_op(ops, IPP_OP_CREATE_JOB) && attr_contains_op(ops, IPP_OP_SEND_DOCUMENT)) ? 1 : 0;
    }

    cups_media_t media;
    memset(&media, 0, sizeof(media));
    snprintf(media.media, sizeof(media.media), "%s", pwg->pwg);
    media.width = pwg->width;
    media.length = pwg->length;

    const char *media_type = (opts && opts->media_type && opts->media_type[0]) ? opts->media_type : NULL;
    const char *sides = (opts && opts->sides && opts->sides[0]) ? opts->sides : "one-sided";
    int quality = normalize_quality(opts ? opts->print_quality : 0);

    cups_page_header_t header;
    if (!cupsRasterInitHeader(
            &header,
            &media,
            media_type,
            (ipp_quality_t)quality,
            NULL,
            IPP_ORIENT_PORTRAIT,
            sides,
            raster_type,
            xdpi,
            ydpi,
            NULL
        )) {
        const char *rerr = cupsRasterGetErrorString();
        set_err(err_buf, err_buf_len, (rerr && rerr[0]) ? rerr : "Failed to initialize CUPS raster header");
        ippDelete(resp);
        httpClose(http);
        return -1;
    }

    out->active_uri = xstrdup(active_uri);
    out->document_format = xstrdup(doc_format);
    out->raster_type = xstrdup(raster_type);
    out->media_name = xstrdup(pwg->pwg);
    out->media_width_mm100 = pwg->width;
    out->media_length_mm100 = pwg->length;
    out->xdpi = xdpi;
    out->ydpi = ydpi;
    out->pixel_width = header.cupsWidth;
    out->pixel_height = header.cupsHeight;
    out->is_color = wants_mono ? 0 : (raster_type_is_color(raster_type) ? 1 : 0);
    out->supports_create_job = supports_create_job;

    ippDelete(resp);
    httpClose(http);
    return 0;
}

int imprint_query_raster_config(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    ImprintRasterConfig *out,
    char *err_buf,
    size_t err_buf_len
) {
    return imprint_query_raster_config_with_options(
        uri, fallback_uri, timeout_ms, NULL, out, err_buf, err_buf_len
    );
}

int imprint_build_raster_config(
    const char *active_uri,
    const char *document_format,
    const char *raster_type,
    const char *media_name,
    int dpi,
    int is_color,
    const char *media_type,
    const char *sides,
    int quality,
    int supports_create_job,
    ImprintRasterConfig *out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!document_format || !document_format[0] || !raster_type || !raster_type[0] || !out) {
        set_err(err_buf, err_buf_len, "Invalid arguments to build raster config");
        return -1;
    }
    memset(out, 0, sizeof(*out));

    const char *mname = (media_name && media_name[0]) ? media_name : "iso_a4_210x297mm";
    const pwg_media_t *pwg = pwgMediaForPWG(mname);
    if (!pwg || !pwg->pwg || pwg->width <= 0 || pwg->length <= 0) {
        pwg = pwgMediaForPWG("iso_a4_210x297mm");
    }
    if (!pwg || !pwg->pwg || pwg->width <= 0 || pwg->length <= 0) {
        set_err(err_buf, err_buf_len, "Failed to resolve PWG media dimensions");
        return -1;
    }

    int res_dpi = dpi > 0 ? dpi : 300;
    cups_media_t media;
    memset(&media, 0, sizeof(media));
    snprintf(media.media, sizeof(media.media), "%s", pwg->pwg);
    media.width = pwg->width;
    media.length = pwg->length;

    const char *mtype = (media_type && media_type[0]) ? media_type : NULL;
    const char *sides_val = (sides && sides[0]) ? sides : "one-sided";
    int q = normalize_quality(quality);

    cups_page_header_t header;
    if (!cupsRasterInitHeader(
            &header,
            &media,
            mtype,
            (ipp_quality_t)q,
            NULL,
            IPP_ORIENT_PORTRAIT,
            sides_val,
            raster_type,
            res_dpi,
            res_dpi,
            NULL
        )) {
        const char *rerr = cupsRasterGetErrorString();
        set_err(err_buf, err_buf_len, (rerr && rerr[0]) ? rerr : "Failed to initialize CUPS raster header");
        return -1;
    }

    out->active_uri = xstrdup(active_uri ? active_uri : "");
    out->document_format = xstrdup(document_format);
    out->raster_type = xstrdup(raster_type);
    out->media_name = xstrdup(pwg->pwg);
    out->media_width_mm100 = pwg->width;
    out->media_length_mm100 = pwg->length;
    out->xdpi = res_dpi;
    out->ydpi = res_dpi;
    out->pixel_width = header.cupsWidth;
    out->pixel_height = header.cupsHeight;
    out->is_color = is_color ? 1 : 0;
    out->supports_create_job = supports_create_job ? 1 : 0;
    return 0;
}

void imprint_free_raster_config(ImprintRasterConfig *cfg) {
    if (!cfg) {
        return;
    }
    free(cfg->active_uri);
    free(cfg->document_format);
    free(cfg->raster_type);
    free(cfg->media_name);
    memset(cfg, 0, sizeof(*cfg));
}

typedef struct {
    uint8_t *data;
    size_t len;
    size_t cap;
    bool failed;
} ByteBuf;

static ssize_t bytebuf_raster_cb(void *ctx, unsigned char *buffer, size_t length) {
    ByteBuf *buf = (ByteBuf *)ctx;
    if (!buf || buf->failed) {
        return -1;
    }
    if (length == 0) {
        return 0;
    }
    if (buf->len + length > buf->cap) {
        size_t new_cap = buf->cap ? buf->cap * 2 : 65536;
        while (new_cap < buf->len + length) {
            if (new_cap > SIZE_MAX / 2) {
                buf->failed = true;
                return -1;
            }
            new_cap *= 2;
        }
        uint8_t *new_data = realloc(buf->data, new_cap);
        if (!new_data) {
            buf->failed = true;
            return -1;
        }
        buf->data = new_data;
        buf->cap = new_cap;
    }
    memcpy(buf->data + buf->len, buffer, length);
    buf->len += length;
    return (ssize_t)length;
}

struct ImprintRasterStream {
    cups_raster_t *ras;
    cups_page_header_t header;
    ByteBuf buf;
    uint8_t *line_buf;
};

static int init_raster_header(
    const ImprintRasterConfig *cfg,
    const ImprintPrintOptions *opts,
    unsigned int total_pages,
    cups_page_header_t *header,
    char *err_buf,
    size_t err_buf_len
) {
    cups_media_t media;
    memset(&media, 0, sizeof(media));
    snprintf(media.media, sizeof(media.media), "%s", cfg->media_name);
    media.width = cfg->media_width_mm100;
    media.length = cfg->media_length_mm100;

    const char *media_type = (opts && opts->media_type && opts->media_type[0]) ? opts->media_type : NULL;
    const char *media_source = (opts && opts->media_source && opts->media_source[0]) ? opts->media_source : NULL;
    if (media_type) {
        snprintf(media.type, sizeof(media.type), "%s", media_type);
    }
    if (media_source) {
        snprintf(media.source, sizeof(media.source), "%s", media_source);
    }
    const char *sides = (opts && opts->sides && opts->sides[0]) ? opts->sides : "one-sided";
    int quality = normalize_quality(opts ? opts->print_quality : 0);

    if (!cupsRasterInitHeader(
            header,
            &media,
            NULL,
            (ipp_quality_t)quality,
            NULL,
            IPP_ORIENT_PORTRAIT,
            sides,
            cfg->raster_type,
            cfg->xdpi,
            cfg->ydpi,
            NULL
        )) {
        const char *rerr = cupsRasterGetErrorString();
        set_err(err_buf, err_buf_len, (rerr && rerr[0]) ? rerr : "Failed to initialize raster page header");
        return -1;
    }
    header->cupsInteger[CUPS_RASTER_PWG_TotalPageCount] = total_pages;
    return 0;
}

static int write_raster_page_pixels(
    cups_raster_t *ras,
    const cups_page_header_t *header,
    uint8_t *line_buf,
    const uint8_t *cairo_xrgb_data,
    int stride,
    unsigned int width,
    unsigned int height,
    char *err_buf,
    size_t err_buf_len
) {
    if (width == 0 || height == 0 || stride < (int)(width * 4)) {
        set_err(err_buf, err_buf_len, "Invalid image dimensions or stride for raster encoding");
        return -1;
    }
    if (width != header->cupsWidth || height != header->cupsHeight) {
        set_err(err_buf, err_buf_len, "Rendered Cairo surface dimensions do not match raster page header");
        return -1;
    }
    if (!cupsRasterWriteHeader(ras, (cups_page_header_t *)header)) {
        const char *rerr = cupsRasterGetErrorString();
        set_err(err_buf, err_buf_len, (rerr && rerr[0]) ? rerr : "Failed to write raster page header");
        return -1;
    }

    for (unsigned int y = 0; y < height; y++) {
        const uint32_t *src = (const uint32_t *)(const void *)(cairo_xrgb_data + (size_t)y * (size_t)stride);
        if (header->cupsColorSpace == CUPS_CSPACE_SRGB ||
            header->cupsColorSpace == CUPS_CSPACE_RGB ||
            header->cupsColorSpace == CUPS_CSPACE_ADOBERGB) {
            uint8_t *dst = line_buf;
            for (unsigned int x = 0; x < width; x++) {
                uint32_t px = src[x];
                dst[0] = (uint8_t)((px >> 16) & 0xffu);
                dst[1] = (uint8_t)((px >> 8) & 0xffu);
                dst[2] = (uint8_t)(px & 0xffu);
                dst += 3;
            }
        } else if (header->cupsColorSpace == CUPS_CSPACE_SW) {
            for (unsigned int x = 0; x < width; x++) {
                uint32_t px = src[x];
                uint32_t r = (px >> 16) & 0xffu;
                uint32_t g = (px >> 8) & 0xffu;
                uint32_t b = px & 0xffu;
                line_buf[x] = (uint8_t)((77u * r + 150u * g + 29u * b) >> 8);
            }
        } else if (header->cupsColorSpace == CUPS_CSPACE_K) {
            for (unsigned int x = 0; x < width; x++) {
                uint32_t px = src[x];
                uint32_t r = (px >> 16) & 0xffu;
                uint32_t g = (px >> 8) & 0xffu;
                uint32_t b = px & 0xffu;
                uint32_t lum = (77u * r + 150u * g + 29u * b) >> 8;
                line_buf[x] = (uint8_t)(255u - lum);
            }
        } else if (header->cupsColorSpace == CUPS_CSPACE_CMYK) {
            uint8_t *dst = line_buf;
            for (unsigned int x = 0; x < width; x++) {
                uint32_t px = src[x];
                uint32_t r = (px >> 16) & 0xffu;
                uint32_t g = (px >> 8) & 0xffu;
                uint32_t b = px & 0xffu;
                uint32_t c = 255u - r;
                uint32_t m = 255u - g;
                uint32_t yv = 255u - b;
                uint32_t k = c < m ? (c < yv ? c : yv) : (m < yv ? m : yv);
                dst[0] = (uint8_t)(c - k);
                dst[1] = (uint8_t)(m - k);
                dst[2] = (uint8_t)(yv - k);
                dst[3] = (uint8_t)k;
                dst += 4;
            }
        } else {
            set_err(err_buf, err_buf_len, "Unsupported raster color space");
            return -1;
        }

        if (cupsRasterWritePixels(ras, line_buf, header->cupsBytesPerLine) != header->cupsBytesPerLine) {
            const char *rerr = cupsRasterGetErrorString();
            set_err(err_buf, err_buf_len, (rerr && rerr[0]) ? rerr : "Failed to write raster pixels");
            return -1;
        }
    }
    return 0;
}

int imprint_raster_stream_new(
    const ImprintRasterConfig *cfg,
    const ImprintPrintOptions *opts,
    unsigned int total_pages,
    ImprintRasterStream **out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!cfg || !cfg->document_format || !cfg->raster_type || !cfg->media_name || !out || total_pages == 0) {
        set_err(err_buf, err_buf_len, "Invalid arguments to create raster stream");
        return -1;
    }
    *out = NULL;

    cups_raster_mode_t mode;
    if (strcmp(cfg->document_format, "image/urf") == 0) {
        mode = CUPS_RASTER_WRITE_APPLE;
    } else if (strcmp(cfg->document_format, "image/pwg-raster") == 0) {
        mode = CUPS_RASTER_WRITE_PWG;
    } else {
        set_err(err_buf, err_buf_len, "Unsupported raster document format");
        return -1;
    }

    ImprintRasterStream *stream = calloc(1, sizeof(ImprintRasterStream));
    if (!stream) {
        set_err(err_buf, err_buf_len, "Out of memory allocating raster stream");
        return -1;
    }

    if (init_raster_header(cfg, opts, total_pages, &stream->header, err_buf, err_buf_len) != 0) {
        free(stream);
        return -1;
    }

    stream->line_buf = malloc(stream->header.cupsBytesPerLine);
    if (!stream->line_buf) {
        set_err(err_buf, err_buf_len, "Out of memory allocating raster scanline buffer");
        free(stream);
        return -1;
    }

    stream->ras = cupsRasterOpenIO(bytebuf_raster_cb, &stream->buf, mode);
    if (!stream->ras) {
        const char *rerr = cupsRasterGetErrorString();
        set_err(err_buf, err_buf_len, (rerr && rerr[0]) ? rerr : "Failed to open CUPS raster output stream");
        free(stream->line_buf);
        free(stream->buf.data);
        free(stream);
        return -1;
    }

    *out = stream;
    return 0;
}

int imprint_raster_stream_write_page(
    ImprintRasterStream *stream,
    const uint8_t *cairo_xrgb_data,
    int stride,
    unsigned int width,
    unsigned int height,
    char *err_buf,
    size_t err_buf_len
) {
    if (!stream || !stream->ras || !cairo_xrgb_data) {
        set_err(err_buf, err_buf_len, "Invalid arguments to write raster page");
        return -1;
    }
    return write_raster_page_pixels(
        stream->ras,
        &stream->header,
        stream->line_buf,
        cairo_xrgb_data,
        stride,
        width,
        height,
        err_buf,
        err_buf_len
    );
}

int imprint_raster_stream_finish(
    ImprintRasterStream *stream,
    uint8_t **out_data,
    size_t *out_len,
    char *err_buf,
    size_t err_buf_len
) {
    if (!stream || !out_data || !out_len) {
        set_err(err_buf, err_buf_len, "Invalid arguments to finish raster stream");
        return -1;
    }
    *out_data = NULL;
    *out_len = 0;

    if (stream->ras) {
        cupsRasterClose(stream->ras);
        stream->ras = NULL;
    }
    free(stream->line_buf);
    stream->line_buf = NULL;

    if (stream->buf.failed || stream->buf.len == 0) {
        if (stream->buf.failed) {
            set_err(err_buf, err_buf_len, "Out of memory encoding raster stream");
        } else {
            set_err(err_buf, err_buf_len, "Encoded raster stream was empty");
        }
        free(stream->buf.data);
        stream->buf.data = NULL;
        free(stream);
        return -1;
    }

    *out_data = stream->buf.data;
    *out_len = stream->buf.len;
    stream->buf.data = NULL;
    free(stream);
    return 0;
}

void imprint_raster_stream_free(ImprintRasterStream *stream) {
    if (!stream) {
        return;
    }
    if (stream->ras) {
        cupsRasterClose(stream->ras);
    }
    free(stream->line_buf);
    free(stream->buf.data);
    free(stream);
}

int imprint_encode_raster_page(
    const ImprintRasterConfig *cfg,
    const uint8_t *cairo_xrgb_data,
    int stride,
    unsigned int width,
    unsigned int height,
    uint8_t **out_data,
    size_t *out_len,
    char *err_buf,
    size_t err_buf_len
) {
    ImprintRasterStream *stream = NULL;
    if (imprint_raster_stream_new(cfg, NULL, 1, &stream, err_buf, err_buf_len) != 0) {
        return -1;
    }
    if (imprint_raster_stream_write_page(stream, cairo_xrgb_data, stride, width, height, err_buf, err_buf_len) != 0) {
        imprint_raster_stream_free(stream);
        return -1;
    }
    return imprint_raster_stream_finish(stream, out_data, out_len, err_buf, err_buf_len);
}

void imprint_free_buffer(uint8_t *buf) {
    free(buf);
}

static ipp_t *send_ipp_with_doc(
    http_t *http,
    ipp_t *req,
    const char *resource,
    const uint8_t *doc_data,
    size_t doc_len,
    char *err_buf,
    size_t err_buf_len
) {
    size_t total_len = ippGetLength(req) + doc_len;
    http_status_t st = cupsSendRequest(http, req, resource, total_len);

    if (st == HTTP_STATUS_CONTINUE && doc_data && doc_len > 0) {
        size_t off = 0;
        while (off < doc_len) {
            size_t chunk = doc_len - off;
            if (chunk > 32768) {
                chunk = 32768;
            }
            st = cupsWriteRequestData(http, (const char *)(doc_data + off), chunk);
            if (st != HTTP_STATUS_CONTINUE) {
                break;
            }
            off += chunk;
        }
    }

    ipp_t *resp = NULL;
    if (st <= HTTP_STATUS_CONTINUE || st == HTTP_STATUS_OK) {
        resp = cupsGetResponse(http, resource);
        st = httpGetStatus(http);
    }

    ippDelete(req);
    if (httpGetState(http) != HTTP_STATE_WAITING) {
        httpFlush(http);
    }

    if (!resp) {
        const char *cerr = cupsGetErrorString();
        if (cerr && cerr[0]) {
            set_err(err_buf, err_buf_len, cerr);
        } else {
            char msg[128];
            snprintf(msg, sizeof(msg), "IPP document transfer failed (HTTP %d)", (int)st);
            set_err(err_buf, err_buf_len, msg);
        }
    }

    return resp;
}

static void add_job_template_attrs(
    ipp_t *req,
    const ImprintRasterConfig *cfg,
    const ImprintPrintOptions *opts,
    bool is_direct_pdf
) {
    const char *media_name = (opts && opts->media_name && opts->media_name[0])
        ? opts->media_name
        : (cfg ? cfg->media_name : NULL);
    const char *media_type = (opts && opts->media_type && opts->media_type[0])
        ? opts->media_type
        : NULL;
    const char *media_source = (opts && opts->media_source && opts->media_source[0])
        ? opts->media_source
        : NULL;
    bool borderless = (opts && opts->borderless != 0);

    if (media_type || media_source || borderless) {
        int mw = cfg ? cfg->media_width_mm100 : 0;
        int ml = cfg ? cfg->media_length_mm100 : 0;
        if ((mw <= 0 || ml <= 0) && media_name) {
            imprint_resolve_media_dimensions(media_name, &mw, &ml);
        }
        ipp_t *col = ippNew();
        if (col) {
            if (mw > 0 && ml > 0) {
                ipp_t *sz = ippNew();
                if (sz) {
                    ippAddInteger(sz, IPP_TAG_ZERO, IPP_TAG_INTEGER, "x-dimension", mw);
                    ippAddInteger(sz, IPP_TAG_ZERO, IPP_TAG_INTEGER, "y-dimension", ml);
                    ippAddCollection(col, IPP_TAG_ZERO, "media-size", sz);
                    ippDelete(sz);
                }
            }
            if (media_type) {
                ippAddString(col, IPP_TAG_ZERO, IPP_TAG_KEYWORD, "media-type", NULL, media_type);
            }
            if (media_source) {
                ippAddString(col, IPP_TAG_ZERO, IPP_TAG_KEYWORD, "media-source", NULL, media_source);
            }
            if (borderless) {
                ippAddInteger(col, IPP_TAG_ZERO, IPP_TAG_INTEGER, "media-top-margin", 0);
                ippAddInteger(col, IPP_TAG_ZERO, IPP_TAG_INTEGER, "media-bottom-margin", 0);
                ippAddInteger(col, IPP_TAG_ZERO, IPP_TAG_INTEGER, "media-left-margin", 0);
                ippAddInteger(col, IPP_TAG_ZERO, IPP_TAG_INTEGER, "media-right-margin", 0);
            }
            ippAddCollection(req, IPP_TAG_JOB, "media-col", col);
            ippDelete(col);
        }
    } else if (media_name && media_name[0]) {
        ippAddString(req, IPP_TAG_JOB, IPP_TAG_KEYWORD, "media", NULL, media_name);
    }

    const char *color_mode = (opts && opts->color_mode && opts->color_mode[0])
        ? opts->color_mode
        : ((cfg && !cfg->is_color) ? "monochrome" : "color");
    ippAddString(req, IPP_TAG_JOB, IPP_TAG_KEYWORD, "print-color-mode", NULL, color_mode);

    const char *sides = (opts && opts->sides && opts->sides[0]) ? opts->sides : "one-sided";
    ippAddString(req, IPP_TAG_JOB, IPP_TAG_KEYWORD, "sides", NULL, sides);

    int quality = normalize_quality(opts ? opts->print_quality : 0);
    ippAddInteger(req, IPP_TAG_JOB, IPP_TAG_ENUM, "print-quality", quality);

    if (opts && opts->copies > 1) {
        ippAddInteger(req, IPP_TAG_JOB, IPP_TAG_INTEGER, "copies", opts->copies);
    }

    if (is_direct_pdf && opts) {
        if (opts->orientation_requested >= 3 && opts->orientation_requested <= 6) {
            ippAddInteger(
                req, IPP_TAG_JOB, IPP_TAG_ENUM, "orientation-requested", opts->orientation_requested
            );
        }
        if (opts->print_scaling && opts->print_scaling[0]) {
            ippAddString(
                req, IPP_TAG_JOB, IPP_TAG_KEYWORD, "print-scaling", NULL, opts->print_scaling
            );
        }
        if (opts->num_page_ranges > 0 && opts->page_range_lowers && opts->page_range_uppers) {
            ippAddRanges(
                req,
                IPP_TAG_JOB,
                "page-ranges",
                (size_t)opts->num_page_ranges,
                opts->page_range_lowers,
                opts->page_range_uppers
            );
        }
    }
}

struct ImprintLiveRasterJob {
    http_t *http;
    cups_raster_t *ras;
    cups_page_header_t header;
    uint8_t *line_buf;
    char resource[512];
    char active_uri[1024];
    char document_format[128];
    size_t bytes_sent;
    bool write_failed;
};

static ssize_t live_raster_write_cb(void *ctx, unsigned char *buffer, size_t length) {
    ImprintLiveRasterJob *job = (ImprintLiveRasterJob *)ctx;
    if (!job || !job->http || job->write_failed) {
        return -1;
    }
    if (length == 0) {
        return 0;
    }
    http_status_t st = cupsWriteRequestData(job->http, (const char *)buffer, length);
    if (st != HTTP_STATUS_CONTINUE) {
        job->write_failed = true;
        return -1;
    }
    job->bytes_sent += length;
    return (ssize_t)length;
}

int imprint_live_raster_job_new(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    const char *job_name,
    const ImprintRasterConfig *cfg,
    const ImprintPrintOptions *opts,
    unsigned int total_pages,
    ImprintLiveRasterJob **out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!uri || !uri[0] || !cfg || !cfg->document_format || !cfg->raster_type ||
        !cfg->media_name || !out || total_pages == 0) {
        set_err(err_buf, err_buf_len, "Invalid arguments to start streaming raster job");
        return -1;
    }
    *out = NULL;
    if (timeout_ms <= 0) {
        timeout_ms = 60000;
    }
    if (!job_name || !job_name[0]) {
        job_name = "Imprint Document";
    }

    cups_raster_mode_t mode;
    if (strcmp(cfg->document_format, "image/urf") == 0) {
        mode = CUPS_RASTER_WRITE_APPLE;
    } else if (strcmp(cfg->document_format, "image/pwg-raster") == 0) {
        mode = CUPS_RASTER_WRITE_PWG;
    } else {
        set_err(err_buf, err_buf_len, "Unsupported raster document format");
        return -1;
    }

    ImprintLiveRasterJob *job = calloc(1, sizeof(ImprintLiveRasterJob));
    if (!job) {
        set_err(err_buf, err_buf_len, "Out of memory allocating streaming raster job");
        return -1;
    }

    if (init_raster_header(cfg, opts, total_pages, &job->header, err_buf, err_buf_len) != 0) {
        free(job);
        return -1;
    }

    job->line_buf = malloc(job->header.cupsBytesPerLine);
    if (!job->line_buf) {
        set_err(err_buf, err_buf_len, "Out of memory allocating raster scanline buffer");
        free(job);
        return -1;
    }

    char host[256];
    int port = 631;
    char connect_uri[1024];
    const char *active_uri = uri;

    job->http = connect_uri_with_fallback(
        uri,
        fallback_uri,
        timeout_ms,
        host,
        sizeof(host),
        &port,
        job->resource,
        sizeof(job->resource),
        connect_uri,
        sizeof(connect_uri),
        &active_uri,
        err_buf,
        err_buf_len
    );
    if (!job->http) {
        free(job->line_buf);
        free(job);
        return -1;
    }

    snprintf(job->active_uri, sizeof(job->active_uri), "%s", active_uri);
    snprintf(job->document_format, sizeof(job->document_format), "%s", cfg->document_format);

    const char *user = cupsGetUser();
    if (!user || !user[0]) {
        user = "imprint";
    }

    ipp_t *req = ippNewRequest(IPP_OP_PRINT_JOB);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_URI, "printer-uri", NULL, connect_uri);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_NAME, "requesting-user-name", NULL, user);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_NAME, "job-name", NULL, job_name);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_MIMETYPE, "document-format", NULL, cfg->document_format);
    add_job_template_attrs(req, cfg, opts, false);

    http_status_t st = cupsSendRequest(job->http, req, job->resource, (size_t)CUPS_LENGTH_VARIABLE);
    ippDelete(req);

    if (st != HTTP_STATUS_CONTINUE) {
        ipp_t *resp = NULL;
        if (st <= HTTP_STATUS_CONTINUE || st == HTTP_STATUS_OK) {
            resp = cupsGetResponse(job->http, job->resource);
        }
        if (resp) {
            ipp_status_t ist = ippGetStatusCode(resp);
            const char *cerr = cupsGetErrorString();
            set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : ippErrorString(ist));
            ippDelete(resp);
        } else {
            const char *cerr = cupsGetErrorString();
            if (cerr && cerr[0]) {
                set_err(err_buf, err_buf_len, cerr);
            } else {
                char msg[128];
                snprintf(msg, sizeof(msg), "IPP streaming request failed (HTTP %d)", (int)st);
                set_err(err_buf, err_buf_len, msg);
            }
        }
        httpClose(job->http);
        free(job->line_buf);
        free(job);
        return -1;
    }

    job->ras = cupsRasterOpenIO(live_raster_write_cb, job, mode);
    if (!job->ras) {
        const char *rerr = cupsRasterGetErrorString();
        set_err(err_buf, err_buf_len, (rerr && rerr[0]) ? rerr : "Failed to open streaming raster writer");
        httpClose(job->http);
        free(job->line_buf);
        free(job);
        return -1;
    }

    *out = job;
    return 0;
}

int imprint_live_raster_job_write_page(
    ImprintLiveRasterJob *job,
    const uint8_t *cairo_xrgb_data,
    int stride,
    unsigned int width,
    unsigned int height,
    char *err_buf,
    size_t err_buf_len
) {
    if (!job || !job->ras || !job->http || !cairo_xrgb_data) {
        set_err(err_buf, err_buf_len, "Invalid arguments to write streaming raster page");
        return -1;
    }
    int rc = write_raster_page_pixels(
        job->ras,
        &job->header,
        job->line_buf,
        cairo_xrgb_data,
        stride,
        width,
        height,
        err_buf,
        err_buf_len
    );
    if (rc != 0 && job->write_failed) {
        const char *cerr = cupsGetErrorString();
        if (cerr && cerr[0]) {
            set_err(err_buf, err_buf_len, cerr);
        }
    }
    return rc;
}

int imprint_live_raster_job_finish(
    ImprintLiveRasterJob *job,
    ImprintPrintResult *out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!job || !out) {
        set_err(err_buf, err_buf_len, "Invalid arguments to finish streaming raster job");
        return -1;
    }
    memset(out, 0, sizeof(*out));

    if (job->ras) {
        cupsRasterClose(job->ras);
        job->ras = NULL;
    }
    free(job->line_buf);
    job->line_buf = NULL;

    if (job->write_failed) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : "Failed streaming raster data to printer");
        if (job->http) {
            httpClose(job->http);
        }
        free(job);
        return -1;
    }

    ipp_t *resp = cupsGetResponse(job->http, job->resource);
    http_status_t hst = httpGetStatus(job->http);
    if (httpGetState(job->http) != HTTP_STATE_WAITING) {
        httpFlush(job->http);
    }

    if (!resp) {
        const char *cerr = cupsGetErrorString();
        if (cerr && cerr[0]) {
            set_err(err_buf, err_buf_len, cerr);
        } else {
            char msg[128];
            snprintf(msg, sizeof(msg), "IPP streaming job response failed (HTTP %d)", (int)hst);
            set_err(err_buf, err_buf_len, msg);
        }
        httpClose(job->http);
        free(job);
        return -1;
    }

    ipp_status_t ist = ippGetStatusCode(resp);
    if (ist > IPP_STATUS_OK_EVENTS_COMPLETE) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : ippErrorString(ist));
        ippDelete(resp);
        httpClose(job->http);
        free(job);
        return -1;
    }

    ipp_attribute_t *jid_attr = ippFindAttribute(resp, "job-id", IPP_TAG_INTEGER);
    out->job_id = jid_attr ? ippGetInteger(jid_attr, 0) : 0;
    out->bytes_sent = job->bytes_sent;
    out->active_uri = xstrdup(job->active_uri);
    out->document_format = xstrdup(job->document_format);

    ippDelete(resp);
    httpClose(job->http);
    free(job);
    return 0;
}

void imprint_live_raster_job_cancel(ImprintLiveRasterJob *job) {
    if (!job) {
        return;
    }
    /* Mark failed first so cupsRasterClose() does not flush partial bytes to the socket. */
    job->write_failed = true;
    if (job->ras) {
        cupsRasterClose(job->ras);
        job->ras = NULL;
    }
    if (job->http) {
        httpClose(job->http);
        job->http = NULL;
    }
    free(job->line_buf);
    free(job);
}

int imprint_submit_document(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    const char *job_name,
    const char *document_format,
    int supports_create_job,
    const ImprintPrintOptions *opts,
    const ImprintRasterConfig *cfg,
    const uint8_t *doc_data,
    size_t doc_len,
    ImprintPrintResult *out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!uri || !uri[0] || !document_format || !document_format[0] || !doc_data || doc_len == 0 || !out) {
        set_err(err_buf, err_buf_len, "Invalid arguments to submit IPP document");
        return -1;
    }
    memset(out, 0, sizeof(*out));
    if (timeout_ms <= 0) {
        timeout_ms = 30000;
    }
    if (!job_name || !job_name[0]) {
        job_name = "Imprint Document";
    }

    char host[256];
    int port = 631;
    char resource[512];
    char connect_uri[1024];
    const char *active_uri = uri;

    http_t *http = connect_uri_with_fallback(
        uri,
        fallback_uri,
        timeout_ms,
        host,
        sizeof(host),
        &port,
        resource,
        sizeof(resource),
        connect_uri,
        sizeof(connect_uri),
        &active_uri,
        err_buf,
        err_buf_len
    );
    if (!http) {
        return -1;
    }

    const char *user = cupsGetUser();
    if (!user || !user[0]) {
        user = "imprint";
    }

    int job_id = 0;
    bool use_print_job = !supports_create_job;
    bool is_direct_pdf = (strcmp(document_format, "application/pdf") == 0);

    if (!use_print_job) {
        ipp_t *cj_req = ippNewRequest(IPP_OP_CREATE_JOB);
        ippAddString(cj_req, IPP_TAG_OPERATION, IPP_TAG_URI, "printer-uri", NULL, connect_uri);
        ippAddString(cj_req, IPP_TAG_OPERATION, IPP_TAG_NAME, "requesting-user-name", NULL, user);
        ippAddString(cj_req, IPP_TAG_OPERATION, IPP_TAG_NAME, "job-name", NULL, job_name);
        add_job_template_attrs(cj_req, cfg, opts, is_direct_pdf);

        ipp_t *cj_resp = cupsDoRequest(http, cj_req, resource);
        if (!cj_resp) {
            const char *cerr = cupsGetErrorString();
            set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : "IPP Create-Job request failed");
            httpClose(http);
            return -1;
        }

        ipp_status_t status = ippGetStatusCode(cj_resp);
        if (status == IPP_STATUS_ERROR_OPERATION_NOT_SUPPORTED) {
            ippDelete(cj_resp);
            use_print_job = true;
        } else if (status > IPP_STATUS_OK_EVENTS_COMPLETE) {
            const char *cerr = cupsGetErrorString();
            set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : ippErrorString(status));
            ippDelete(cj_resp);
            httpClose(http);
            return -1;
        } else {
            ipp_attribute_t *jid_attr = ippFindAttribute(cj_resp, "job-id", IPP_TAG_INTEGER);
            if (!jid_attr) {
                set_err(err_buf, err_buf_len, "Printer did not return job-id for Create-Job");
                ippDelete(cj_resp);
                httpClose(http);
                return -1;
            }
            job_id = ippGetInteger(jid_attr, 0);
            ippDelete(cj_resp);

            ipp_t *sd_req = ippNewRequest(IPP_OP_SEND_DOCUMENT);
            ippAddString(sd_req, IPP_TAG_OPERATION, IPP_TAG_URI, "printer-uri", NULL, connect_uri);
            ippAddInteger(sd_req, IPP_TAG_OPERATION, IPP_TAG_INTEGER, "job-id", job_id);
            ippAddString(sd_req, IPP_TAG_OPERATION, IPP_TAG_NAME, "requesting-user-name", NULL, user);
            ippAddString(sd_req, IPP_TAG_OPERATION, IPP_TAG_NAME, "document-name", NULL, job_name);
            ippAddString(sd_req, IPP_TAG_OPERATION, IPP_TAG_MIMETYPE, "document-format", NULL, document_format);
            ippAddBoolean(sd_req, IPP_TAG_OPERATION, "last-document", true);

            ipp_t *sd_resp = send_ipp_with_doc(http, sd_req, resource, doc_data, doc_len, err_buf, err_buf_len);
            if (!sd_resp) {
                httpClose(http);
                return -1;
            }

            ipp_status_t sd_status = ippGetStatusCode(sd_resp);
            if (sd_status > IPP_STATUS_OK_EVENTS_COMPLETE) {
                const char *cerr = cupsGetErrorString();
                set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : ippErrorString(sd_status));
                ippDelete(sd_resp);
                httpClose(http);
                return -1;
            }
            ippDelete(sd_resp);
        }
    }

    if (use_print_job) {
        ipp_t *pj_req = ippNewRequest(IPP_OP_PRINT_JOB);
        ippAddString(pj_req, IPP_TAG_OPERATION, IPP_TAG_URI, "printer-uri", NULL, connect_uri);
        ippAddString(pj_req, IPP_TAG_OPERATION, IPP_TAG_NAME, "requesting-user-name", NULL, user);
        ippAddString(pj_req, IPP_TAG_OPERATION, IPP_TAG_NAME, "job-name", NULL, job_name);
        ippAddString(pj_req, IPP_TAG_OPERATION, IPP_TAG_MIMETYPE, "document-format", NULL, document_format);
        add_job_template_attrs(pj_req, cfg, opts, is_direct_pdf);

        ipp_t *pj_resp = send_ipp_with_doc(http, pj_req, resource, doc_data, doc_len, err_buf, err_buf_len);
        if (!pj_resp) {
            httpClose(http);
            return -1;
        }

        ipp_status_t pj_status = ippGetStatusCode(pj_resp);
        if (pj_status > IPP_STATUS_OK_EVENTS_COMPLETE) {
            const char *cerr = cupsGetErrorString();
            set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : ippErrorString(pj_status));
            ippDelete(pj_resp);
            httpClose(http);
            return -1;
        }

        ipp_attribute_t *jid_attr = ippFindAttribute(pj_resp, "job-id", IPP_TAG_INTEGER);
        job_id = jid_attr ? ippGetInteger(jid_attr, 0) : 0;
        ippDelete(pj_resp);
    }

    out->job_id = job_id;
    out->bytes_sent = doc_len;
    out->active_uri = xstrdup(active_uri);
    out->document_format = xstrdup(document_format);

    httpClose(http);
    return 0;
}

int imprint_submit_raster_page(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    const char *job_name,
    const ImprintRasterConfig *cfg,
    const uint8_t *cairo_xrgb_data,
    int stride,
    unsigned int width,
    unsigned int height,
    ImprintPrintResult *out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!uri || !uri[0] || !cfg || !out) {
        set_err(err_buf, err_buf_len, "Invalid arguments to submit raster page");
        return -1;
    }

    uint8_t *raster_data = NULL;
    size_t raster_len = 0;
    if (imprint_encode_raster_page(
            cfg, cairo_xrgb_data, stride, width, height, &raster_data, &raster_len, err_buf, err_buf_len
        ) != 0) {
        return -1;
    }

    int rc = imprint_submit_document(
        uri,
        fallback_uri,
        timeout_ms,
        job_name ? job_name : "Imprint Test Page",
        cfg->document_format,
        cfg->supports_create_job,
        NULL,
        cfg,
        raster_data,
        raster_len,
        out,
        err_buf,
        err_buf_len
    );
    free(raster_data);
    return rc;
}

void imprint_free_print_result(ImprintPrintResult *res) {
    if (!res) {
        return;
    }
    free(res->active_uri);
    free(res->document_format);
    memset(res, 0, sizeof(*res));
}

int imprint_identify_printer(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    const char *action,
    const char *message,
    char *err_buf,
    size_t err_buf_len
) {
    if (!uri || !uri[0]) {
        set_err(err_buf, err_buf_len, "Invalid printer URI for Identify-Printer");
        return -1;
    }
    if (timeout_ms <= 0) {
        timeout_ms = 5000;
    }

    char host[256];
    int port = 631;
    char resource[512];
    char connect_uri[1024];

    http_t *http = connect_uri_with_fallback(
        uri,
        fallback_uri,
        timeout_ms,
        host,
        sizeof(host),
        &port,
        resource,
        sizeof(resource),
        connect_uri,
        sizeof(connect_uri),
        NULL,
        err_buf,
        err_buf_len
    );
    if (!http) {
        return -1;
    }

    ipp_t *req = ippNewRequest(IPP_OP_IDENTIFY_PRINTER);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_URI, "printer-uri", NULL, connect_uri);
    ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_NAME, "requesting-user-name", NULL, "imprint");
    if (action && action[0]) {
        ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_KEYWORD, "identify-actions", NULL, action);
    }
    if (message && message[0]) {
        ippAddString(req, IPP_TAG_OPERATION, IPP_TAG_TEXT, "message", NULL, message);
    }

    ipp_t *resp = cupsDoRequest(http, req, resource);
    if (!resp) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : "IPP Identify-Printer request failed");
        httpClose(http);
        return -1;
    }

    ipp_status_t status = ippGetStatusCode(resp);
    if (status > IPP_STATUS_OK_EVENTS_COMPLETE) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : ippErrorString(status));
        ippDelete(resp);
        httpClose(http);
        return -1;
    }

    ippDelete(resp);
    httpClose(http);
    return 0;
}
