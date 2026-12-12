#ifndef IMPRINT_CUPS3_SHIM_H
#define IMPRINT_CUPS3_SHIM_H

#include <stddef.h>
#include <stdint.h>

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

typedef struct {
    char *active_uri;
    char *document_format;   /* "image/pwg-raster" or "image/urf" */
    char *raster_type;       /* e.g. "srgb_8", "rgb_8", "cmyk_8", "sgray_8", "black_8" */
    char *media_name;        /* PWG media keyword, e.g. "iso_a4_210x297mm" */
    int media_width_mm100;
    int media_length_mm100;
    int xdpi;
    int ydpi;
    unsigned int pixel_width;
    unsigned int pixel_height;
    int is_color;
    int supports_create_job;
} ImprintRasterConfig;

typedef struct {
    int job_id;
    size_t bytes_sent;
    char *active_uri;
    char *document_format;
} ImprintPrintResult;

int imprint_query_raster_config(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    ImprintRasterConfig *out,
    char *err_buf,
    size_t err_buf_len
);

void imprint_free_raster_config(ImprintRasterConfig *cfg);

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
);

void imprint_free_buffer(uint8_t *buf);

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
);

void imprint_free_print_result(ImprintPrintResult *res);

#ifdef __cplusplus
}
#endif

#endif /* IMPRINT_CUPS3_SHIM_H */
