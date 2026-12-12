use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_int, c_uint};
use std::path::Path;

use crate::cups::{
    self, CupsError, PageOrientation, PageScaling, PrintJobOptions, PrintJobResult,
    PrinterDetails, RasterConfig, RasterStream,
};
use crate::test_page::{self, RenderedPage};

enum ImprintPdfDoc {}

unsafe extern "C" {
    fn imprint_pdf_open(
        path: *const c_char,
        password: *const c_char,
        out: *mut *mut ImprintPdfDoc,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_pdf_close(doc: *mut ImprintPdfDoc);
    fn imprint_pdf_page_count(doc: *const ImprintPdfDoc) -> c_int;
    #[cfg(test)]
    fn imprint_pdf_page_size(
        doc: *const ImprintPdfDoc,
        page_index: c_int,
        width_pts: *mut c_double,
        height_pts: *mut c_double,
    ) -> c_int;
    fn imprint_pdf_title(doc: *const ImprintPdfDoc, buf: *mut c_char, buf_len: usize);
    fn imprint_pdf_render_page(
        doc: *const ImprintPdfDoc,
        page_index: c_int,
        target_width_px: c_uint,
        target_height_px: c_uint,
        xdpi: c_double,
        ydpi: c_double,
        orientation: c_int,
        scaling: c_int,
        for_printing: c_int,
        grayscale: c_int,
        out_data: *mut *mut u8,
        out_stride: *mut c_int,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_free_buffer(buf: *mut u8);
}

fn c_err_message(err_buf: &[u8], fallback: &str) -> CupsError {
    let msg = unsafe { CStr::from_ptr(err_buf.as_ptr() as *const c_char) }
        .to_string_lossy()
        .into_owned();
    CupsError {
        message: if msg.is_empty() {
            fallback.to_string()
        } else {
            msg
        },
    }
}

pub struct PdfDocument {
    ptr: *mut ImprintPdfDoc,
}

unsafe impl Send for PdfDocument {}

impl PdfDocument {
    pub fn open(path: &Path) -> Result<Self, CupsError> {
        let path_str = path.to_str().ok_or_else(|| CupsError {
            message: "PDF file path contains invalid UTF-8".to_string(),
        })?;
        let c_path = CString::new(path_str).map_err(|_| CupsError {
            message: "PDF file path contains invalid NUL byte".to_string(),
        })?;

        let mut ptr: *mut ImprintPdfDoc = std::ptr::null_mut();
        let mut err_buf = vec![0u8; 512];
        let rc = unsafe {
            imprint_pdf_open(
                c_path.as_ptr(),
                std::ptr::null(),
                &mut ptr,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };
        if rc != 0 || ptr.is_null() {
            if !ptr.is_null() {
                unsafe { imprint_pdf_close(ptr) };
            }
            return Err(c_err_message(&err_buf, "Failed to open PDF document"));
        }

        let doc = Self { ptr };
        if doc.page_count() == 0 {
            return Err(CupsError {
                message: "PDF document has no printable pages".to_string(),
            });
        }
        Ok(doc)
    }

    pub fn page_count(&self) -> usize {
        let n = unsafe { imprint_pdf_page_count(self.ptr) };
        usize::try_from(n).unwrap_or(0)
    }

    #[cfg(test)]
    pub fn page_size_pts(&self, page_index: usize) -> Option<(f64, f64)> {
        let mut w: c_double = 0.0;
        let mut h: c_double = 0.0;
        let rc = unsafe {
            imprint_pdf_page_size(self.ptr, page_index as c_int, &mut w, &mut h)
        };
        if rc == 0 && w > 0.0 && h > 0.0 {
            Some((w, h))
        } else {
            None
        }
    }

    pub fn title(&self) -> Option<String> {
        let mut buf = vec![0u8; 256];
        unsafe { imprint_pdf_title(self.ptr, buf.as_mut_ptr() as *mut c_char, buf.len()) };
        let s = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) }
            .to_string_lossy()
            .trim()
            .to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_page(
        &self,
        page_index: usize,
        width_px: u32,
        height_px: u32,
        xdpi: f64,
        ydpi: f64,
        orientation: PageOrientation,
        scaling: PageScaling,
        for_printing: bool,
        grayscale: bool,
    ) -> Result<RenderedPage, CupsError> {
        let idx = c_int::try_from(page_index).map_err(|_| CupsError {
            message: "Page index out of range".to_string(),
        })?;
        let orient_code = match orientation {
            PageOrientation::Auto => 0,
            PageOrientation::Portrait => 1,
            PageOrientation::Landscape => 2,
        };
        let scale_code = match scaling {
            PageScaling::FitToPage => 0,
            PageScaling::ActualSize => 1,
            PageScaling::FillPage => 2,
        };

        let mut out_ptr: *mut u8 = std::ptr::null_mut();
        let mut out_stride: c_int = 0;
        let mut err_buf = vec![0u8; 512];

        let rc = unsafe {
            imprint_pdf_render_page(
                self.ptr,
                idx,
                width_px as c_uint,
                height_px as c_uint,
                xdpi as c_double,
                ydpi as c_double,
                orient_code,
                scale_code,
                if for_printing { 1 } else { 0 },
                if grayscale { 1 } else { 0 },
                &mut out_ptr,
                &mut out_stride,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };

        if rc != 0 || out_ptr.is_null() || out_stride <= 0 {
            if !out_ptr.is_null() {
                unsafe { imprint_free_buffer(out_ptr) };
            }
            return Err(c_err_message(&err_buf, "Failed to render PDF page"));
        }

        let total = (out_stride as usize).saturating_mul(height_px as usize);
        let data = unsafe { std::slice::from_raw_parts(out_ptr, total) }.to_vec();
        unsafe { imprint_free_buffer(out_ptr) };

        Ok(RenderedPage {
            data,
            stride: out_stride,
            width: width_px,
            height: height_px,
        })
    }

    pub fn render_preview_page(
        &self,
        page_index: usize,
        sheet_width_mm100: i32,
        sheet_length_mm100: i32,
        max_dim_px: u32,
        opts: &PrintJobOptions,
    ) -> Result<RenderedPage, CupsError> {
        let w_pts = (sheet_width_mm100.max(1000) as f64) * 72.0 / 2540.0;
        let h_pts = (sheet_length_mm100.max(1000) as f64) * 72.0 / 2540.0;
        let dpi = (max_dim_px as f64 * 72.0 / w_pts.max(h_pts)).clamp(36.0, 300.0);
        let width_px = ((w_pts * dpi) / 72.0).round().max(1.0) as u32;
        let height_px = ((h_pts * dpi) / 72.0).round().max(1.0) as u32;

        self.render_page(
            page_index,
            width_px,
            height_px,
            dpi,
            dpi,
            opts.orientation,
            opts.scaling,
            false,
            opts.is_monochrome(),
        )
    }
}

impl Drop for PdfDocument {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { imprint_pdf_close(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

pub fn parse_page_range(spec: &str, total_pages: usize) -> Result<Vec<usize>, CupsError> {
    if total_pages == 0 {
        return Err(CupsError {
            message: "Document has 0 pages".to_string(),
        });
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return Ok((0..total_pages).collect());
    }

    let mut pages = Vec::new();
    for raw_part in trimmed.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(CupsError {
                message: format!("Invalid page range '{spec}' (empty entry)"),
            });
        }
        if let Some((start_s, end_s)) = part.split_once('-') {
            let start = if start_s.trim().is_empty() {
                1usize
            } else {
                start_s.trim().parse::<usize>().map_err(|_| CupsError {
                    message: format!("Invalid page number '{}' in '{spec}'", start_s.trim()),
                })?
            };
            let end = if end_s.trim().is_empty() {
                total_pages
            } else {
                end_s.trim().parse::<usize>().map_err(|_| CupsError {
                    message: format!("Invalid page number '{}' in '{spec}'", end_s.trim()),
                })?
            };
            if start == 0 || end == 0 || start > total_pages || end > total_pages {
                return Err(CupsError {
                    message: format!(
                        "Page range '{part}' is outside valid pages 1–{total_pages}"
                    ),
                });
            }
            if start > end {
                return Err(CupsError {
                    message: format!("Reversed page range '{part}' (start > end)"),
                });
            }
            for p in start..=end {
                pages.push(p - 1);
            }
        } else {
            let p = part.parse::<usize>().map_err(|_| CupsError {
                message: format!("Invalid page number '{part}' in '{spec}'"),
            })?;
            if p == 0 || p > total_pages {
                return Err(CupsError {
                    message: format!("Page {p} is outside valid pages 1–{total_pages}"),
                });
            }
            pages.push(p - 1);
        }
    }

    if pages.is_empty() {
        return Err(CupsError {
            message: "No pages selected".to_string(),
        });
    }
    Ok(pages)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfPrintSummary {
    pub pages_printed: usize,
    pub total_sheets: usize,
    pub result: PrintJobResult,
}

#[allow(clippy::too_many_arguments)]
pub fn print_pdf<F>(
    uri: &str,
    fallback_uri: Option<&str>,
    details: Option<&PrinterDetails>,
    pdf_path: &Path,
    opts: &PrintJobOptions,
    dry_run: bool,
    save_preview_png: Option<&Path>,
    on_progress: F,
) -> Result<PdfPrintSummary, CupsError>
where
    F: Fn(usize, usize),
{
    let effective_dry_run = dry_run || test_page::is_env_dry_run();
    let doc = PdfDocument::open(pdf_path)?;
    let selected_pages = parse_page_range(&opts.page_range, doc.page_count())?;
    let pages_per_copy = selected_pages.len();

    let job_name = pdf_path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imprint PDF Job");

    let raster_res = cups::query_raster_config_with_options(uri, fallback_uri, 10_000, Some(opts));
    let copies_requested = opts.copies.max(1);
    let printer_copies_max = details.map_or(99, |d| d.copies_max.max(1));

    match raster_res {
        Ok(cfg) => {
            let emulate_copies = copies_requested > 1 && printer_copies_max <= 1;
            let loop_copies = if emulate_copies {
                copies_requested as usize
            } else {
                1
            };
            let total_raster_pages = pages_per_copy * loop_copies;
            let total_sheets = pages_per_copy * (copies_requested as usize);

            let mut submit_opts = opts.clone();
            if emulate_copies {
                submit_opts.copies = 1;
            }

            let total_u32 = u32::try_from(total_raster_pages).map_err(|_| CupsError {
                message: "Total page count exceeds u32 range".to_string(),
            })?;
            let mut stream = RasterStream::new(&cfg, Some(&submit_opts), total_u32)?;
            let grayscale = !cfg.is_color || opts.is_monochrome();

            let mut step = 0usize;
            for copy_idx in 0..loop_copies {
                for &page_idx in &selected_pages {
                    step += 1;
                    on_progress(step, total_raster_pages);

                    let rendered = doc.render_page(
                        page_idx,
                        cfg.pixel_width,
                        cfg.pixel_height,
                        cfg.xdpi as f64,
                        cfg.ydpi as f64,
                        opts.orientation,
                        opts.scaling,
                        true,
                        grayscale,
                    )?;
                    if copy_idx == 0 && step == 1 && let Some(png_path) = save_preview_png {
                        rendered.save_png(png_path)?;
                    }
                    stream.write_page(
                        &rendered.data,
                        rendered.stride,
                        rendered.width,
                        rendered.height,
                    )?;
                }
            }

            let payload = stream.finish()?;
            if effective_dry_run {
                let expected_magic: &[u8] = if cfg.document_format == "image/urf" {
                    b"UNIRAST\0"
                } else {
                    b"RaS2"
                };
                if !payload.starts_with(expected_magic) {
                    return Err(CupsError {
                        message: format!(
                            "Encoded {} PDF payload is missing expected magic header",
                            cfg.document_format
                        ),
                    });
                }
                return Ok(PdfPrintSummary {
                    pages_printed: pages_per_copy,
                    total_sheets,
                    result: PrintJobResult {
                        job_id: 0,
                        bytes_sent: payload.len(),
                        active_uri: cfg.active_uri.clone(),
                        document_format: cfg.document_format.clone(),
                        raster_config: cfg,
                    },
                });
            }

            let res = cups::submit_document(
                uri,
                fallback_uri,
                60_000,
                job_name,
                &cfg.document_format,
                cfg.supports_create_job,
                Some(&submit_opts),
                &cfg,
                &payload,
            )?;

            Ok(PdfPrintSummary {
                pages_printed: pages_per_copy,
                total_sheets,
                result: res,
            })
        }
        Err(raster_err) => {
            let can_direct_pdf = details.is_some_and(PrinterDetails::supports_pdf_direct);
            if !can_direct_pdf {
                return Err(raster_err);
            }
            if let Some(png_path) = save_preview_png
                && let Some(&first_page) = selected_pages.first()
            {
                let preview = doc.render_preview_page(first_page, 21000, 29700, 1200, opts)?;
                preview.save_png(png_path)?;
            }

            let pdf_bytes = std::fs::read(pdf_path).map_err(|e| CupsError {
                message: format!("Failed reading PDF {}: {e}", pdf_path.display()),
            })?;
            let supports_cj = details.is_none_or(|d| d.supports_create_job);
            let dummy_cfg = RasterConfig {
                active_uri: details.map_or_else(|| uri.to_string(), |d| d.active_uri.clone()),
                document_format: "application/pdf".to_string(),
                raster_type: "pdf".to_string(),
                media_name: opts
                    .media
                    .clone()
                    .unwrap_or_else(|| "iso_a4_210x297mm".to_string()),
                media_width_mm100: 21000,
                media_length_mm100: 29700,
                xdpi: 300,
                ydpi: 300,
                pixel_width: 0,
                pixel_height: 0,
                is_color: !opts.is_monochrome(),
                supports_create_job: supports_cj,
            };
            let total_sheets = pages_per_copy * (copies_requested as usize);

            if effective_dry_run {
                return Ok(PdfPrintSummary {
                    pages_printed: pages_per_copy,
                    total_sheets,
                    result: PrintJobResult {
                        job_id: 0,
                        bytes_sent: pdf_bytes.len(),
                        active_uri: dummy_cfg.active_uri.clone(),
                        document_format: "application/pdf".to_string(),
                        raster_config: dummy_cfg,
                    },
                });
            }

            on_progress(1, 1);
            let res = cups::submit_document(
                uri,
                fallback_uri,
                60_000,
                job_name,
                "application/pdf",
                supports_cj,
                Some(opts),
                &dummy_cfg,
                &pdf_bytes,
            )?;

            Ok(PdfPrintSummary {
                pages_printed: pages_per_copy,
                total_sheets,
                result: res,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_sample_pdf(path: &Path, pages: usize) {
        use std::fmt::Write as _;

        let mut objs: Vec<Vec<u8>> = Vec::new();
        let first_page_id = 4usize;
        let mut kids = String::new();
        for i in 0..pages {
            let page_id = first_page_id + i * 2;
            let _ = write!(kids, "{page_id} 0 R ");
        }

        objs.push(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec());
        objs.push(
            format!("2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {pages} >>\nendobj\n")
                .into_bytes(),
        );
        objs.push(
            b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>\nendobj\n"
                .to_vec(),
        );

        for i in 0..pages {
            let page_id = first_page_id + i * 2;
            let cont_id = page_id + 1;
            objs.push(
                format!(
                    "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
                     /Resources << /Font << /F1 3 0 R >> >> /Contents {cont_id} 0 R >>\nendobj\n"
                )
                .into_bytes(),
            );
            let stream = format!(
                "0.95 0.25 0.20 rg 50 620 120 120 re f \
                 0.10 0.10 0.10 rg BT /F1 24 Tf 50 560 Td (Sample Page {}) Tj ET\n",
                i + 1
            );
            objs.push(
                format!(
                    "{cont_id} 0 obj\n<< /Length {} >>\nstream\n{stream}endstream\nendobj\n",
                    stream.len()
                )
                .into_bytes(),
            );
        }

        let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = vec![0usize];
        for obj in &objs {
            offsets.push(out.len());
            out.extend_from_slice(obj);
        }
        let xref_pos = out.len();
        append_pdf_xref(&mut out, objs.len() + 1, &offsets, xref_pos);
        std::fs::write(path, out).unwrap();
    }

    fn append_pdf_xref(out: &mut Vec<u8>, total: usize, offsets: &[usize], xref_pos: usize) {
        use std::fmt::Write as _;
        let mut tail = format!("xref\n0 {total}\n0000000000 65535 f \n");
        for off in &offsets[1..] {
            let _ = writeln!(tail, "{off:010} 00000 n ");
        }
        let _ = write!(
            tail,
            "trailer\n<< /Size {total} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n"
        );
        out.extend_from_slice(tail.as_bytes());
    }

    #[test]
    fn test_parse_page_range_valid_and_invalid() {
        assert_eq!(parse_page_range("", 4).unwrap(), vec![0, 1, 2, 3]);
        assert_eq!(parse_page_range("all", 3).unwrap(), vec![0, 1, 2]);
        assert_eq!(parse_page_range("1, 3-4, 2", 5).unwrap(), vec![0, 2, 3, 1]);
        assert_eq!(parse_page_range("-2, 4-", 5).unwrap(), vec![0, 1, 3, 4]);

        assert!(parse_page_range("0", 5).is_err());
        assert!(parse_page_range("6", 5).is_err());
        assert!(parse_page_range("4-2", 5).is_err());
        assert!(parse_page_range("1,,2", 5).is_err());
        assert!(parse_page_range("abc", 5).is_err());
    }

    #[test]
    fn test_pdf_open_render_preview_and_multipage_raster() {
        let tmp = std::env::temp_dir().join(format!("imprint-pdf-test-{}.pdf", std::process::id()));
        create_sample_pdf(&tmp, 3);

        let doc = PdfDocument::open(&tmp).unwrap();
        assert_eq!(doc.page_count(), 3);
        let (w, h) = doc.page_size_pts(0).unwrap();
        assert!((w - 595.0).abs() < 1.0 && (h - 842.0).abs() < 1.0);

        // Color preview
        let mut opts = PrintJobOptions {
            color_mode: Some("color".to_string()),
            ..PrintJobOptions::default()
        };
        let color_page = doc.render_preview_page(0, 21000, 29700, 400, &opts).unwrap();
        assert!(color_page.data.as_chunks::<4>().0.iter().any(|px| px[2] > px[0].saturating_add(50)));

        // Monochrome preview guarantees R == G == B
        opts.color_mode = Some("monochrome".to_string());
        let mono_page = doc.render_preview_page(0, 21000, 29700, 400, &opts).unwrap();
        assert!(
            mono_page
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .all(|px| px[0] == px[1] && px[1] == px[2])
        );

        // Multi-page PWG Raster + Apple Raster streaming
        let cfg_pwg = RasterConfig {
            active_uri: "ipp://127.0.0.1/ipp/print".to_string(),
            document_format: "image/pwg-raster".to_string(),
            raster_type: "srgb_8".to_string(),
            media_name: "iso_a4_210x297mm".to_string(),
            media_width_mm100: 21000,
            media_length_mm100: 29700,
            xdpi: 300,
            ydpi: 300,
            pixel_width: 2480,
            pixel_height: 3507,
            is_color: true,
            supports_create_job: true,
        };
        let mut stream = RasterStream::new(&cfg_pwg, Some(&opts), 2).unwrap();
        for p in 0..2 {
            let page = doc
                .render_page(p, 2480, 3507, 300.0, 300.0, PageOrientation::Auto, PageScaling::FitToPage, true, false)
                .unwrap();
            stream.write_page(&page.data, page.stride, page.width, page.height).unwrap();
        }
        let encoded_pwg = stream.finish().unwrap();
        assert!(encoded_pwg.starts_with(b"RaS2"));

        let cfg_urf = RasterConfig {
            document_format: "image/urf".to_string(),
            raster_type: "sgray_8".to_string(),
            is_color: false,
            ..cfg_pwg
        };
        let mut urf_stream = RasterStream::new(&cfg_urf, Some(&opts), 2).unwrap();
        for p in 0..2 {
            let page = doc
                .render_page(p, 2480, 3507, 300.0, 300.0, PageOrientation::Auto, PageScaling::FitToPage, true, true)
                .unwrap();
            urf_stream.write_page(&page.data, page.stride, page.width, page.height).unwrap();
        }
        let encoded_urf = urf_stream.finish().unwrap();
        assert!(encoded_urf.starts_with(b"UNIRAST\0"));
        assert_eq!(&encoded_urf[8..12], &[0, 0, 0, 2]);

        let _ = std::fs::remove_file(&tmp);
    }
}
