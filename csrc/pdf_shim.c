#include "pdf_shim.h"

#include <cairo.h>
#include <glib.h>
#include <poppler.h>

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
    if (!doc || !doc->poppler || !out_data || !out_stride ||
        target_width_px == 0 || target_height_px == 0 || xdpi <= 0.0 || ydpi <= 0.0) {
        set_pdf_err(err_buf, err_buf_len, "Invalid arguments to render PDF page");
        return -1;
    }
    *out_data = NULL;
    *out_stride = 0;

    int n = poppler_document_get_n_pages(doc->poppler);
    if (page_index < 0 || page_index >= n) {
        set_pdf_err(err_buf, err_buf_len, "PDF page index is out of range");
        return -1;
    }

    PopplerPage *page = poppler_document_get_page(doc->poppler, page_index);
    if (!page) {
        set_pdf_err(err_buf, err_buf_len, "Failed to load PDF page");
        return -1;
    }

    double pdf_w = 0.0;
    double pdf_h = 0.0;
    poppler_page_get_size(page, &pdf_w, &pdf_h);
    if (pdf_w <= 0.0 || pdf_h <= 0.0) {
        g_object_unref(page);
        set_pdf_err(err_buf, err_buf_len, "PDF page reports zero dimensions");
        return -1;
    }

    cairo_surface_t *surface = cairo_image_surface_create(
        CAIRO_FORMAT_RGB24,
        (int)target_width_px,
        (int)target_height_px
    );
    if (cairo_surface_status(surface) != CAIRO_STATUS_SUCCESS) {
        cairo_surface_destroy(surface);
        g_object_unref(page);
        set_pdf_err(err_buf, err_buf_len, "Failed to create Cairo surface for PDF page");
        return -1;
    }

    cairo_t *cr = cairo_create(surface);
    if (cairo_status(cr) != CAIRO_STATUS_SUCCESS) {
        cairo_destroy(cr);
        cairo_surface_destroy(surface);
        g_object_unref(page);
        set_pdf_err(err_buf, err_buf_len, "Failed to create Cairo context for PDF page");
        return -1;
    }

    /* Paint pure white paper background */
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_paint(cr);

    double sheet_pts_w = ((double)target_width_px * 72.0) / xdpi;
    double sheet_pts_h = ((double)target_height_px * 72.0) / ydpi;

    int rotate_90 = 0;
    if (orientation == IMPRINT_ORIENT_LANDSCAPE) {
        rotate_90 = 1;
    } else if (orientation == IMPRINT_ORIENT_AUTO) {
        int pdf_is_landscape = (pdf_w > pdf_h) ? 1 : 0;
        int sheet_is_landscape = (sheet_pts_w > sheet_pts_h) ? 1 : 0;
        rotate_90 = (pdf_is_landscape != sheet_is_landscape) ? 1 : 0;
    }

    double eff_w = rotate_90 ? pdf_h : pdf_w;
    double eff_h = rotate_90 ? pdf_w : pdf_h;

    double scale = 1.0;
    if (scaling == IMPRINT_SCALE_ACTUAL) {
        scale = 1.0;
    } else if (scaling == IMPRINT_SCALE_FILL) {
        scale = fmax(sheet_pts_w / eff_w, sheet_pts_h / eff_h);
    } else {
        scale = fmin(sheet_pts_w / eff_w, sheet_pts_h / eff_h);
    }

    cairo_translate(cr, (double)target_width_px * 0.5, (double)target_height_px * 0.5);
    cairo_scale(cr, (xdpi / 72.0) * scale, (ydpi / 72.0) * scale);
    if (rotate_90) {
        cairo_rotate(cr, -M_PI * 0.5);
    }
    cairo_translate(cr, -pdf_w * 0.5, -pdf_h * 0.5);

    if (for_printing) {
        poppler_page_render_for_printing(page, cr);
    } else {
        poppler_page_render(page, cr);
    }

    cairo_surface_flush(surface);
    cairo_status_t status = cairo_status(cr);
    cairo_destroy(cr);
    g_object_unref(page);

    if (status != CAIRO_STATUS_SUCCESS) {
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, cairo_status_to_string(status));
        return -1;
    }

    int stride = cairo_image_surface_get_stride(surface);
    const uint8_t *src_data = cairo_image_surface_get_data(surface);
    if (!src_data || stride <= 0) {
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, "Invalid rendered Cairo surface data");
        return -1;
    }

    size_t total_bytes = (size_t)stride * (size_t)target_height_px;
    uint8_t *copy = malloc(total_bytes);
    if (!copy) {
        cairo_surface_destroy(surface);
        set_pdf_err(err_buf, err_buf_len, "Out of memory copying rendered PDF page");
        return -1;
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
    return 0;
}
