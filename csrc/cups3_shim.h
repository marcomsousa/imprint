#ifndef IMPRINT_CUPS3_SHIM_H
#define IMPRINT_CUPS3_SHIM_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    char *name;
    char *uri;
    char *fallback_uri;
    char *host;
    int port;
    char *resource;
    char *make_and_model;
    char *uuid;
    char *location;
    char *admin_url;
    char *pdl;
    int supports_color;
    int supports_duplex;
    int is_ipps;
} ImprintDiscoveredPrinter;

typedef struct {
    ImprintDiscoveredPrinter *items;
    size_t count;
} ImprintDiscoveredList;

typedef struct {
    char *name;
    char *color;
    char *marker_type;
    int level;
    int low_level;
    int high_level;
} ImprintMarker;

typedef struct {
    char *active_uri;
    char *resolved_ip;
    char *name;
    char *make_and_model;
    char *info;
    char *location;
    char *uuid;
    char *firmware;
    char *supply_info_uri;
    char *more_info_uri;
    int state;
    char *state_reasons;
    char *color_mode_default;
    char *document_formats;
    char *pwg_resolutions;
    char *printer_resolutions;
    char *urf_supported;
    char *color_modes;
    char *sides_supported;
    char *print_qualities;
    char *media_types;
    ImprintMarker *markers;
    size_t num_markers;
} ImprintPrinterDetails;

const char *imprint_cups_version(void);

int imprint_discover_printers(
    int timeout_ms,
    ImprintDiscoveredList *out,
    char *err_buf,
    size_t err_buf_len
);

void imprint_free_discovered_list(ImprintDiscoveredList *list);

int imprint_probe_printer(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    ImprintPrinterDetails *out,
    char *err_buf,
    size_t err_buf_len
);

void imprint_free_printer_details(ImprintPrinterDetails *details);

#ifdef __cplusplus
}
#endif

#endif /* IMPRINT_CUPS3_SHIM_H */
