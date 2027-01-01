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
    char *sides_default;
    char *print_qualities;
    char *print_quality_default;
    char *media_types;
    char *media_type_default;
    char *media_sources;        /* CSV of media-source-supported */
    char *media_source_default; /* media-source-default or media-col-default.media-source */
    char *media_supported;
    char *media_ready;
    char *media_default;
    int margin_top_mm100;       /* non-borderless hardware margin in 1/100 mm (-1 if unreported) */
    int margin_bottom_mm100;
    int margin_left_mm100;
    int margin_right_mm100;
    int supports_borderless;    /* 1 iff all 4 media-{top,bottom,left,right}-margin-supported contain 0 */
    char *pwg_raster_types;
    int copies_max;
    int supports_create_job;
    char *operations_supported;
    char *identify_actions;
    int supports_identify_printer;
    ImprintMarker *markers;
    size_t num_markers;
} ImprintPrinterDetails;

typedef struct {
    const char *media_name;     /* NULL or empty = auto/default */
    const char *media_type;     /* NULL or empty = printer default */
    const char *media_source;   /* NULL or empty = omit */
    int borderless;             /* 1 = request 0 margins via media-col; 0 = omit margin override */
    const char *color_mode;     /* NULL or empty = auto/default */
    const char *sides;          /* NULL or empty = "one-sided" */
    int print_quality;          /* 0 = normal (4); 3=draft, 4=normal, 5=high */
    int resolution_dpi;         /* 0 = auto (prefer 300 or requested) */
    int copies;                 /* <= 0 treated as 1 */
    int orientation_requested;  /* 0 = omit; 3=portrait, 4=landscape, 5/6=reverse */
    const char *print_scaling;  /* NULL or empty = omit; "fit", "none", "fill" */
    const int *page_range_lowers;
    const int *page_range_uppers;
    int num_page_ranges;
} ImprintPrintOptions;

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

int imprint_identify_printer(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    const char *action,
    const char *message,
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

int imprint_resolve_media_dimensions(
    const char *media_name,
    int *width_mm100,
    int *length_mm100
);

int imprint_query_raster_config(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    ImprintRasterConfig *out,
    char *err_buf,
    size_t err_buf_len
);

int imprint_query_raster_config_with_options(
    const char *uri,
    const char *fallback_uri,
    int timeout_ms,
    const ImprintPrintOptions *opts,
    ImprintRasterConfig *out,
    char *err_buf,
    size_t err_buf_len
);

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

typedef struct ImprintRasterStream ImprintRasterStream;

int imprint_raster_stream_new(
    const ImprintRasterConfig *cfg,
    const ImprintPrintOptions *opts,
    unsigned int total_pages,
    ImprintRasterStream **out,
    char *err_buf,
    size_t err_buf_len
);

int imprint_raster_stream_write_page(
    ImprintRasterStream *stream,
    const uint8_t *cairo_xrgb_data,
    int stride,
    unsigned int width,
    unsigned int height,
    char *err_buf,
    size_t err_buf_len
);

int imprint_raster_stream_finish(
    ImprintRasterStream *stream,
    uint8_t **out_data,
    size_t *out_len,
    char *err_buf,
    size_t err_buf_len
);

void imprint_raster_stream_free(ImprintRasterStream *stream);

typedef struct ImprintLiveRasterJob ImprintLiveRasterJob;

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
);

int imprint_live_raster_job_write_page(
    ImprintLiveRasterJob *job,
    const uint8_t *cairo_xrgb_data,
    int stride,
    unsigned int width,
    unsigned int height,
    char *err_buf,
    size_t err_buf_len
);

int imprint_live_raster_job_finish(
    ImprintLiveRasterJob *job,
    ImprintPrintResult *out,
    char *err_buf,
    size_t err_buf_len
);

void imprint_live_raster_job_cancel(ImprintLiveRasterJob *job);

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
);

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
