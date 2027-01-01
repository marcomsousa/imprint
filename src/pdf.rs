use std::ffi::{CStr, CString};
use std::fmt;
use std::os::raw::{c_char, c_double, c_int, c_uint};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const IMPRINT_PDF_ERR_ENCRYPTED: c_int = -2;

#[derive(Debug, Clone)]
pub enum PdfOpenError {
    PasswordRequired(String),
    Other(CupsError),
}

impl fmt::Display for PdfOpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PasswordRequired(msg) => write!(f, "{msg}"),
            Self::Other(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for PdfOpenError {}

impl From<PdfOpenError> for CupsError {
    fn from(value: PdfOpenError) -> Self {
        match value {
            PdfOpenError::PasswordRequired(msg) => CupsError { message: msg },
            PdfOpenError::Other(err) => err,
        }
    }
}

use crate::cups::{
    self, CupsError, LiveRasterJob, PageMarginsMm100, PageOrientation, PageScaling, PageSubset,
    PagesPerSheet, PrintJobOptions, PrintJobResult, PrinterDetails, RasterConfig, RasterStream,
};
use crate::test_page::{self, RenderedPage};

#[derive(Debug, Clone)]
pub enum PdfPrintError {
    Canceled,
    Cups(CupsError),
}

impl fmt::Display for PdfPrintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Canceled => write!(f, "Print job canceled"),
            Self::Cups(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for PdfPrintError {}

impl From<CupsError> for PdfPrintError {
    fn from(value: CupsError) -> Self {
        Self::Cups(value)
    }
}

impl From<PdfOpenError> for PdfPrintError {
    fn from(value: PdfOpenError) -> Self {
        Self::Cups(value.into())
    }
}

enum ImprintPdfDoc {}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct CPageMargins {
    margin_top_mm100: c_int,
    margin_bottom_mm100: c_int,
    margin_left_mm100: c_int,
    margin_right_mm100: c_int,
}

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
    fn imprint_pdf_page_size(
        doc: *const ImprintPdfDoc,
        page_index: c_int,
        width_pts: *mut c_double,
        height_pts: *mut c_double,
    ) -> c_int;
    fn imprint_pdf_title(doc: *const ImprintPdfDoc, buf: *mut c_char, buf_len: usize);
    fn imprint_pdf_render_sheet(
        doc: *const ImprintPdfDoc,
        page_indices: *const c_int,
        num_pages: usize,
        pages_per_sheet: c_int,
        target_width_px: c_uint,
        target_height_px: c_uint,
        xdpi: c_double,
        ydpi: c_double,
        orientation: c_int,
        scaling: c_int,
        margins: *const CPageMargins,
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
    pub fn open(path: &Path) -> Result<Self, PdfOpenError> {
        Self::open_with_password(path, None)
    }

    pub fn open_with_password(
        path: &Path,
        password: Option<&str>,
    ) -> Result<Self, PdfOpenError> {
        let path_str = path.to_str().ok_or_else(|| {
            PdfOpenError::Other(CupsError {
                message: "PDF file path contains invalid UTF-8".to_string(),
            })
        })?;
        let c_path = CString::new(path_str).map_err(|_| {
            PdfOpenError::Other(CupsError {
                message: "PDF file path contains invalid NUL byte".to_string(),
            })
        })?;
        let c_password = match password {
            Some(pw) if !pw.is_empty() => Some(CString::new(pw).map_err(|_| {
                PdfOpenError::Other(CupsError {
                    message: "PDF password contains invalid NUL byte".to_string(),
                })
            })?),
            _ => None,
        };

        let mut ptr: *mut ImprintPdfDoc = std::ptr::null_mut();
        let mut err_buf = vec![0u8; 512];
        let rc = unsafe {
            imprint_pdf_open(
                c_path.as_ptr(),
                c_password.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
                &mut ptr,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };
        if rc == IMPRINT_PDF_ERR_ENCRYPTED {
            if !ptr.is_null() {
                unsafe { imprint_pdf_close(ptr) };
            }
            let err = c_err_message(&err_buf, "Document is encrypted");
            return Err(PdfOpenError::PasswordRequired(err.message));
        }
        if rc != 0 || ptr.is_null() {
            if !ptr.is_null() {
                unsafe { imprint_pdf_close(ptr) };
            }
            return Err(PdfOpenError::Other(c_err_message(
                &err_buf,
                "Failed to open PDF document",
            )));
        }

        let doc = Self { ptr };
        if doc.page_count() == 0 {
            return Err(PdfOpenError::Other(CupsError {
                message: "PDF document has no printable pages".to_string(),
            }));
        }
        Ok(doc)
    }

    pub fn page_count(&self) -> usize {
        let n = unsafe { imprint_pdf_page_count(self.ptr) };
        usize::try_from(n).unwrap_or(0)
    }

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

    /// Returns whether the composed logical sheet should be oriented landscape.
    /// Must stay identical to the sheet orientation rule in `csrc/pdf_shim.c`.
    pub fn logical_sheet_is_landscape(
        &self,
        page_indices: &[usize],
        opts: &PrintJobOptions,
    ) -> bool {
        match opts.orientation {
            PageOrientation::Landscape => true,
            PageOrientation::Portrait => false,
            PageOrientation::Auto => {
                let pdf0_is_landscape = page_indices
                    .first()
                    .and_then(|&idx| self.page_size_pts(idx))
                    .is_some_and(|(w, h)| w > h);
                if opts.pages_per_sheet == PagesPerSheet::Two {
                    !pdf0_is_landscape
                } else {
                    pdf0_is_landscape
                }
            }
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
    pub fn render_sheet(
        &self,
        page_indices: &[usize],
        pages_per_sheet: PagesPerSheet,
        width_px: u32,
        height_px: u32,
        xdpi: f64,
        ydpi: f64,
        orientation: PageOrientation,
        scaling: PageScaling,
        margins: PageMarginsMm100,
        for_printing: bool,
        grayscale: bool,
    ) -> Result<RenderedPage, CupsError> {
        let c_indices: Vec<c_int> = page_indices
            .iter()
            .map(|&idx| {
                c_int::try_from(idx).map_err(|_| CupsError {
                    message: "Page index out of range".to_string(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let nup = c_int::try_from(pages_per_sheet.count()).unwrap_or(1);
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
        let c_margins = CPageMargins {
            margin_top_mm100: margins.top,
            margin_bottom_mm100: margins.bottom,
            margin_left_mm100: margins.left,
            margin_right_mm100: margins.right,
        };
        let margins_ptr = if margins.is_zero() {
            std::ptr::null()
        } else {
            &c_margins
        };
        let indices_ptr = if c_indices.is_empty() {
            std::ptr::null()
        } else {
            c_indices.as_ptr()
        };

        let mut out_ptr: *mut u8 = std::ptr::null_mut();
        let mut out_stride: c_int = 0;
        let mut err_buf = vec![0u8; 512];

        let rc = unsafe {
            imprint_pdf_render_sheet(
                self.ptr,
                indices_ptr,
                c_indices.len(),
                nup,
                width_px as c_uint,
                height_px as c_uint,
                xdpi as c_double,
                ydpi as c_double,
                orient_code,
                scale_code,
                margins_ptr,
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
            return Err(c_err_message(&err_buf, "Failed to render PDF sheet"));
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

    pub fn render_preview_sheet(
        &self,
        page_indices: &[usize],
        sheet_width_mm100: i32,
        sheet_length_mm100: i32,
        margins: PageMarginsMm100,
        max_dim_px: u32,
        opts: &PrintJobOptions,
    ) -> Result<RenderedPage, CupsError> {
        let phys_w = sheet_width_mm100.max(1000);
        let phys_h = sheet_length_mm100.max(1000);
        let want_landscape = self.logical_sheet_is_landscape(page_indices, opts);
        let (eff_w_mm100, eff_h_mm100, eff_margins) =
            if phys_w != phys_h && want_landscape != (phys_w > phys_h) {
                (
                    phys_h,
                    phys_w,
                    PageMarginsMm100 {
                        top: margins.left,
                        bottom: margins.right,
                        left: margins.bottom,
                        right: margins.top,
                    },
                )
            } else {
                (phys_w, phys_h, margins)
            };

        let w_pts = (eff_w_mm100 as f64) * 72.0 / 2540.0;
        let h_pts = (eff_h_mm100 as f64) * 72.0 / 2540.0;
        let dpi = (max_dim_px as f64 * 72.0 / w_pts.max(h_pts)).clamp(36.0, 300.0);
        let width_px = ((w_pts * dpi) / 72.0).round().max(1.0) as u32;
        let height_px = ((h_pts * dpi) / 72.0).round().max(1.0) as u32;

        self.render_sheet(
            page_indices,
            opts.pages_per_sheet,
            width_px,
            height_px,
            dpi,
            dpi,
            opts.orientation,
            opts.scaling,
            eff_margins,
            false,
            opts.is_monochrome(),
        )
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
        self.render_sheet(
            &[page_index],
            PagesPerSheet::One,
            width_px,
            height_px,
            xdpi,
            ydpi,
            orientation,
            scaling,
            PageMarginsMm100::ZERO,
            for_printing,
            grayscale,
        )
    }

    pub fn render_preview_page(
        &self,
        page_index: usize,
        sheet_width_mm100: i32,
        sheet_length_mm100: i32,
        max_dim_px: u32,
        opts: &PrintJobOptions,
    ) -> Result<RenderedPage, CupsError> {
        self.render_preview_sheet(
            &[page_index],
            sheet_width_mm100,
            sheet_length_mm100,
            PageMarginsMm100::ZERO,
            max_dim_px,
            opts,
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

/// Filters 0-based page indices by 1-based page parity.
pub fn filter_page_subset(pages: &[usize], subset: PageSubset) -> Vec<usize> {
    match subset {
        PageSubset::All => pages.to_vec(),
        PageSubset::Odd => pages
            .iter()
            .copied()
            .filter(|idx| idx.is_multiple_of(2))
            .collect(),
        PageSubset::Even => pages
            .iter()
            .copied()
            .filter(|idx| !idx.is_multiple_of(2))
            .collect(),
    }
}

/// Groups 0-based page indices into sheet sides of size `pages_per_sheet`.
pub fn group_pages_into_sheets(pages: &[usize], pages_per_sheet: PagesPerSheet) -> Vec<Vec<usize>> {
    let per_sheet = pages_per_sheet.count().max(1);
    pages.chunks(per_sheet).map(|chunk| chunk.to_vec()).collect()
}

/// Builds the ordered list of imposed sheet sides (`Vec<Vec<usize>>` of 0-based page indices).
///
/// Pipeline: `parse_page_range` -> `filter_page_subset` -> `group_pages_into_sheets` -> reverse sheets if requested.
pub fn build_print_sheets(
    total_pages: usize,
    opts: &PrintJobOptions,
) -> Result<Vec<Vec<usize>>, CupsError> {
    let ranged = parse_page_range(&opts.page_range, total_pages)?;
    let filtered = filter_page_subset(&ranged, opts.page_subset);
    if filtered.is_empty() {
        return Err(CupsError {
            message: "No pages match the selected filter.".to_string(),
        });
    }
    let mut sheets = group_pages_into_sheets(&filtered, opts.pages_per_sheet);
    if opts.reverse_order {
        sheets.reverse();
    }
    Ok(sheets)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfPrintSummary {
    pub pages_printed: usize,
    pub total_sheets: usize,
    pub result: PrintJobResult,
}

/// Converts 0-based selected page indices into sorted, merged 1-based inclusive IPP `page-ranges`.
pub fn compress_page_ranges(selected_pages: &[usize]) -> Vec<(i32, i32)> {
    let mut sorted: Vec<i32> = selected_pages
        .iter()
        .filter_map(|&idx| i32::try_from(idx.saturating_add(1)).ok())
        .collect();
    sorted.sort_unstable();
    sorted.dedup();

    let mut ranges: Vec<(i32, i32)> = Vec::new();
    for p in sorted {
        if let Some(last) = ranges.last_mut()
            && p == last.1 + 1
        {
            last.1 = p;
        } else {
            ranges.push((p, p));
        }
    }
    ranges
}

fn blank_white_xrgb_page(width: u32, height: u32) -> (Vec<u8>, i32) {
    let stride = (width as usize).saturating_mul(4);
    let data = vec![0xffu8; stride.saturating_mul(height as usize)];
    (data, stride as i32)
}

fn direct_pdf_options(
    opts: &PrintJobOptions,
    selected_pages: &[usize],
    total_doc_pages: usize,
) -> PrintJobOptions {
    let mut out = opts.clone();
    out.orientation_requested = match opts.orientation {
        PageOrientation::Auto => None,
        PageOrientation::Portrait => Some(3),
        PageOrientation::Landscape => Some(4),
    };
    out.print_scaling = Some(
        match opts.scaling {
            PageScaling::FitToPage => "fit",
            PageScaling::ActualSize => "none",
            PageScaling::FillPage => "fill",
        }
        .to_string(),
    );
    let range_spec = opts.page_range.trim();
    let is_subset = selected_pages.len() != total_doc_pages
        || (!range_spec.is_empty() && !range_spec.eq_ignore_ascii_case("all"));
    if is_subset {
        out.page_ranges = compress_page_ranges(selected_pages);
    } else {
        out.page_ranges.clear();
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn print_pdf_document(
    uri: &str,
    fallback_uri: Option<&str>,
    details: Option<&PrinterDetails>,
    doc: &Arc<Mutex<PdfDocument>>,
    pdf_path: Option<&Path>,
    job_name: &str,
    is_encrypted: bool,
    opts: &PrintJobOptions,
    dry_run: bool,
    save_preview_png: Option<&Path>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> Result<PdfPrintSummary, PdfPrintError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(PdfPrintError::Canceled);
    }

    let effective_dry_run = dry_run || test_page::is_env_dry_run();
    let total_doc_pages = {
        let guard = doc.lock().map_err(|_| CupsError {
            message: "PDF document lock poisoned".to_string(),
        })?;
        guard.page_count()
    };
    let sheets = build_print_sheets(total_doc_pages, opts)?;
    let sides_per_copy = sheets.len();
    let pages_printed: usize = sheets.iter().map(Vec::len).sum();
    let effective_margins = details
        .map(|d| d.effective_margins_mm100(opts.borderless))
        .unwrap_or(PageMarginsMm100::ZERO);
    let borderless = opts.borderless && details.is_none_or(|d| d.supports_borderless);

    let raster_res = match details {
        Some(d) => cups::build_raster_config_from_details(d, Some(opts)),
        None => cups::query_raster_config_with_options(uri, fallback_uri, 10_000, Some(opts)),
    };
    let copies_requested = opts.copies.max(1);
    let printer_copies_max = details.map_or(99, |d| d.copies_max.max(1));
    let total_sheets = opts.sheet_count(sides_per_copy);

    match raster_res {
        Ok(cfg) => {
            let emulate_copies = copies_requested > 1 && printer_copies_max <= 1;
            let loop_copies = if emulate_copies {
                copies_requested as usize
            } else {
                1
            };
            let pad_odd_duplex_copy =
                emulate_copies && opts.is_duplex() && !sides_per_copy.is_multiple_of(2);
            let blank_pages = if pad_odd_duplex_copy {
                loop_copies.saturating_sub(1)
            } else {
                0
            };
            let total_raster_pages = sides_per_copy * loop_copies + blank_pages;

            let mut submit_opts = opts.clone();
            submit_opts.borderless = borderless;
            if emulate_copies {
                submit_opts.copies = 1;
            }

            let total_u32 = u32::try_from(total_raster_pages).map_err(|_| CupsError {
                message: "Total page count exceeds u32 range".to_string(),
            })?;
            let grayscale = !cfg.is_color || opts.is_monochrome();

            if effective_dry_run {
                let mut stream = RasterStream::new(&cfg, Some(&submit_opts), total_u32)?;
                let mut blank_buf: Option<(Vec<u8>, i32)> = None;
                let mut step = 0usize;

                for copy_idx in 0..loop_copies {
                    for sheet in &sheets {
                        if cancel.load(Ordering::Relaxed) {
                            return Err(PdfPrintError::Canceled);
                        }
                        step += 1;
                        on_progress(step, total_raster_pages);

                        let rendered = {
                            let guard = doc.lock().map_err(|_| CupsError {
                                message: "PDF document lock poisoned".to_string(),
                            })?;
                            guard.render_sheet(
                                sheet,
                                opts.pages_per_sheet,
                                cfg.pixel_width,
                                cfg.pixel_height,
                                cfg.xdpi as f64,
                                cfg.ydpi as f64,
                                opts.orientation,
                                opts.scaling,
                                effective_margins,
                                true,
                                grayscale,
                            )?
                        };
                        if copy_idx == 0 && step == 1 && let Some(png_path) = save_preview_png {
                            rendered.save_png(png_path)?;
                        }
                        stream.write_page(
                            &rendered.data,
                            rendered.stride,
                            rendered.width,
                            rendered.height,
                        )?;
                        if cancel.load(Ordering::Relaxed) {
                            return Err(PdfPrintError::Canceled);
                        }
                    }

                    if pad_odd_duplex_copy && copy_idx + 1 < loop_copies {
                        if cancel.load(Ordering::Relaxed) {
                            return Err(PdfPrintError::Canceled);
                        }
                        step += 1;
                        on_progress(step, total_raster_pages);
                        let (data, stride) = blank_buf
                            .get_or_insert_with(|| blank_white_xrgb_page(cfg.pixel_width, cfg.pixel_height));
                        stream.write_page(data, *stride, cfg.pixel_width, cfg.pixel_height)?;
                    }
                }

                let payload = stream.finish()?;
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
                    }
                    .into());
                }
                return Ok(PdfPrintSummary {
                    pages_printed,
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

            let mut live_job = LiveRasterJob::new(
                uri,
                fallback_uri,
                60_000,
                job_name,
                &cfg,
                Some(&submit_opts),
                total_u32,
            )?;
            let mut blank_buf: Option<(Vec<u8>, i32)> = None;
            let mut step = 0usize;

            for copy_idx in 0..loop_copies {
                for sheet in &sheets {
                    if cancel.load(Ordering::Relaxed) {
                        live_job.cancel();
                        return Err(PdfPrintError::Canceled);
                    }
                    step += 1;

                    let rendered = {
                        let guard = doc.lock().map_err(|_| CupsError {
                            message: "PDF document lock poisoned".to_string(),
                        })?;
                        guard.render_sheet(
                            sheet,
                            opts.pages_per_sheet,
                            cfg.pixel_width,
                            cfg.pixel_height,
                            cfg.xdpi as f64,
                            cfg.ydpi as f64,
                            opts.orientation,
                            opts.scaling,
                            effective_margins,
                            true,
                            grayscale,
                        )?
                    };
                    if cancel.load(Ordering::Relaxed) {
                        live_job.cancel();
                        return Err(PdfPrintError::Canceled);
                    }
                    if copy_idx == 0 && step == 1 && let Some(png_path) = save_preview_png {
                        rendered.save_png(png_path)?;
                    }
                    live_job.write_page(
                        &rendered.data,
                        rendered.stride,
                        rendered.width,
                        rendered.height,
                    )?;
                    on_progress(step, total_raster_pages);
                    if cancel.load(Ordering::Relaxed) {
                        live_job.cancel();
                        return Err(PdfPrintError::Canceled);
                    }
                }

                if pad_odd_duplex_copy && copy_idx + 1 < loop_copies {
                    if cancel.load(Ordering::Relaxed) {
                        live_job.cancel();
                        return Err(PdfPrintError::Canceled);
                    }
                    step += 1;
                    let (data, stride) = blank_buf
                        .get_or_insert_with(|| blank_white_xrgb_page(cfg.pixel_width, cfg.pixel_height));
                    live_job.write_page(data, *stride, cfg.pixel_width, cfg.pixel_height)?;
                    on_progress(step, total_raster_pages);
                    if cancel.load(Ordering::Relaxed) {
                        live_job.cancel();
                        return Err(PdfPrintError::Canceled);
                    }
                }
            }

            let res = live_job.finish()?;
            Ok(PdfPrintSummary {
                pages_printed,
                total_sheets,
                result: res,
            })
        }
        Err(raster_err) => {
            if is_encrypted {
                return Err(CupsError {
                    message: format!(
                        "Password-protected PDFs require raster printing (image/pwg-raster or image/urf); raster setup failed: {}",
                        raster_err.message
                    ),
                }
                .into());
            }
            let can_direct_pdf = details.is_some_and(PrinterDetails::supports_pdf_direct);
            if can_direct_pdf && opts.requires_raster_imposition() {
                return Err(CupsError {
                    message: format!(
                        "Pages per sheet, Odd/Even page selection, and Reverse Order require raster printing (image/pwg-raster or image/urf); raster setup failed: {}",
                        raster_err.message
                    ),
                }
                .into());
            }
            let Some(path) = pdf_path.filter(|_| can_direct_pdf) else {
                return Err(raster_err.into());
            };
            let media_name = opts
                .media
                .clone()
                .unwrap_or_else(|| "iso_a4_210x297mm".to_string());
            let (media_width_mm100, media_length_mm100) =
                cups::resolve_media_dimensions(&media_name).unwrap_or((0, 0));
            if let Some(png_path) = save_preview_png
                && let Some(first_sheet) = sheets.first()
            {
                let (preview_w, preview_l) = if media_width_mm100 > 0 && media_length_mm100 > 0 {
                    (media_width_mm100, media_length_mm100)
                } else {
                    (21000, 29700)
                };
                let preview = {
                    let guard = doc.lock().map_err(|_| CupsError {
                        message: "PDF document lock poisoned".to_string(),
                    })?;
                    guard.render_preview_sheet(
                        first_sheet,
                        preview_w,
                        preview_l,
                        effective_margins,
                        1200,
                        opts,
                    )?
                };
                preview.save_png(png_path)?;
            }

            let pdf_bytes = std::fs::read(path).map_err(|e| CupsError {
                message: format!("Failed reading PDF {}: {e}", path.display()),
            })?;
            let supports_cj = details.is_none_or(|d| d.supports_create_job);
            let dummy_cfg = RasterConfig {
                active_uri: details.map_or_else(|| uri.to_string(), |d| d.active_uri.clone()),
                document_format: "application/pdf".to_string(),
                raster_type: "pdf".to_string(),
                media_name,
                media_width_mm100,
                media_length_mm100,
                xdpi: 300,
                ydpi: 300,
                pixel_width: 0,
                pixel_height: 0,
                is_color: !opts.is_monochrome(),
                supports_create_job: supports_cj,
            };

            if effective_dry_run {
                return Ok(PdfPrintSummary {
                    pages_printed,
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

            let selected_pages: Vec<usize> = sheets.iter().flatten().copied().collect();
            let mut pdf_opts = direct_pdf_options(opts, &selected_pages, total_doc_pages);
            pdf_opts.borderless = borderless;
            on_progress(1, 1);
            if cancel.load(Ordering::Relaxed) {
                return Err(PdfPrintError::Canceled);
            }
            let res = cups::submit_document(
                uri,
                fallback_uri,
                60_000,
                job_name,
                "application/pdf",
                supports_cj,
                Some(&pdf_opts),
                &dummy_cfg,
                &pdf_bytes,
            )?;

            Ok(PdfPrintSummary {
                pages_printed,
                total_sheets,
                result: res,
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn print_pdf<F>(
    uri: &str,
    fallback_uri: Option<&str>,
    details: Option<&PrinterDetails>,
    pdf_path: &Path,
    password: Option<&str>,
    opts: &PrintJobOptions,
    dry_run: bool,
    save_preview_png: Option<&Path>,
    mut on_progress: F,
) -> Result<PdfPrintSummary, CupsError>
where
    F: FnMut(usize, usize),
{
    let doc = Arc::new(Mutex::new(PdfDocument::open_with_password(pdf_path, password)?));
    let job_name = pdf_path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imprint PDF Job");
    let cancel = AtomicBool::new(false);
    print_pdf_document(
        uri,
        fallback_uri,
        details,
        &doc,
        Some(pdf_path),
        job_name,
        password.is_some(),
        opts,
        dry_run,
        save_preview_png,
        &cancel,
        &mut on_progress,
    )
    .map_err(|err| match err {
        PdfPrintError::Canceled => CupsError {
            message: "Print job canceled".to_string(),
        },
        PdfPrintError::Cups(e) => e,
    })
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

    fn md5(data: &[u8]) -> [u8; 16] {
        const S: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
            5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        const K: [u32; 64] = [
            0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
            0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
            0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
            0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
            0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
            0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
            0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
            0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
            0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
            0xeb86d391,
        ];

        let mut msg = data.to_vec();
        let bit_len = (data.len() as u64).wrapping_mul(8);
        msg.push(0x80);
        while (msg.len() % 64) != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_le_bytes());

        let (mut a0, mut b0, mut c0, mut d0): (u32, u32, u32, u32) =
            (0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476);
        for chunk in msg.as_chunks::<64>().0 {
            let mut m = [0u32; 16];
            for (idx, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
                m[idx] = u32::from_le_bytes(*word);
            }
            let (mut a, mut b, mut c, mut d): (u32, u32, u32, u32) = (a0, b0, c0, d0);
            for i in 0..64 {
                let (f, g) = match i {
                    0..=15 => ((b & c) | ((!b) & d), i),
                    16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                    32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                    _ => (c ^ (b | (!d)), (7 * i) % 16),
                };
                let temp = d;
                d = c;
                c = b;
                b = b.wrapping_add(
                    a.wrapping_add(f)
                        .wrapping_add(K[i])
                        .wrapping_add(m[g])
                        .rotate_left(S[i]),
                );
                a = temp;
            }
            a0 = a0.wrapping_add(a);
            b0 = b0.wrapping_add(b);
            c0 = c0.wrapping_add(c);
            d0 = d0.wrapping_add(d);
        }

        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&a0.to_le_bytes());
        out[4..8].copy_from_slice(&b0.to_le_bytes());
        out[8..12].copy_from_slice(&c0.to_le_bytes());
        out[12..16].copy_from_slice(&d0.to_le_bytes());
        out
    }

    fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
        let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j: u8 = 0;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, j as usize);
        }
        let (mut i, mut j) = (0u8, 0u8);
        data.iter()
            .map(|&b| {
                i = i.wrapping_add(1);
                j = j.wrapping_add(s[i as usize]);
                s.swap(i as usize, j as usize);
                b ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize]
            })
            .collect()
    }

    fn pad_pdf_password(pw: &[u8]) -> [u8; 32] {
        const PADDING: [u8; 32] = [
            0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA,
            0x01, 0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE,
            0x64, 0x53, 0x69, 0x7A,
        ];
        let mut padded = [0u8; 32];
        let take = pw.len().min(32);
        padded[..take].copy_from_slice(&pw[..take]);
        padded[take..].copy_from_slice(&PADDING[..32 - take]);
        padded
    }

    fn hex_encode(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            let _ = write!(s, "{b:02x}");
        }
        s
    }

    fn create_encrypted_pdf(path: &Path, user_pw: &str, owner_pw: &str) {
        const PADDING: [u8; 32] = [
            0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA,
            0x01, 0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE,
            0x64, 0x53, 0x69, 0x7A,
        ];
        let p_val: i32 = -4;
        let id0: [u8; 16] = [
            0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed,
            0xfe, 0x0f,
        ];

        // Algorithm 3 (R=2, 40-bit): O = RC4(md5(padded_owner)[0..5], padded_user)
        let o_key = &md5(&pad_pdf_password(owner_pw.as_bytes()))[0..5];
        let o_val = rc4(o_key, &pad_pdf_password(user_pw.as_bytes()));

        // Algorithm 2 (R=2, 40-bit): file_key = md5(padded_user || O || P_le4 || ID0)[0..5]
        let mut key_in = Vec::with_capacity(84);
        key_in.extend_from_slice(&pad_pdf_password(user_pw.as_bytes()));
        key_in.extend_from_slice(&o_val);
        key_in.extend_from_slice(&p_val.to_le_bytes());
        key_in.extend_from_slice(&id0);
        let file_key = md5(&key_in)[0..5].to_vec();

        // Algorithm 4 (R=2): U = RC4(file_key, PADDING)
        let u_val = rc4(&file_key, &PADDING);

        // Encrypt stream of object 5 (generation 0) using Algorithm 1
        let plain_stream = b"0.15 0.45 0.85 rg 40 660 200 120 re f 0.05 0.05 0.05 rg BT /F1 24 Tf 50 600 Td (Encrypted OK) Tj ET\n";
        let mut obj_key_in = file_key.clone();
        obj_key_in.extend_from_slice(&[5, 0, 0, 0, 0]); // obj 5 LE3, gen 0 LE2
        let obj_key = &md5(&obj_key_in)[0..10];
        let enc_stream = rc4(obj_key, plain_stream);

        let mut obj5 = format!("5 0 obj\n<< /Length {} >>\nstream\n", enc_stream.len()).into_bytes();
        obj5.extend_from_slice(&enc_stream);
        obj5.extend_from_slice(b"\nendstream\nendobj\n");

        let objs: Vec<Vec<u8>> = vec![
            b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec(),
            b"2 0 obj\n<< /Type /Pages /Kids [4 0 R] /Count 1 >>\nendobj\n".to_vec(),
            b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>\nendobj\n"
                .to_vec(),
            b"4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] \
              /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R >>\nendobj\n"
                .to_vec(),
            obj5,
            format!(
                "6 0 obj\n<< /Filter /Standard /V 1 /R 2 /P {p_val} /O <{}> /U <{}> >>\nendobj\n",
                hex_encode(&o_val),
                hex_encode(&u_val),
            )
            .into_bytes(),
        ];

        let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = vec![0usize];
        for obj in &objs {
            offsets.push(out.len());
            out.extend_from_slice(obj);
        }
        let xref_pos = out.len();
        use std::fmt::Write as _;
        let total = objs.len() + 1;
        let id_hex = hex_encode(&id0);
        let mut tail = format!("xref\n0 {total}\n0000000000 65535 f \n");
        for off in &offsets[1..] {
            let _ = writeln!(tail, "{off:010} 00000 n ");
        }
        let _ = write!(
            tail,
            "trailer\n<< /Size {total} /Root 1 0 R /Encrypt 6 0 R /ID [<{id_hex}> <{id_hex}>] >>\nstartxref\n{xref_pos}\n%%EOF\n"
        );
        out.extend_from_slice(tail.as_bytes());
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn test_encrypted_pdf_requires_password_and_unlocks() {
        let tmp = std::env::temp_dir().join(format!("imprint-enc-pdf-{}.pdf", std::process::id()));
        create_encrypted_pdf(&tmp, "secret123", "owner-pw");

        assert!(matches!(
            PdfDocument::open(&tmp),
            Err(PdfOpenError::PasswordRequired(_))
        ));
        assert!(matches!(
            PdfDocument::open_with_password(&tmp, Some("wrong-pw")),
            Err(PdfOpenError::PasswordRequired(_))
        ));

        let doc = PdfDocument::open_with_password(&tmp, Some("secret123"))
            .expect("correct password should unlock PDF");
        assert_eq!(doc.page_count(), 1);
        let rendered = doc
            .render_preview_page(0, 21000, 29700, 400, &PrintJobOptions::default())
            .unwrap();
        assert!(
            rendered
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] < 240 || px[1] < 240 || px[2] < 240)
        );

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn test_compress_page_ranges() {
        assert_eq!(compress_page_ranges(&[0, 1, 2, 4, 6, 7]), vec![(1, 3), (5, 5), (7, 8)]);
        assert_eq!(compress_page_ranges(&[4, 2, 3, 2, 0]), vec![(1, 1), (3, 5)]);
        assert_eq!(compress_page_ranges(&[]), Vec::<(i32, i32)>::new());
    }

    #[test]
    fn test_filter_page_subset() {
        let pages = [0, 1, 2, 3, 4];
        assert_eq!(filter_page_subset(&pages, PageSubset::All), vec![0, 1, 2, 3, 4]);
        assert_eq!(filter_page_subset(&pages, PageSubset::Odd), vec![0, 2, 4]);
        assert_eq!(filter_page_subset(&pages, PageSubset::Even), vec![1, 3]);
        assert_eq!(filter_page_subset(&[0], PageSubset::Even), Vec::<usize>::new());
    }

    #[test]
    fn test_group_pages_into_sheets() {
        let pages = [0, 1, 2, 3, 4];
        assert_eq!(
            group_pages_into_sheets(&pages, PagesPerSheet::One),
            vec![vec![0], vec![1], vec![2], vec![3], vec![4]]
        );
        assert_eq!(
            group_pages_into_sheets(&pages, PagesPerSheet::Two),
            vec![vec![0, 1], vec![2, 3], vec![4]]
        );
        assert_eq!(
            group_pages_into_sheets(&pages, PagesPerSheet::Four),
            vec![vec![0, 1, 2, 3], vec![4]]
        );
        assert_eq!(
            group_pages_into_sheets(&[], PagesPerSheet::Two),
            Vec::<Vec<usize>>::new()
        );
    }

    #[test]
    fn test_build_print_sheets_imposition_pipeline() {
        let base = PrintJobOptions::default();

        // 1-up default
        assert_eq!(
            build_print_sheets(4, &base).unwrap(),
            vec![vec![0], vec![1], vec![2], vec![3]]
        );

        // 2-up
        let two_up = PrintJobOptions {
            pages_per_sheet: PagesPerSheet::Two,
            ..base.clone()
        };
        assert_eq!(
            build_print_sheets(4, &two_up).unwrap(),
            vec![vec![0, 1], vec![2, 3]]
        );

        // 4-up
        let four_up = PrintJobOptions {
            pages_per_sheet: PagesPerSheet::Four,
            ..base.clone()
        };
        assert_eq!(
            build_print_sheets(5, &four_up).unwrap(),
            vec![vec![0, 1, 2, 3], vec![4]]
        );

        // Odd / Even
        let odd = PrintJobOptions {
            page_subset: PageSubset::Odd,
            ..base.clone()
        };
        assert_eq!(build_print_sheets(5, &odd).unwrap(), vec![vec![0], vec![2], vec![4]]);

        let even = PrintJobOptions {
            page_subset: PageSubset::Even,
            ..base.clone()
        };
        assert_eq!(build_print_sheets(5, &even).unwrap(), vec![vec![1], vec![3]]);

        // Reverse order (1-up and 2-up sheet-level reverse)
        let rev = PrintJobOptions {
            reverse_order: true,
            ..base.clone()
        };
        assert_eq!(
            build_print_sheets(4, &rev).unwrap(),
            vec![vec![3], vec![2], vec![1], vec![0]]
        );

        let rev_2up = PrintJobOptions {
            pages_per_sheet: PagesPerSheet::Two,
            reverse_order: true,
            ..base.clone()
        };
        assert_eq!(
            build_print_sheets(4, &rev_2up).unwrap(),
            vec![vec![2, 3], vec![0, 1]]
        );

        // Combined: range -> odd -> 2-up -> reverse
        let combined = PrintJobOptions {
            page_range: "1-6".to_string(),
            page_subset: PageSubset::Odd,
            pages_per_sheet: PagesPerSheet::Two,
            reverse_order: true,
            ..base.clone()
        };
        // 1-6 -> [0,1,2,3,4,5] -> odd [0,2,4] -> 2-up [[0,2],[4]] -> reverse [[4],[0,2]]
        assert_eq!(
            build_print_sheets(8, &combined).unwrap(),
            vec![vec![4], vec![0, 2]]
        );

        // Empty filter error
        let empty = PrintJobOptions {
            page_range: "1".to_string(),
            page_subset: PageSubset::Even,
            ..base
        };
        let err = build_print_sheets(4, &empty).unwrap_err();
        assert_eq!(err.message, "No pages match the selected filter.");
    }

    #[test]
    fn test_render_sheet_margins_and_nup_geometry() {
        let tmp = std::env::temp_dir().join(format!("imprint-sheet-test-{}.pdf", std::process::id()));
        let mut objs: Vec<Vec<u8>> = Vec::new();
        let colors = [
            "0.95 0.10 0.10", // Page 1: red
            "0.10 0.85 0.15", // Page 2: green
            "0.10 0.25 0.95", // Page 3: blue
            "0.95 0.85 0.10", // Page 4: yellow
        ];
        let mut kids = String::new();
        for i in 0..colors.len() {
            use std::fmt::Write as _;
            let _ = write!(kids, "{} 0 R ", 3 + i * 2);
        }
        objs.push(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec());
        objs.push(
            format!("2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count 4 >>\nendobj\n").into_bytes(),
        );
        for (i, rgb) in colors.iter().enumerate() {
            let pid = 3 + i * 2;
            let cid = pid + 1;
            objs.push(
                format!(
                    "{pid} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {cid} 0 R >>\nendobj\n"
                )
                .into_bytes(),
            );
            let stream = format!("{rgb} rg 0 0 595 842 re f\n");
            objs.push(
                format!("{cid} 0 obj\n<< /Length {} >>\nstream\n{stream}endstream\nendobj\n", stream.len())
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
        std::fs::write(&tmp, out).unwrap();

        let doc = PdfDocument::open(&tmp).unwrap();
        let pixel_rgb = |img: &RenderedPage, x: u32, y: u32| -> (u8, u8, u8) {
            let off = (y as usize) * (img.stride as usize) + (x as usize) * 4;
            // Cairo RGB24 on little-endian is B, G, R, X
            (img.data[off + 2], img.data[off + 1], img.data[off])
        };

        // Non-borderless with 423 mm100 (~12pt) margins keeps outer corner white
        let margins = PageMarginsMm100 {
            top: 423,
            bottom: 423,
            left: 423,
            right: 423,
        };
        let margined = doc
            .render_sheet(
                &[0],
                PagesPerSheet::One,
                200,
                283,
                24.0,
                24.0,
                PageOrientation::Auto,
                PageScaling::FitToPage,
                margins,
                true,
                false,
            )
            .unwrap();
        assert_eq!(pixel_rgb(&margined, 0, 0), (255, 255, 255));
        let (cr, cg, cb) = pixel_rgb(&margined, 100, 141);
        assert!(cr > 200 && cg < 80 && cb < 80);

        // Borderless fills edge-to-edge
        let borderless = doc
            .render_sheet(
                &[0],
                PagesPerSheet::One,
                200,
                283,
                24.0,
                24.0,
                PageOrientation::Auto,
                PageScaling::FitToPage,
                PageMarginsMm100::ZERO,
                true,
                false,
            )
            .unwrap();
        let (br, bg, bb) = pixel_rgb(&borderless, 0, 0);
        assert!(br > 200 && bg < 80 && bb < 80);

        // 4-up places pages 1..4 in top-left, top-right, bottom-left, bottom-right
        let four_up = doc
            .render_sheet(
                &[0, 1, 2, 3],
                PagesPerSheet::Four,
                200,
                283,
                24.0,
                24.0,
                PageOrientation::Auto,
                PageScaling::FitToPage,
                PageMarginsMm100::ZERO,
                true,
                false,
            )
            .unwrap();
        let tl = pixel_rgb(&four_up, 50, 70);
        let tr = pixel_rgb(&four_up, 150, 70);
        let bl = pixel_rgb(&four_up, 50, 212);
        let br4 = pixel_rgb(&four_up, 150, 212);
        assert!(tl.0 > 200 && tl.1 < 80); // red
        assert!(tr.1 > 180 && tr.0 < 80); // green
        assert!(bl.2 > 200 && bl.0 < 80); // blue
        assert!(br4.0 > 200 && br4.1 > 180 && br4.2 < 80); // yellow

        // 2-up + Auto on portrait PDF composes a landscape logical sheet (page 1 left, page 2 right)
        // and rotates -90 deg CCW onto the physical portrait buffer (page 1 bottom, page 2 top).
        let two_up = doc
            .render_sheet(
                &[0, 1],
                PagesPerSheet::Two,
                200,
                283,
                24.0,
                24.0,
                PageOrientation::Auto,
                PageScaling::FitToPage,
                PageMarginsMm100::ZERO,
                true,
                false,
            )
            .unwrap();
        let top = pixel_rgb(&two_up, 100, 70);
        let bot = pixel_rgb(&two_up, 100, 212);
        assert!(bot.0 > 200 && bot.1 < 80); // page 1 (red) at physical bottom
        assert!(top.1 > 180 && top.0 < 80); // page 2 (green) at physical top

        let _ = std::fs::remove_file(&tmp);
    }

    fn create_quadrant_pdf(path: &Path, page_sizes: &[(u32, u32)]) {
        use std::fmt::Write as _;

        let mut objs: Vec<Vec<u8>> = Vec::new();
        let mut kids = String::new();
        for i in 0..page_sizes.len() {
            let _ = write!(kids, "{} 0 R ", 3 + i * 2);
        }
        objs.push(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec());
        objs.push(
            format!(
                "2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {} >>\nendobj\n",
                page_sizes.len()
            )
            .into_bytes(),
        );
        for (i, &(w, h)) in page_sizes.iter().enumerate() {
            let pid = 3 + i * 2;
            let cid = pid + 1;
            let hw = w / 2;
            let hh = h / 2;
            objs.push(
                format!(
                    "{pid} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {cid} 0 R >>\nendobj\n"
                )
                .into_bytes(),
            );
            // PDF origin is bottom-left (y up):
            // TL=red, TR=green, BL=blue, BR=yellow
            let stream = format!(
                "1.0 0.0 0.0 rg 0 {hh} {hw} {hh} re f \
                 0.0 1.0 0.0 rg {hw} {hh} {hw} {hh} re f \
                 0.0 0.0 1.0 rg 0 0 {hw} {hh} re f \
                 1.0 1.0 0.0 rg {hw} 0 {hw} {hh} re f\n"
            );
            objs.push(
                format!(
                    "{cid} 0 obj\n<< /Length {} >>\nstream\n{stream}endstream\nendobj\n",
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

    #[test]
    fn test_landscape_sheet_orientation_and_margin_rotation() {
        let pixel_rgb = |img: &RenderedPage, x: u32, y: u32| -> (u8, u8, u8) {
            let off = (y as usize) * (img.stride as usize) + (x as usize) * 4;
            (img.data[off + 2], img.data[off + 1], img.data[off])
        };
        let is_white = |c: (u8, u8, u8)| c.0 >= 245 && c.1 >= 245 && c.2 >= 245;
        let is_red = |c: (u8, u8, u8)| c.0 >= 200 && c.1 <= 55 && c.2 <= 55;
        let is_green = |c: (u8, u8, u8)| c.0 <= 55 && c.1 >= 200 && c.2 <= 55;
        let is_blue = |c: (u8, u8, u8)| c.0 <= 55 && c.1 <= 55 && c.2 >= 200;
        let is_yellow = |c: (u8, u8, u8)| c.0 >= 200 && c.1 >= 200 && c.2 <= 55;

        let portrait_pdf =
            std::env::temp_dir().join(format!("imprint-orient-p-{}.pdf", std::process::id()));
        let landscape_pdf =
            std::env::temp_dir().join(format!("imprint-orient-l-{}.pdf", std::process::id()));
        create_quadrant_pdf(&portrait_pdf, &[(595, 842), (595, 842)]);
        create_quadrant_pdf(&landscape_pdf, &[(842, 595), (842, 595)]);

        let doc_p = PdfDocument::open(&portrait_pdf).unwrap();
        let doc_l = PdfDocument::open(&landscape_pdf).unwrap();

        // 1. Portrait PDF + Portrait -> portrait sheet, upright quadrants
        let opts_port = PrintJobOptions {
            orientation: PageOrientation::Portrait,
            color_mode: Some("color".to_string()),
            ..PrintJobOptions::default()
        };
        let pv_p = doc_p
            .render_preview_sheet(&[0], 21000, 29700, PageMarginsMm100::ZERO, 400, &opts_port)
            .unwrap();
        assert!(pv_p.width < pv_p.height);
        assert!(is_red(pixel_rgb(&pv_p, pv_p.width / 4, pv_p.height / 4)));
        assert!(is_green(pixel_rgb(&pv_p, (3 * pv_p.width) / 4, pv_p.height / 4)));
        assert!(is_blue(pixel_rgb(&pv_p, pv_p.width / 4, (3 * pv_p.height) / 4)));
        assert!(is_yellow(pixel_rgb(&pv_p, (3 * pv_p.width) / 4, (3 * pv_p.height) / 4)));

        // 2. Portrait PDF + Landscape -> landscape A4 sheet with upright centered content
        let opts_land = PrintJobOptions {
            orientation: PageOrientation::Landscape,
            color_mode: Some("color".to_string()),
            ..PrintJobOptions::default()
        };
        let pv_pl = doc_p
            .render_preview_sheet(&[0], 21000, 29700, PageMarginsMm100::ZERO, 400, &opts_land)
            .unwrap();
        assert!(pv_pl.width > pv_pl.height, "expected landscape preview sheet");
        assert!(is_white(pixel_rgb(&pv_pl, 5, pv_pl.height / 2)), "left letterbox band");
        assert!(is_white(pixel_rgb(&pv_pl, pv_pl.width - 6, pv_pl.height / 2)), "right letterbox band");
        // Centered portrait content spans roughly x in [0.25*W, 0.75*W], upright
        assert!(is_red(pixel_rgb(&pv_pl, (pv_pl.width * 3) / 8, pv_pl.height / 4)));
        assert!(is_green(pixel_rgb(&pv_pl, (pv_pl.width * 5) / 8, pv_pl.height / 4)));
        assert!(is_blue(pixel_rgb(&pv_pl, (pv_pl.width * 3) / 8, (3 * pv_pl.height) / 4)));
        assert!(is_yellow(pixel_rgb(&pv_pl, (pv_pl.width * 5) / 8, (3 * pv_pl.height) / 4)));

        // 3. Landscape PDF + Auto -> landscape sheet, filled edge-to-edge upright
        let opts_auto = PrintJobOptions {
            orientation: PageOrientation::Auto,
            color_mode: Some("color".to_string()),
            ..PrintJobOptions::default()
        };
        let pv_la = doc_l
            .render_preview_sheet(&[0], 21000, 29700, PageMarginsMm100::ZERO, 400, &opts_auto)
            .unwrap();
        assert!(pv_la.width > pv_la.height);
        assert!(is_red(pixel_rgb(&pv_la, 5, 5)));
        assert!(is_green(pixel_rgb(&pv_la, pv_la.width - 6, 5)));
        assert!(is_blue(pixel_rgb(&pv_la, 5, pv_la.height - 6)));
        assert!(is_yellow(pixel_rgb(&pv_la, pv_la.width - 6, pv_la.height - 6)));

        // 4. Portrait 2-page PDF + 2-up + Auto -> landscape sheet, side-by-side 2x1 upright
        let opts_2up = PrintJobOptions {
            orientation: PageOrientation::Auto,
            pages_per_sheet: PagesPerSheet::Two,
            color_mode: Some("color".to_string()),
            ..PrintJobOptions::default()
        };
        let pv_p2 = doc_p
            .render_preview_sheet(&[0, 1], 21000, 29700, PageMarginsMm100::ZERO, 400, &opts_2up)
            .unwrap();
        assert!(pv_p2.width > pv_p2.height, "2-up portrait should use landscape sheet");
        // Left cell (page 1): TL=red, TR=green, BL=blue, BR=yellow
        assert!(is_red(pixel_rgb(&pv_p2, pv_p2.width / 8, pv_p2.height / 4)));
        assert!(is_green(pixel_rgb(&pv_p2, (3 * pv_p2.width) / 8, pv_p2.height / 4)));
        assert!(is_blue(pixel_rgb(&pv_p2, pv_p2.width / 8, (3 * pv_p2.height) / 4)));
        assert!(is_yellow(pixel_rgb(&pv_p2, (3 * pv_p2.width) / 8, (3 * pv_p2.height) / 4)));
        // Right cell (page 2): TL=red, TR=green, BL=blue, BR=yellow
        assert!(is_red(pixel_rgb(&pv_p2, (5 * pv_p2.width) / 8, pv_p2.height / 4)));
        assert!(is_green(pixel_rgb(&pv_p2, (7 * pv_p2.width) / 8, pv_p2.height / 4)));
        assert!(is_blue(pixel_rgb(&pv_p2, (5 * pv_p2.width) / 8, (3 * pv_p2.height) / 4)));
        assert!(is_yellow(pixel_rgb(&pv_p2, (7 * pv_p2.width) / 8, (3 * pv_p2.height) / 4)));

        // 5. Landscape 2-page PDF + 2-up + Auto -> portrait sheet, stacked 1x2 upright
        let pv_l2 = doc_l
            .render_preview_sheet(&[0, 1], 21000, 29700, PageMarginsMm100::ZERO, 400, &opts_2up)
            .unwrap();
        assert!(pv_l2.width < pv_l2.height, "2-up landscape should use portrait sheet");
        // Top cell (page 1)
        assert!(is_red(pixel_rgb(&pv_l2, pv_l2.width / 4, pv_l2.height / 8)));
        assert!(is_green(pixel_rgb(&pv_l2, (3 * pv_l2.width) / 4, pv_l2.height / 8)));
        assert!(is_blue(pixel_rgb(&pv_l2, pv_l2.width / 4, (3 * pv_l2.height) / 8)));
        assert!(is_yellow(pixel_rgb(&pv_l2, (3 * pv_l2.width) / 4, (3 * pv_l2.height) / 8)));
        // Bottom cell (page 2)
        assert!(is_red(pixel_rgb(&pv_l2, pv_l2.width / 4, (5 * pv_l2.height) / 8)));
        assert!(is_green(pixel_rgb(&pv_l2, (3 * pv_l2.width) / 4, (5 * pv_l2.height) / 8)));
        assert!(is_blue(pixel_rgb(&pv_l2, pv_l2.width / 4, (7 * pv_l2.height) / 8)));
        assert!(is_yellow(pixel_rgb(&pv_l2, (3 * pv_l2.width) / 4, (7 * pv_l2.height) / 8)));

        // 6. Asymmetric hardware margins on Landscape physical portrait raster vs Landscape preview
        // match 1:1 under -90 deg CCW rotation.
        let asym = PageMarginsMm100 {
            top: 200,
            bottom: 1200,
            left: 2500,
            right: 600,
        };
        let opts_land_fill = PrintJobOptions {
            orientation: PageOrientation::Landscape,
            scaling: PageScaling::FillPage,
            color_mode: Some("color".to_string()),
            ..PrintJobOptions::default()
        };
        let pv_asym = doc_l
            .render_preview_sheet(&[0], 21000, 29700, asym, 283, &opts_land_fill)
            .unwrap();
        let ras_asym = doc_l
            .render_sheet(
                &[0],
                PagesPerSheet::One,
                pv_asym.height,
                pv_asym.width,
                pv_asym.height as f64 * 25.4 / 210.0,
                pv_asym.width as f64 * 25.4 / 297.0,
                PageOrientation::Landscape,
                PageScaling::FillPage,
                asym,
                true,
                false,
            )
            .unwrap();
        assert_eq!(pv_asym.width, ras_asym.height);
        assert_eq!(pv_asym.height, ras_asym.width);

        let w_l = pv_asym.width;
        let h_l = pv_asym.height;
        // Compare white/inked margins on all four sides under (x_P, y_P) = (y_L, h_P - 1 - x_L)
        let first_ink = |mut sample: Box<dyn FnMut(u32) -> (u8, u8, u8)>, len: u32| -> u32 {
            (0..len).find(|&i| !is_white(sample(i))).unwrap_or(len)
        };
        let pv_top = first_ink(Box::new(|i| pixel_rgb(&pv_asym, w_l / 2, i)), h_l);
        let pv_bot = first_ink(Box::new(|i| pixel_rgb(&pv_asym, w_l / 2, h_l - 1 - i)), h_l);
        let pv_left = first_ink(Box::new(|i| pixel_rgb(&pv_asym, i, h_l / 2)), w_l);
        let pv_right = first_ink(Box::new(|i| pixel_rgb(&pv_asym, w_l - 1 - i, h_l / 2)), w_l);

        let ras_left = first_ink(Box::new(|i| pixel_rgb(&ras_asym, i, ras_asym.height / 2)), ras_asym.width);
        let ras_right = first_ink(Box::new(|i| pixel_rgb(&ras_asym, ras_asym.width - 1 - i, ras_asym.height / 2)), ras_asym.width);
        let ras_bot = first_ink(Box::new(|i| pixel_rgb(&ras_asym, ras_asym.width / 2, ras_asym.height - 1 - i)), ras_asym.height);
        let ras_top = first_ink(Box::new(|i| pixel_rgb(&ras_asym, ras_asym.width / 2, i)), ras_asym.height);

        assert!((pv_top as i32 - ras_left as i32).abs() <= 1, "pv_top={pv_top} ras_left={ras_left}");
        assert!((pv_bot as i32 - ras_right as i32).abs() <= 1, "pv_bot={pv_bot} ras_right={ras_right}");
        assert!((pv_left as i32 - ras_bot as i32).abs() <= 1, "pv_left={pv_left} ras_bot={ras_bot}");
        assert!((pv_right as i32 - ras_top as i32).abs() <= 1, "pv_right={pv_right} ras_top={ras_top}");
        assert!(pv_top > pv_bot + 10, "expected rotated left(25mm) > right(6mm)");
        assert!(pv_left > pv_right + 5, "expected rotated bottom(12mm) > top(2mm)");

        // Verify anisotropic DPI (600x300 scaled down to 48x24) preserves exact -90 deg orientation
        let ras_aniso = doc_l
            .render_sheet(
                &[0],
                PagesPerSheet::One,
                397,
                281,
                48.0,
                24.0,
                PageOrientation::Landscape,
                PageScaling::FillPage,
                PageMarginsMm100::ZERO,
                true,
                false,
            )
            .unwrap();
        // Phys sheet is 397/48=8.27in (210mm) wide x 281/24=11.71in (297mm) tall -> portrait!
        // Under -90 deg CCW: logical TL(red)->phys BL, TR(green)->phys TL, BL(blue)->phys BR, BR(yellow)->phys TR
        assert!(is_green(pixel_rgb(&ras_aniso, 20, 20)), "phys TL should be logical TR (green)");
        assert!(is_yellow(pixel_rgb(&ras_aniso, 377, 20)), "phys TR should be logical BR (yellow)");
        assert!(is_red(pixel_rgb(&ras_aniso, 20, 261)), "phys BL should be logical TL (red)");
        assert!(is_blue(pixel_rgb(&ras_aniso, 377, 261)), "phys BR should be logical BL (blue)");

        // 7. Square media (12700x12700 / 5x5in) + Landscape + asymmetric margins:
        // Neither preview nor physical raster should rotate; margins and quadrants stay upright 1:1.
        let pv_sq = doc_l
            .render_preview_sheet(&[0], 12700, 12700, asym, 283, &opts_land_fill)
            .unwrap();
        assert_eq!(pv_sq.width, pv_sq.height);
        let sq_dpi = pv_sq.width as f64 * 25.4 / 127.0;
        let ras_sq = doc_l
            .render_sheet(
                &[0],
                PagesPerSheet::One,
                pv_sq.width,
                pv_sq.height,
                sq_dpi,
                sq_dpi,
                PageOrientation::Landscape,
                PageScaling::FillPage,
                asym,
                true,
                false,
            )
            .unwrap();
        let sq = pv_sq.width;
        let sq_pv_top = first_ink(Box::new(|i| pixel_rgb(&pv_sq, sq / 2, i)), sq);
        let sq_pv_bot = first_ink(Box::new(|i| pixel_rgb(&pv_sq, sq / 2, sq - 1 - i)), sq);
        let sq_pv_left = first_ink(Box::new(|i| pixel_rgb(&pv_sq, i, sq / 2)), sq);
        let sq_pv_right = first_ink(Box::new(|i| pixel_rgb(&pv_sq, sq - 1 - i, sq / 2)), sq);
        let sq_ras_top = first_ink(Box::new(|i| pixel_rgb(&ras_sq, sq / 2, i)), sq);
        let sq_ras_bot = first_ink(Box::new(|i| pixel_rgb(&ras_sq, sq / 2, sq - 1 - i)), sq);
        let sq_ras_left = first_ink(Box::new(|i| pixel_rgb(&ras_sq, i, sq / 2)), sq);
        let sq_ras_right = first_ink(Box::new(|i| pixel_rgb(&ras_sq, sq - 1 - i, sq / 2)), sq);
        assert_eq!((sq_pv_top, sq_pv_bot, sq_pv_left, sq_pv_right), (sq_ras_top, sq_ras_bot, sq_ras_left, sq_ras_right));
        assert!(sq_pv_left > sq_pv_right + 10, "square media must keep left(25mm) > right(6mm)");
        assert!(sq_pv_bot > sq_pv_top + 10, "square media must keep bottom(12mm) > top(2mm)");
        assert!(is_red(pixel_rgb(&pv_sq, sq / 3, sq / 3)), "square preview TL should stay red");
        assert!(is_green(pixel_rgb(&pv_sq, (2 * sq) / 3, sq / 3)), "square preview TR should stay green");
        assert!(is_blue(pixel_rgb(&pv_sq, sq / 3, (2 * sq) / 3)), "square preview BL should stay blue");
        assert!(is_yellow(pixel_rgb(&pv_sq, (2 * sq) / 3, (2 * sq) / 3)), "square preview BR should stay yellow");

        let _ = std::fs::remove_file(&portrait_pdf);
        let _ = std::fs::remove_file(&landscape_pdf);
    }
}
