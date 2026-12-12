#include "cups3_shim.h"

#include <cups/cups.h>
#include <cups/dnssd.h>
#include <cups/http.h>
#include <cups/ipp.h>

#include <arpa/inet.h>
#include <ctype.h>
#include <pthread.h>
#include <stdbool.h>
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

    return httpConnectURI(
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
    if (timeout_ms <= 0) {
        timeout_ms = 5000;
    }

    char host[256];
    int port = 631;
    char resource[512];
    char connect_uri[1024];
    const char *active_uri = uri;

    http_t *http = connect_uri_mdns_aware(
        uri, timeout_ms, host, sizeof(host), &port, resource, sizeof(resource), connect_uri, sizeof(connect_uri)
    );
    if (!http && fallback_uri && fallback_uri[0]) {
        active_uri = fallback_uri;
        http = connect_uri_mdns_aware(
            fallback_uri, timeout_ms, host, sizeof(host), &port, resource, sizeof(resource), connect_uri, sizeof(connect_uri)
        );
    }

    if (!http) {
        const char *cerr = cupsGetErrorString();
        set_err(err_buf, err_buf_len, (cerr && cerr[0]) ? cerr : "Unable to connect to printer via IPP");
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
    out->print_qualities = dup_attr_enums(resp, "print-quality-supported");
    out->media_types = dup_attr_joined_strings(resp, "media-type-supported");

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
    free(details->print_qualities);
    free(details->media_types);

    for (size_t i = 0; i < details->num_markers; i++) {
        free(details->markers[i].name);
        free(details->markers[i].color);
        free(details->markers[i].marker_type);
    }
    free(details->markers);
    memset(details, 0, sizeof(*details));
}
