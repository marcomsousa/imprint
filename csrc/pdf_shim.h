#ifndef IMPRINT_PDF_SHIM_H
#define IMPRINT_PDF_SHIM_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ImprintPdfDoc ImprintPdfDoc;

enum {
    IMPRINT_PDF_OK = 0,
    IMPRINT_PDF_ERR = -1,
    IMPRINT_PDF_ERR_ENCRYPTED = -2,
};

enum {
    IMPRINT_ORIENT_AUTO = 0,
    IMPRINT_ORIENT_PORTRAIT = 1,
    IMPRINT_ORIENT_LANDSCAPE = 2,
};

enum {
    IMPRINT_SCALE_FIT = 0,
    IMPRINT_SCALE_ACTUAL = 1,
    IMPRINT_SCALE_FILL = 2,
};

int imprint_pdf_open(
    const char *path,
    const char *password,
    ImprintPdfDoc **out,
    char *err_buf,
    size_t err_buf_len
);

void imprint_pdf_close(ImprintPdfDoc *doc);

int imprint_pdf_page_count(const ImprintPdfDoc *doc);

int imprint_pdf_page_size(
    const ImprintPdfDoc *doc,
    int page_index,
    double *width_pts,
    double *height_pts
);

void imprint_pdf_title(
    const ImprintPdfDoc *doc,
    char *buf,
    size_t buf_len
);

typedef struct {
    int margin_top_mm100;
    int margin_bottom_mm100;
    int margin_left_mm100;
    int margin_right_mm100;
} ImprintPageMargins;

int imprint_pdf_render_sheet(
    const ImprintPdfDoc *doc,
    const int *page_indices,
    size_t num_pages,
    int pages_per_sheet,       /* 1, 2, or 4 */
    unsigned int target_width_px,
    unsigned int target_height_px,
    double xdpi,
    double ydpi,
    int orientation,
    int scaling,
    const ImprintPageMargins *margins, /* NULL = zero margins */
    int for_printing,
    int grayscale,
    uint8_t **out_data,
    int *out_stride,
    char *err_buf,
    size_t err_buf_len
);

int imprint_pdf_render_page(
    const ImprintPdfDoc *doc,
    int page_index,
    unsigned int target_width_px,
    unsigned int target_height_px,
    double xdpi,
    double ydpi,
    int orientation,
    int scaling,
    int for_printing,
    int grayscale,
    uint8_t **out_data,
    int *out_stride,
    char *err_buf,
    size_t err_buf_len
);

#ifdef __cplusplus
}
#endif

#endif /* IMPRINT_PDF_SHIM_H */
