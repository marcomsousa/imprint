#include "pdf_shim.h"

#include <cairo.h>
#include <glib.h>
#include <poppler.h>

#include <limits.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

struct ImprintPdfDoc {
    PopplerDocument *poppler;
};

static void set_pdf_err(char *err_buf, size_t err_buf_len, const char *msg) {
    if (!err_buf || err_buf_len == 0) {
        return;
    }
    snprintf(err_buf, err_buf_len, "%s", msg ? msg : "Unknown PDF error");
}

int imprint_pdf_open(
    const char *path,
    const char *password,
    ImprintPdfDoc **out,
    char *err_buf,
    size_t err_buf_len
) {
    if (!path || !path[0] || !out) {
        set_pdf_err(err_buf, err_buf_len, "Invalid arguments to open PDF");
        return -1;
    }
    *out = NULL;

    gchar *abs_path = g_canonicalize_filename(path, NULL);
    if (!abs_path) {
        set_pdf_err(err_buf, err_buf_len, "Failed to resolve PDF file path");
        return -1;
    }

    GError *gerr = NULL;
    gchar *uri = g_filename_to_uri(abs_path, NULL, &gerr);
    g_free(abs_path);
    if (!uri) {
        set_pdf_err(err_buf, err_buf_len, gerr ? gerr->message : "Invalid PDF file URI");
        if (gerr) {
            g_error_free(gerr);
        }
        return -1;
    }

    PopplerDocument *poppler = poppler_document_new_from_file(uri, password && password[0] ? password : NULL, &gerr);
    g_free(uri);
    if (!poppler) {
        int rc = (gerr && g_error_matches(gerr, POPPLER_ERROR, POPPLER_ERROR_ENCRYPTED))
            ? IMPRINT_PDF_ERR_ENCRYPTED
            : IMPRINT_PDF_ERR;
        set_pdf_err(err_buf, err_buf_len, gerr ? gerr->message : "Unable to open PDF document");
        if (gerr) {
            g_error_free(gerr);
        }
        return rc;
    }

    ImprintPdfDoc *doc = calloc(1, sizeof(ImprintPdfDoc));
    if (!doc) {
        g_object_unref(poppler);
        set_pdf_err(err_buf, err_buf_len, "Out of memory allocating PDF handle");
        return -1;
    }
    doc->poppler = poppler;
    *out = doc;
    return 0;
}

void imprint_pdf_close(ImprintPdfDoc *doc) {
    if (!doc) {
        return;
    }
    if (doc->poppler) {
        g_object_unref(doc->poppler);
        doc->poppler = NULL;
    }
    free(doc);
}

int imprint_pdf_page_count(const ImprintPdfDoc *doc) {
    if (!doc || !doc->poppler) {
        return 0;
    }
    return poppler_document_get_n_pages(doc->poppler);
}

int imprint_pdf_page_size(
    const ImprintPdfDoc *doc,
    int page_index,
    double *width_pts,
    double *height_pts
) {
    if (!doc || !doc->poppler || !width_pts || !height_pts) {
        return -1;
    }
    int n = poppler_document_get_n_pages(doc->poppler);
    if (page_index < 0 || page_index >= n) {
        return -1;
    }
    PopplerPage *page = poppler_document_get_page(doc->poppler, page_index);
    if (!page) {
        return -1;
    }
    double w = 0.0;
    double h = 0.0;
    poppler_page_get_size(page, &w, &h);
    g_object_unref(page);
    *width_pts = w;
    *height_pts = h;
    return 0;
}

void imprint_pdf_title(
    const ImprintPdfDoc *doc,
    char *buf,
    size_t buf_len
) {
    if (!buf || buf_len == 0) {
        return;
    }
    buf[0] = '\0';
    if (!doc || !doc->poppler) {
        return;
    }
    gchar *title = poppler_document_get_title(doc->poppler);
    if (title) {
        snprintf(buf, buf_len, "%s", title);
        g_free(title);
    }
}

static double clamped_margin_pts(int margin_mm100) {
    return margin_mm100 > 0 ? ((double)margin_mm100 * 72.0) / 2540.0 : 0.0;
}

int imprint_pdf_render_sheet(
    const ImprintPdfDoc *doc,
    const int *page_indices,
    size_t num_pages,
    int pages_per_sheet,
    unsigned int target_width_px,
    unsigned int target_height_px,
    double xdpi,
    double ydpi,
    int orientation,
    int scaling,
    const ImprintPageMargins *margins,
    int for_printing,
    int grayscale,
    uint8_t **out_data,
    int *out_stride,
    char *err_buf,
    size_t err_buf_len
) {
    if (!doc || !doc->poppler || !out_data || !out_stride ||
        target_width_px == 0 || target_height_px == 0 ||
        target_width_px > (unsigned int)INT_MAX ||
        target_height_px > (unsigned int)INT_MAX ||
        !isfinite(xdpi) || !isfinite(ydpi) || xdpi <= 0.0 || ydpi <= 0.0) {
        set_pdf_err(err_buf, err_buf_len, "Invalid arguments to render PDF sheet");
        return IMPRINT_PDF_ERR;
    }
    if (pages_per_sheet != 1 && pages_per_sheet != 2 && pages_per_sheet != 4) {
        set_pdf_err(err_buf, err_buf_len, "Unsupported pages per sheet value");
        return IMPRINT_PDF_ERR;
    }
    if (num_pages > 0 && !page_indices) {
        set_pdf_err(err_buf, err_buf_len, "Invalid page indices array for PDF sheet");
        return IMPRINT_PDF_ERR;
    }
    *out_data = NULL;
    *out_stride = 0;

    double phys_pts_w = ((double)target_width_px * 72.0) / xdpi;
    double phys_pts_h = ((double)target_height_px * 72.0) / ydpi;
    if (!isfinite(phys_pts_w) || !isfinite(phys_pts_h) ||
        phys_pts_w <= 0.0 || phys_pts_h <= 0.0) {
        set_pdf_err(err_buf, err_buf_len, "Invalid PDF sheet dimensions");
        return IMPRINT_PDF_ERR;
    }

    int total_pages = poppler_document_get_n_pages(doc->poppler);
    size_t capacity = (size_t)pages_per_sheet;
    size_t render_count = num_pages < capacity ? num_pages : capacity;

    for (size_t i = 0; i < render_count; i++) {
        if (page_indices[i] < 0 || page_indices[i] >= total_pages) {
            set_pdf_err(err_buf, err_buf_len, "PDF page index is out of range");
            return IMPRINT_PDF_ERR;
        }
    }

    int logical_is_landscape = 0;
    if (orientation == IMPRINT_ORIENT_LANDSCAPE) {
        logical_is_landscape = 1;
    } else if (orientation == IMPRINT_ORIENT_PORTRAIT) {
        logical_is_landscape = 0;
    } else {
        double pdf0_w = 0.0;
        double pdf0_h = 0.0;
        if (render_count > 0) {
            PopplerPage *first_page = poppler_document_get_page(doc->poppler, page_indices[0]);
            if (first_page) {
                poppler_page_get_size(first_page, &pdf0_w, &pdf0_h);
                g_object_unref(first_page);
            }
        }
        int pdf0_is_landscape = (pdf0_w > pdf0_h) ? 1 : 0;
        logical_is_landscape = (pages_per_sheet == 2) ? !pdf0_is_landscape : pdf0_is_landscape;
    }

    int is_square = (fabs(phys_pts_w - phys_pts_h) <= 0.5) ? 1 : 0;
    int target_is_landscape = (phys_pts_w > phys_pts_h) ? 1 : 0;
    int rotate_sheet = (!is_square && logical_is_landscape != target_is_landscape) ? 1 : 0;

    double pm_top = 0.0;
    double pm_bottom = 0.0;
    double pm_left = 0.0;
    double pm_right = 0.0;
    if (margins) {
        pm_top = clamped_margin_pts(margins->margin_top_mm100);
        pm_bottom = clamped_margin_pts(margins->margin_bottom_mm100);
        pm_left = clamped_margin_pts(margins->margin_left_mm100);
        pm_right = clamped_margin_pts(margins->margin_right_mm100);
        if (pm_left + pm_right >= 0.8 * phys_pts_w) {
            pm_left = 0.0;
            pm_right = 0.0;
        }
        if (pm_top + pm_bottom >= 0.8 * phys_pts_h) {
            pm_top = 0.0;
            pm_bottom = 0.0;
        }
    }

    double logical_w = rotate_sheet ? phys_pts_h : phys_pts_w;
    double logical_h = rotate_sheet ? phys_pts_w : phys_pts_h;
    double lm_top = rotate_sheet ? pm_left : pm_top;
    double lm_bottom = rotate_sheet ? pm_right : pm_bottom;
    double lm_left = rotate_sheet ? pm_bottom : pm_left;
    double lm_right = rotate_sheet ? pm_top : pm_right;

    double box_x = lm_left;
    double box_y = lm_top;
    double box_w = logical_w - lm_left - lm_right;
    double box_h = logical_h - lm_top - lm_bottom;
    if (box_w <= 0.0 || box_h <= 0.0) {
        set_pdf_err(err_buf, err_buf_len, "Invalid printable box dimensions");
        return IMPRINT_PDF_ERR;
    }

    int cols = 1;
    int rows = 1;
    double gap_pts = 0.0;
    if (pages_per_sheet == 2) {
        if (box_w <= box_h) {
            cols = 1;
            rows = 2;
        } else {
            cols = 2;
            rows = 1;
        }
        gap_pts = 6.0;
    } else if (pages_per_sheet == 4) {
        cols = 2;
        rows = 2;
        gap_pts = 6.0;
    }

    double cell_w = (box_w - gap_pts * (double)(cols - 1)) / (double)cols;
    double cell_h = (box_h - gap_pts * (double)(rows - 1)) / (double)rows;
    if (cell_w <= 0.0 || cell_h <= 0.0) {
        set_pdf_err(err_buf, err_buf_len, "Degenerate N-up cell dimensions");
        return IMPRINT_PDF_ERR;
    }

    cairo_surface_t *surface = cairo_image_surface_create(
        CAIRO_FORMAT_RGB24,
        (int)target_width_px,
        (int)target_height_px
    );
    if (cairo_surface_status(surface) != CAIRO_STATUS_SUCCESS) {
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, "Failed to create Cairo surface for PDF sheet");
        return IMPRINT_PDF_ERR;
    }

    cairo_t *cr = cairo_create(surface);
    if (cairo_status(cr) != CAIRO_STATUS_SUCCESS) {
        cairo_destroy(cr);
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, "Failed to create Cairo context for PDF sheet");
        return IMPRINT_PDF_ERR;
    }

    /* Paint pure white paper background */
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_paint(cr);

    double px_per_pt_x = xdpi / 72.0;
    double px_per_pt_y = ydpi / 72.0;

    /* Scale into isotropic logical points first so -90 deg CCW stays exact even when xdpi != ydpi. */
    cairo_save(cr);
    cairo_scale(cr, px_per_pt_x, px_per_pt_y);
    if (rotate_sheet) {
        cairo_translate(cr, 0.0, phys_pts_h);
        cairo_rotate(cr, -M_PI * 0.5);
    }

    for (size_t i = 0; i < render_count; i++) {
        int col = (int)(i % (size_t)cols);
        int row = (int)(i / (size_t)cols);
        double cx = box_x + (double)col * (cell_w + gap_pts);
        double cy = box_y + (double)row * (cell_h + gap_pts);

        PopplerPage *page = poppler_document_get_page(doc->poppler, page_indices[i]);
        if (!page) {
            cairo_restore(cr);
            cairo_destroy(cr);
            cairo_surface_destroy(surface);
            set_pdf_err(err_buf, err_buf_len, "Failed to load PDF page");
            return IMPRINT_PDF_ERR;
        }

        double pdf_w = 0.0;
        double pdf_h = 0.0;
        poppler_page_get_size(page, &pdf_w, &pdf_h);
        if (!isfinite(pdf_w) || !isfinite(pdf_h) || pdf_w <= 0.0 || pdf_h <= 0.0) {
            g_object_unref(page);
            cairo_restore(cr);
            cairo_destroy(cr);
            cairo_surface_destroy(surface);
            set_pdf_err(err_buf, err_buf_len, "PDF page reports zero dimensions");
            return IMPRINT_PDF_ERR;
        }

        int page_rotate_90 = 0;
        if (orientation == IMPRINT_ORIENT_AUTO) {
            int pdf_is_landscape = (pdf_w > pdf_h) ? 1 : 0;
            int cell_is_landscape = (cell_w > cell_h) ? 1 : 0;
            page_rotate_90 = (pdf_is_landscape != cell_is_landscape) ? 1 : 0;
        }

        double eff_w = page_rotate_90 ? pdf_h : pdf_w;
        double eff_h = page_rotate_90 ? pdf_w : pdf_h;

        double scale = 1.0;
        if (scaling == IMPRINT_SCALE_ACTUAL) {
            scale = 1.0;
        } else if (scaling == IMPRINT_SCALE_FILL) {
            scale = fmax(cell_w / eff_w, cell_h / eff_h);
        } else {
            scale = fmin(cell_w / eff_w, cell_h / eff_h);
        }

        cairo_save(cr);
        cairo_rectangle(cr, cx, cy, cell_w, cell_h);
        cairo_clip(cr);

        cairo_translate(cr, cx + cell_w * 0.5, cy + cell_h * 0.5);
        cairo_scale(cr, scale, scale);
        if (page_rotate_90) {
            cairo_rotate(cr, -M_PI * 0.5);
        }
        cairo_translate(cr, -pdf_w * 0.5, -pdf_h * 0.5);

        if (for_printing) {
            poppler_page_render_for_printing(page, cr);
        } else {
            poppler_page_render(page, cr);
        }

        cairo_restore(cr);
        g_object_unref(page);

        cairo_status_t cell_status = cairo_status(cr);
        if (cell_status != CAIRO_STATUS_SUCCESS) {
            cairo_restore(cr);
            cairo_destroy(cr);
            cairo_surface_destroy(surface);
            set_pdf_err(err_buf, err_buf_len, cairo_status_to_string(cell_status));
            return IMPRINT_PDF_ERR;
        }
    }

    cairo_restore(cr);

    cairo_surface_flush(surface);
    cairo_status_t status = cairo_status(cr);
    cairo_destroy(cr);

    if (status != CAIRO_STATUS_SUCCESS) {
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, cairo_status_to_string(status));
        return IMPRINT_PDF_ERR;
    }

    int stride = cairo_image_surface_get_stride(surface);
    const uint8_t *src_data = cairo_image_surface_get_data(surface);
    if (!src_data || stride <= 0 || (size_t)target_width_px > (size_t)stride / 4u) {
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, "Invalid rendered Cairo surface data");
        return IMPRINT_PDF_ERR;
    }

    if ((size_t)stride > SIZE_MAX / (size_t)target_height_px) {
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, "Rendered PDF surface size overflow");
        return IMPRINT_PDF_ERR;
    }

    size_t total_bytes = (size_t)stride * (size_t)target_height_px;
    uint8_t *copy = malloc(total_bytes);
    if (!copy) {
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, "Out of memory copying rendered PDF sheet");
        return IMPRINT_PDF_ERR;
    }
    memcpy(copy, src_data, total_bytes);
    cairo_surface_destroy(surface);

    if (grayscale) {
        for (unsigned int y = 0; y < target_height_px; y++) {
            uint32_t *row = (uint32_t *)(void *)(copy + (size_t)y * (size_t)stride);
            for (unsigned int x = 0; x < target_width_px; x++) {
                uint32_t px = row[x];
                uint32_t r = (px >> 16) & 0xffu;
                uint32_t g = (px >> 8) & 0xffu;
                uint32_t b = px & 0xffu;
                uint32_t lum = (77u * r + 150u * g + 29u * b) >> 8;
                row[x] = (lum << 16) | (lum << 8) | lum;
            }
        }
    }

    *out_data = copy;
    *out_stride = stride;
    return IMPRINT_PDF_OK;
}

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
) {
    return imprint_pdf_render_sheet(
        doc,
        &page_index,
        1,
        1,
        target_width_px,
        target_height_px,
        xdpi,
        ydpi,
        orientation,
        scaling,
        NULL,
        for_printing,
        grayscale,
        out_data,
        out_stride,
        err_buf,
        err_buf_len
    );
}
