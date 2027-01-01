use crate::i18n;
use std::ffi::{CStr, CString};
use std::fmt;
use std::os::raw::{c_char, c_int, c_uint};

#[repr(C)]
struct ImprintDiscoveredPrinter {
    name: *mut c_char,
    uri: *mut c_char,
    fallback_uri: *mut c_char,
    host: *mut c_char,
    port: c_int,
    resource: *mut c_char,
    make_and_model: *mut c_char,
    uuid: *mut c_char,
    location: *mut c_char,
    admin_url: *mut c_char,
    pdl: *mut c_char,
    supports_color: c_int,
    supports_duplex: c_int,
    is_ipps: c_int,
}

#[repr(C)]
struct ImprintDiscoveredList {
    items: *mut ImprintDiscoveredPrinter,
    count: usize,
}

#[repr(C)]
struct ImprintMarker {
    name: *mut c_char,
    color: *mut c_char,
    marker_type: *mut c_char,
    level: c_int,
    low_level: c_int,
    high_level: c_int,
}

#[repr(C)]
struct ImprintPrinterDetails {
    active_uri: *mut c_char,
    resolved_ip: *mut c_char,
    name: *mut c_char,
    make_and_model: *mut c_char,
    info: *mut c_char,
    location: *mut c_char,
    uuid: *mut c_char,
    firmware: *mut c_char,
    supply_info_uri: *mut c_char,
    more_info_uri: *mut c_char,
    state: c_int,
    state_reasons: *mut c_char,
    color_mode_default: *mut c_char,
    document_formats: *mut c_char,
    pwg_resolutions: *mut c_char,
    printer_resolutions: *mut c_char,
    urf_supported: *mut c_char,
    color_modes: *mut c_char,
    sides_supported: *mut c_char,
    sides_default: *mut c_char,
    print_qualities: *mut c_char,
    print_quality_default: *mut c_char,
    media_types: *mut c_char,
    media_type_default: *mut c_char,
    media_sources: *mut c_char,
    media_source_default: *mut c_char,
    media_supported: *mut c_char,
    media_ready: *mut c_char,
    media_default: *mut c_char,
    margin_top_mm100: c_int,
    margin_bottom_mm100: c_int,
    margin_left_mm100: c_int,
    margin_right_mm100: c_int,
    supports_borderless: c_int,
    pwg_raster_types: *mut c_char,
    copies_max: c_int,
    supports_create_job: c_int,
    operations_supported: *mut c_char,
    identify_actions: *mut c_char,
    supports_identify_printer: c_int,
    markers: *mut ImprintMarker,
    num_markers: usize,
}

#[repr(C)]
struct ImprintPrintOptions {
    media_name: *const c_char,
    media_type: *const c_char,
    media_source: *const c_char,
    borderless: c_int,
    color_mode: *const c_char,
    sides: *const c_char,
    print_quality: c_int,
    resolution_dpi: c_int,
    copies: c_int,
    orientation_requested: c_int,
    print_scaling: *const c_char,
    page_range_lowers: *const c_int,
    page_range_uppers: *const c_int,
    num_page_ranges: c_int,
}

enum ImprintRasterStream {}
enum ImprintLiveRasterJob {}

#[repr(C)]
struct ImprintRasterConfig {
    active_uri: *mut c_char,
    document_format: *mut c_char,
    raster_type: *mut c_char,
    media_name: *mut c_char,
    media_width_mm100: c_int,
    media_length_mm100: c_int,
    xdpi: c_int,
    ydpi: c_int,
    pixel_width: c_uint,
    pixel_height: c_uint,
    is_color: c_int,
    supports_create_job: c_int,
}

#[repr(C)]
struct ImprintPrintResult {
    job_id: c_int,
    bytes_sent: usize,
    active_uri: *mut c_char,
    document_format: *mut c_char,
}

unsafe extern "C" {
    fn imprint_cups_version() -> *const c_char;
    fn imprint_discover_printers(
        timeout_ms: c_int,
        out: *mut ImprintDiscoveredList,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_free_discovered_list(list: *mut ImprintDiscoveredList);
    fn imprint_probe_printer(
        uri: *const c_char,
        fallback_uri: *const c_char,
        timeout_ms: c_int,
        out: *mut ImprintPrinterDetails,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_identify_printer(
        uri: *const c_char,
        fallback_uri: *const c_char,
        timeout_ms: c_int,
        action: *const c_char,
        message: *const c_char,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_free_printer_details(details: *mut ImprintPrinterDetails);
    fn imprint_resolve_media_dimensions(
        media_name: *const c_char,
        width_mm100: *mut c_int,
        length_mm100: *mut c_int,
    ) -> c_int;
    fn imprint_query_raster_config(
        uri: *const c_char,
        fallback_uri: *const c_char,
        timeout_ms: c_int,
        out: *mut ImprintRasterConfig,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_query_raster_config_with_options(
        uri: *const c_char,
        fallback_uri: *const c_char,
        timeout_ms: c_int,
        opts: *const ImprintPrintOptions,
        out: *mut ImprintRasterConfig,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_build_raster_config(
        active_uri: *const c_char,
        document_format: *const c_char,
        raster_type: *const c_char,
        media_name: *const c_char,
        dpi: c_int,
        is_color: c_int,
        media_type: *const c_char,
        sides: *const c_char,
        quality: c_int,
        supports_create_job: c_int,
        out: *mut ImprintRasterConfig,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_free_raster_config(cfg: *mut ImprintRasterConfig);
    fn imprint_encode_raster_page(
        cfg: *const ImprintRasterConfig,
        cairo_xrgb_data: *const u8,
        stride: c_int,
        width: c_uint,
        height: c_uint,
        out_data: *mut *mut u8,
        out_len: *mut usize,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_free_buffer(buf: *mut u8);
    fn imprint_raster_stream_new(
        cfg: *const ImprintRasterConfig,
        opts: *const ImprintPrintOptions,
        total_pages: c_uint,
        out: *mut *mut ImprintRasterStream,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_raster_stream_write_page(
        stream: *mut ImprintRasterStream,
        cairo_xrgb_data: *const u8,
        stride: c_int,
        width: c_uint,
        height: c_uint,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_raster_stream_finish(
        stream: *mut ImprintRasterStream,
        out_data: *mut *mut u8,
        out_len: *mut usize,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_raster_stream_free(stream: *mut ImprintRasterStream);
    fn imprint_live_raster_job_new(
        uri: *const c_char,
        fallback_uri: *const c_char,
        timeout_ms: c_int,
        job_name: *const c_char,
        cfg: *const ImprintRasterConfig,
        opts: *const ImprintPrintOptions,
        total_pages: c_uint,
        out: *mut *mut ImprintLiveRasterJob,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_live_raster_job_write_page(
        job: *mut ImprintLiveRasterJob,
        cairo_xrgb_data: *const u8,
        stride: c_int,
        width: c_uint,
        height: c_uint,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_live_raster_job_finish(
        job: *mut ImprintLiveRasterJob,
        out: *mut ImprintPrintResult,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_live_raster_job_cancel(job: *mut ImprintLiveRasterJob);
    fn imprint_submit_document(
        uri: *const c_char,
        fallback_uri: *const c_char,
        timeout_ms: c_int,
        job_name: *const c_char,
        document_format: *const c_char,
        supports_create_job: c_int,
        opts: *const ImprintPrintOptions,
        cfg: *const ImprintRasterConfig,
        doc_data: *const u8,
        doc_len: usize,
        out: *mut ImprintPrintResult,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_submit_raster_page(
        uri: *const c_char,
        fallback_uri: *const c_char,
        timeout_ms: c_int,
        job_name: *const c_char,
        cfg: *const ImprintRasterConfig,
        cairo_xrgb_data: *const u8,
        stride: c_int,
        width: c_uint,
        height: c_uint,
        out: *mut ImprintPrintResult,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> c_int;
    fn imprint_free_print_result(res: *mut ImprintPrintResult);
}

#[derive(Debug, Clone)]
pub struct CupsError {
    pub message: String,
}

impl fmt::Display for CupsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for CupsError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPrinter {
    pub name: String,
    pub uri: String,
    pub fallback_uri: Option<String>,
    pub host: String,
    pub port: i32,
    pub resource: String,
    pub make_and_model: Option<String>,
    pub uuid: Option<String>,
    pub location: Option<String>,
    pub admin_url: Option<String>,
    pub pdl: Option<String>,
    pub supports_color: bool,
    pub supports_duplex: bool,
    pub is_ipps: bool,
    pub is_manual: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrinterState {
    Idle,
    Processing,
    Stopped,
    Unknown(i32),
}

impl PrinterState {
    pub fn from_ipp(code: i32) -> Self {
        match code {
            3 => Self::Idle,
            4 => Self::Processing,
            5 => Self::Stopped,
            other => Self::Unknown(other),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Processing => "Printing",
            Self::Stopped => "Stopped",
            Self::Unknown(_) => "Unknown",
        }
    }

    pub fn ui_label(self) -> String {
        i18n::tr(self.label())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerInfo {
    pub name: String,
    pub color: String,
    pub marker_type: String,
    pub level: i32,
    pub low_level: i32,
    pub high_level: i32,
}

impl MarkerInfo {
    pub fn is_low(&self) -> bool {
        self.level >= 0 && self.level <= self.low_level
    }

    pub fn fraction(&self) -> f64 {
        if self.level < 0 {
            return 0.0;
        }
        let max = if self.high_level > 0 {
            self.high_level as f64
        } else {
            100.0
        };
        (self.level as f64 / max).clamp(0.0, 1.0)
    }

    pub fn sanitized_hex_color(&self) -> &str {
        let c = self.color.trim();
        if c.starts_with('#') && (c.len() == 7 || c.len() == 4) && c[1..].chars().all(|ch| ch.is_ascii_hexdigit()) {
            c
        } else {
            "#77767b"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterDetails {
    pub active_uri: String,
    pub resolved_ip: String,
    pub name: Option<String>,
    pub make_and_model: Option<String>,
    pub info: Option<String>,
    pub location: Option<String>,
    pub uuid: Option<String>,
    pub firmware: Option<String>,
    pub supply_info_uri: Option<String>,
    pub more_info_uri: Option<String>,
    pub state: PrinterState,
    pub state_reasons: Option<String>,
    pub color_mode_default: Option<String>,
    pub document_formats: Option<String>,
    pub pwg_resolutions: Option<String>,
    pub printer_resolutions: Option<String>,
    pub urf_supported: Option<String>,
    pub color_modes: Option<String>,
    pub sides_supported: Option<String>,
    pub sides_default: Option<String>,
    pub print_qualities: Option<String>,
    pub print_quality_default: Option<String>,
    pub media_types: Option<String>,
    pub media_type_default: Option<String>,
    pub media_sources: Option<String>,
    pub media_source_default: Option<String>,
    pub media_supported: Option<String>,
    pub media_ready: Option<String>,
    pub media_default: Option<String>,
    pub margin_top_mm100: Option<i32>,
    pub margin_bottom_mm100: Option<i32>,
    pub margin_left_mm100: Option<i32>,
    pub margin_right_mm100: Option<i32>,
    pub supports_borderless: bool,
    pub pwg_raster_types: Option<String>,
    pub copies_max: i32,
    pub supports_create_job: bool,
    pub operations_supported: Option<String>,
    pub identify_actions: Option<String>,
    pub supports_identify_printer: bool,
    pub markers: Vec<MarkerInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOrientation {
    Auto,
    Portrait,
    Landscape,
}

impl PageOrientation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Portrait => "Portrait",
            Self::Landscape => "Landscape",
        }
    }

    pub fn ui_label(self) -> String {
        i18n::tr(self.label())
    }

    pub fn from_keyword(s: &str) -> Result<Self, CupsError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "portrait" => Ok(Self::Portrait),
            "landscape" => Ok(Self::Landscape),
            other => Err(CupsError {
                message: format!("Invalid orientation '{other}' (expected auto, portrait, or landscape)"),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageScaling {
    FitToPage,
    ActualSize,
    FillPage,
}

impl PageScaling {
    pub fn label(self) -> &'static str {
        match self {
            Self::FitToPage => "Fit to Page",
            Self::ActualSize => "Actual Size (100%)",
            Self::FillPage => "Fill Page",
        }
    }

    pub fn ui_label(self) -> String {
        i18n::tr(self.label())
    }

    pub fn from_keyword(s: &str) -> Result<Self, CupsError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fit" | "fit-to-page" => Ok(Self::FitToPage),
            "none" | "actual" | "actual-size" => Ok(Self::ActualSize),
            "fill" | "fill-page" => Ok(Self::FillPage),
            other => Err(CupsError {
                message: format!("Invalid scaling '{other}' (expected fit, none, or fill)"),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageMarginsMm100 {
    pub top: i32,
    pub bottom: i32,
    pub left: i32,
    pub right: i32,
}

impl PageMarginsMm100 {
    pub const ZERO: Self = Self {
        top: 0,
        bottom: 0,
        left: 0,
        right: 0,
    };

    pub fn is_zero(self) -> bool {
        self.top == 0 && self.bottom == 0 && self.left == 0 && self.right == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PagesPerSheet {
    #[default]
    One,
    Two,
    Four,
}

impl PagesPerSheet {
    pub fn count(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Four => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::One => "1 Page per Sheet",
            Self::Two => "2 Pages per Sheet",
            Self::Four => "4 Pages per Sheet",
        }
    }

    pub fn ui_label(self) -> String {
        i18n::tr(self.label())
    }

    pub fn from_keyword(s: &str) -> Result<Self, CupsError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "1" | "1-up" => Ok(Self::One),
            "2" | "2-up" => Ok(Self::Two),
            "4" | "4-up" => Ok(Self::Four),
            other => Err(CupsError {
                message: format!("Invalid pages-per-sheet value '{other}' (expected 1, 2, or 4)"),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageSubset {
    #[default]
    All,
    Odd,
    Even,
}

impl PageSubset {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Pages",
            Self::Odd => "Odd Pages Only",
            Self::Even => "Even Pages Only",
        }
    }

    pub fn ui_label(self) -> String {
        i18n::tr(self.label())
    }

    pub fn from_keyword(s: &str) -> Result<Self, CupsError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" => Ok(Self::All),
            "odd" => Ok(Self::Odd),
            "even" => Ok(Self::Even),
            other => Err(CupsError {
                message: format!("Invalid page set '{other}' (expected all, odd, or even)"),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaChoice {
    pub keyword: String,
    pub label: String,
    pub width_mm100: i32,
    pub length_mm100: i32,
    pub is_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJobOptions {
    pub copies: i32,
    pub color_mode: Option<String>,
    pub sides: Option<String>,
    pub media: Option<String>,
    pub media_type: Option<String>,
    pub media_source: Option<String>,
    pub borderless: bool,
    pub print_quality: Option<String>,
    pub resolution_dpi: Option<i32>,
    pub orientation: PageOrientation,
    pub scaling: PageScaling,
    pub pages_per_sheet: PagesPerSheet,
    pub page_subset: PageSubset,
    pub reverse_order: bool,
    pub page_range: String,
    pub orientation_requested: Option<i32>,
    pub print_scaling: Option<String>,
    pub page_ranges: Vec<(i32, i32)>,
}

impl Default for PrintJobOptions {
    fn default() -> Self {
        Self {
            copies: 1,
            color_mode: None,
            sides: Some("one-sided".to_string()),
            media: None,
            media_type: None,
            media_source: None,
            borderless: false,
            print_quality: Some("normal".to_string()),
            resolution_dpi: None,
            orientation: PageOrientation::Auto,
            scaling: PageScaling::FitToPage,
            pages_per_sheet: PagesPerSheet::One,
            page_subset: PageSubset::All,
            reverse_order: false,
            page_range: String::new(),
            orientation_requested: None,
            print_scaling: None,
            page_ranges: Vec::new(),
        }
    }
}

impl PrintJobOptions {
    pub fn from_printer_details(details: &PrinterDetails) -> Self {
        let color_modes = details.supported_color_modes();
        let color_mode = details
            .color_mode_default
            .clone()
            .filter(|def| color_modes.iter().any(|m| m.eq_ignore_ascii_case(def)))
            .or_else(|| {
                color_modes
                    .iter()
                    .find(|m| m.eq_ignore_ascii_case("auto"))
                    .or_else(|| color_modes.iter().find(|m| m.eq_ignore_ascii_case("color")))
                    .or_else(|| color_modes.first())
                    .cloned()
            });

        let sides_list = details.supported_sides();
        let sides = details
            .sides_default
            .clone()
            .filter(|def| sides_list.iter().any(|s| s.eq_ignore_ascii_case(def)))
            .or_else(|| {
                sides_list
                    .iter()
                    .find(|s| s.eq_ignore_ascii_case("one-sided"))
                    .or_else(|| sides_list.first())
                    .cloned()
            })
            .or_else(|| Some("one-sided".to_string()));

        let media_list = details.supported_media();
        let media = details
            .media_default
            .clone()
            .filter(|def| {
                media_list
                    .iter()
                    .any(|m| m.is_ready && m.keyword.eq_ignore_ascii_case(def))
            })
            .or_else(|| media_list.iter().find(|m| m.is_ready).map(|m| m.keyword.clone()))
            .or_else(|| details.media_default.clone())
            .or_else(|| media_list.first().map(|m| m.keyword.clone()));

        let media_types = details.supported_media_types();
        let media_type = details
            .media_type_default
            .clone()
            .filter(|def| media_types.iter().any(|t| t.eq_ignore_ascii_case(def)))
            .or_else(|| {
                media_types
                    .iter()
                    .find(|t| t.eq_ignore_ascii_case("stationery"))
                    .or_else(|| media_types.first())
                    .cloned()
            });

        let media_sources = details.supported_media_sources();
        let media_source = details
            .media_source_default
            .clone()
            .filter(|def| media_sources.iter().any(|s| s.eq_ignore_ascii_case(def)))
            .or_else(|| {
                media_sources
                    .iter()
                    .find(|s| s.eq_ignore_ascii_case("auto"))
                    .or_else(|| media_sources.iter().find(|s| s.eq_ignore_ascii_case("main")))
                    .or_else(|| media_sources.first())
                    .cloned()
            });

        let qualities = details.supported_qualities();
        let print_quality = details
            .print_quality_default
            .clone()
            .filter(|def| qualities.iter().any(|q| q.eq_ignore_ascii_case(def)))
            .or_else(|| {
                qualities
                    .iter()
                    .find(|q| q.eq_ignore_ascii_case("normal"))
                    .or_else(|| qualities.first())
                    .cloned()
            })
            .or_else(|| Some("normal".to_string()));

        let dpis = details.supported_dpis();
        let resolution_dpi = dpis
            .iter()
            .copied()
            .find(|&d| d == 300)
            .or_else(|| dpis.iter().copied().find(|&d| d >= 300))
            .or_else(|| dpis.first().copied());

        Self {
            copies: 1,
            color_mode,
            sides,
            media,
            media_type,
            media_source,
            borderless: false,
            print_quality,
            resolution_dpi,
            orientation: PageOrientation::Auto,
            scaling: PageScaling::FitToPage,
            pages_per_sheet: PagesPerSheet::One,
            page_subset: PageSubset::All,
            reverse_order: false,
            page_range: String::new(),
            orientation_requested: None,
            print_scaling: None,
            page_ranges: Vec::new(),
        }
    }

    pub fn requires_raster_imposition(&self) -> bool {
        self.pages_per_sheet != PagesPerSheet::One
            || self.page_subset != PageSubset::All
            || self.reverse_order
    }

    pub fn imposed_side_count(&self, selected_pages: usize) -> usize {
        selected_pages.div_ceil(self.pages_per_sheet.count())
    }

    pub fn is_duplex(&self) -> bool {
        self.sides.as_deref().is_some_and(|s| {
            s.eq_ignore_ascii_case("two-sided-long-edge")
                || s.eq_ignore_ascii_case("two-sided-short-edge")
        })
    }

    pub fn sheet_count(&self, pages_per_copy: usize) -> usize {
        let copies = self.copies.max(1) as usize;
        if self.is_duplex() {
            pages_per_copy.div_ceil(2).saturating_mul(copies)
        } else {
            pages_per_copy.saturating_mul(copies)
        }
    }

    pub fn is_monochrome(&self) -> bool {
        self.color_mode.as_deref().is_some_and(|m| {
            m.eq_ignore_ascii_case("monochrome")
                || m.eq_ignore_ascii_case("auto-monochrome")
                || m.eq_ignore_ascii_case("process-monochrome")
        })
    }

    pub fn quality_ipp_code(&self) -> i32 {
        match self.print_quality.as_deref().map(str::to_ascii_lowercase).as_deref() {
            Some("draft") | Some("3") => 3,
            Some("high") | Some("5") => 5,
            Some("normal") | Some("4") | None => 4,
            _ => 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterConfig {
    pub active_uri: String,
    pub document_format: String,
    pub raster_type: String,
    pub media_name: String,
    pub media_width_mm100: i32,
    pub media_length_mm100: i32,
    pub xdpi: i32,
    pub ydpi: i32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub is_color: bool,
    pub supports_create_job: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJobResult {
    pub job_id: i32,
    pub bytes_sent: usize,
    pub active_uri: String,
    pub document_format: String,
    pub raster_config: RasterConfig,
}

unsafe fn ptr_to_opt_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        None
    } else {
        let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

pub fn cups_version() -> String {
    unsafe {
        let ptr = imprint_cups_version();
        if ptr.is_null() {
            "3.0".to_string()
        } else {
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
}

pub fn discover_printers(timeout_ms: i32) -> Result<Vec<DiscoveredPrinter>, CupsError> {
    let mut raw_list = ImprintDiscoveredList {
        items: std::ptr::null_mut(),
        count: 0,
    };
    let mut err_buf = vec![0u8; 512];

    let rc = unsafe {
        imprint_discover_printers(
            timeout_ms as c_int,
            &mut raw_list,
            err_buf.as_mut_ptr() as *mut c_char,
            err_buf.len(),
        )
    };

    if rc != 0 {
        let msg = unsafe { CStr::from_ptr(err_buf.as_ptr() as *const c_char) }
            .to_string_lossy()
            .into_owned();
        unsafe { imprint_free_discovered_list(&mut raw_list) };
        return Err(CupsError {
            message: if msg.is_empty() {
                "Printer discovery failed".to_string()
            } else {
                msg
            },
        });
    }

    let mut printers = Vec::with_capacity(raw_list.count);
    if !raw_list.items.is_null() && raw_list.count > 0 {
        let slice = unsafe { std::slice::from_raw_parts(raw_list.items, raw_list.count) };
        for item in slice {
            let uri = unsafe { ptr_to_opt_string(item.uri) }.unwrap_or_default();
            if uri.is_empty() {
                continue;
            }
            let host = unsafe { ptr_to_opt_string(item.host) }.unwrap_or_default();
            let name = unsafe { ptr_to_opt_string(item.name) }.unwrap_or_else(|| host.clone());
            printers.push(DiscoveredPrinter {
                name,
                uri,
                fallback_uri: unsafe { ptr_to_opt_string(item.fallback_uri) },
                host,
                port: item.port,
                resource: unsafe { ptr_to_opt_string(item.resource) }.unwrap_or_else(|| "/ipp/print".to_string()),
                make_and_model: unsafe { ptr_to_opt_string(item.make_and_model) },
                uuid: unsafe { ptr_to_opt_string(item.uuid) },
                location: unsafe { ptr_to_opt_string(item.location) },
                admin_url: unsafe { ptr_to_opt_string(item.admin_url) },
                pdl: unsafe { ptr_to_opt_string(item.pdl) },
                supports_color: item.supports_color != 0,
                supports_duplex: item.supports_duplex != 0,
                is_ipps: item.is_ipps != 0,
                is_manual: false,
            });
        }
    }

    unsafe { imprint_free_discovered_list(&mut raw_list) };
    printers.sort_by_key(|a| a.name.to_lowercase());
    Ok(printers)
}

pub fn probe_printer(
    uri: &str,
    fallback_uri: Option<&str>,
    timeout_ms: i32,
) -> Result<PrinterDetails, CupsError> {
    let c_uri = CString::new(uri).map_err(|_| CupsError {
        message: "Printer URI contains invalid NUL byte".to_string(),
    })?;
    let c_fallback = match fallback_uri {
        Some(f) if !f.is_empty() => Some(CString::new(f).map_err(|_| CupsError {
            message: "Fallback URI contains invalid NUL byte".to_string(),
        })?),
        _ => None,
    };

    let mut raw = unsafe { std::mem::zeroed::<ImprintPrinterDetails>() };
    let mut err_buf = vec![0u8; 512];

    let rc = unsafe {
        imprint_probe_printer(
            c_uri.as_ptr(),
            c_fallback.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            timeout_ms as c_int,
            &mut raw,
            err_buf.as_mut_ptr() as *mut c_char,
            err_buf.len(),
        )
    };

    if rc != 0 {
        let msg = unsafe { CStr::from_ptr(err_buf.as_ptr() as *const c_char) }
            .to_string_lossy()
            .into_owned();
        unsafe { imprint_free_printer_details(&mut raw) };
        return Err(CupsError {
            message: if msg.is_empty() {
                "Failed to query IPP printer attributes".to_string()
            } else {
                msg
            },
        });
    }

    let mut markers = Vec::with_capacity(raw.num_markers);
    if !raw.markers.is_null() && raw.num_markers > 0 {
        let slice = unsafe { std::slice::from_raw_parts(raw.markers, raw.num_markers) };
        for m in slice {
            markers.push(MarkerInfo {
                name: unsafe { ptr_to_opt_string(m.name) }.unwrap_or_else(|| "Supply".to_string()),
                color: unsafe { ptr_to_opt_string(m.color) }.unwrap_or_else(|| "#77767b".to_string()),
                marker_type: unsafe { ptr_to_opt_string(m.marker_type) }.unwrap_or_else(|| "unknown".to_string()),
                level: m.level,
                low_level: m.low_level,
                high_level: m.high_level,
            });
        }
    }

    let details = PrinterDetails {
        active_uri: unsafe { ptr_to_opt_string(raw.active_uri) }.unwrap_or_else(|| uri.to_string()),
        resolved_ip: unsafe { ptr_to_opt_string(raw.resolved_ip) }.unwrap_or_default(),
        name: unsafe { ptr_to_opt_string(raw.name) },
        make_and_model: unsafe { ptr_to_opt_string(raw.make_and_model) },
        info: unsafe { ptr_to_opt_string(raw.info) },
        location: unsafe { ptr_to_opt_string(raw.location) },
        uuid: unsafe { ptr_to_opt_string(raw.uuid) },
        firmware: unsafe { ptr_to_opt_string(raw.firmware) },
        supply_info_uri: unsafe { ptr_to_opt_string(raw.supply_info_uri) },
        more_info_uri: unsafe { ptr_to_opt_string(raw.more_info_uri) },
        state: PrinterState::from_ipp(raw.state as i32),
        state_reasons: unsafe { ptr_to_opt_string(raw.state_reasons) },
        color_mode_default: unsafe { ptr_to_opt_string(raw.color_mode_default) },
        document_formats: unsafe { ptr_to_opt_string(raw.document_formats) },
        pwg_resolutions: unsafe { ptr_to_opt_string(raw.pwg_resolutions) },
        printer_resolutions: unsafe { ptr_to_opt_string(raw.printer_resolutions) },
        urf_supported: unsafe { ptr_to_opt_string(raw.urf_supported) },
        color_modes: unsafe { ptr_to_opt_string(raw.color_modes) },
        sides_supported: unsafe { ptr_to_opt_string(raw.sides_supported) },
        sides_default: unsafe { ptr_to_opt_string(raw.sides_default) },
        print_qualities: unsafe { ptr_to_opt_string(raw.print_qualities) },
        print_quality_default: unsafe { ptr_to_opt_string(raw.print_quality_default) },
        media_types: unsafe { ptr_to_opt_string(raw.media_types) },
        media_type_default: unsafe { ptr_to_opt_string(raw.media_type_default) },
        media_sources: unsafe { ptr_to_opt_string(raw.media_sources) },
        media_source_default: unsafe { ptr_to_opt_string(raw.media_source_default) },
        media_supported: unsafe { ptr_to_opt_string(raw.media_supported) },
        media_ready: unsafe { ptr_to_opt_string(raw.media_ready) },
        media_default: unsafe { ptr_to_opt_string(raw.media_default) },
        margin_top_mm100: (raw.margin_top_mm100 >= 0).then_some(raw.margin_top_mm100 as i32),
        margin_bottom_mm100: (raw.margin_bottom_mm100 >= 0)
            .then_some(raw.margin_bottom_mm100 as i32),
        margin_left_mm100: (raw.margin_left_mm100 >= 0).then_some(raw.margin_left_mm100 as i32),
        margin_right_mm100: (raw.margin_right_mm100 >= 0).then_some(raw.margin_right_mm100 as i32),
        supports_borderless: raw.supports_borderless != 0,
        pwg_raster_types: unsafe { ptr_to_opt_string(raw.pwg_raster_types) },
        copies_max: raw.copies_max.max(1),
        supports_create_job: raw.supports_create_job != 0,
        operations_supported: unsafe { ptr_to_opt_string(raw.operations_supported) },
        identify_actions: unsafe { ptr_to_opt_string(raw.identify_actions) },
        supports_identify_printer: raw.supports_identify_printer != 0,
        markers,
    };

    unsafe { imprint_free_printer_details(&mut raw) };
    Ok(details)
}

/// Sends an IPP `Identify-Printer` (0x003c) request so the physical printer flashes,
/// beeps, or displays a message without printing anything.
pub fn identify_printer(
    uri: &str,
    fallback_uri: Option<&str>,
    timeout_ms: i32,
    action: Option<&str>,
    message: Option<&str>,
) -> Result<(), CupsError> {
    let c_uri = CString::new(uri).map_err(|_| CupsError {
        message: "Printer URI contains invalid NUL byte".to_string(),
    })?;
    let c_fallback = match fallback_uri {
        Some(f) if !f.is_empty() => Some(CString::new(f).map_err(|_| CupsError {
            message: "Fallback URI contains invalid NUL byte".to_string(),
        })?),
        _ => None,
    };
    let c_action = match action {
        Some(a) if !a.trim().is_empty() => Some(CString::new(a.trim()).map_err(|_| CupsError {
            message: "Identify action contains invalid NUL byte".to_string(),
        })?),
        _ => None,
    };
    let c_message = match message {
        Some(m) if !m.trim().is_empty() => Some(CString::new(m.trim()).map_err(|_| CupsError {
            message: "Identify message contains invalid NUL byte".to_string(),
        })?),
        _ => None,
    };

    let mut err_buf = vec![0u8; 512];
    let rc = unsafe {
        imprint_identify_printer(
            c_uri.as_ptr(),
            c_fallback.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            timeout_ms as c_int,
            c_action.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            c_message.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            err_buf.as_mut_ptr() as *mut c_char,
            err_buf.len(),
        )
    };
    if rc != 0 {
        return Err(c_err_message(&err_buf, "Failed to identify printer via IPP"));
    }
    Ok(())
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

struct OwnedCRasterConfig {
    _active_uri: CString,
    _document_format: CString,
    _raster_type: CString,
    _media_name: CString,
    raw: ImprintRasterConfig,
}

impl OwnedCRasterConfig {
    fn new(cfg: &RasterConfig) -> Result<Self, CupsError> {
        let active_uri = CString::new(cfg.active_uri.as_str()).map_err(|_| CupsError {
            message: "Active URI contains invalid NUL byte".to_string(),
        })?;
        let document_format = CString::new(cfg.document_format.as_str()).map_err(|_| CupsError {
            message: "Document format contains invalid NUL byte".to_string(),
        })?;
        let raster_type = CString::new(cfg.raster_type.as_str()).map_err(|_| CupsError {
            message: "Raster type contains invalid NUL byte".to_string(),
        })?;
        let media_name = CString::new(cfg.media_name.as_str()).map_err(|_| CupsError {
            message: "Media name contains invalid NUL byte".to_string(),
        })?;

        let raw = ImprintRasterConfig {
            active_uri: active_uri.as_ptr() as *mut c_char,
            document_format: document_format.as_ptr() as *mut c_char,
            raster_type: raster_type.as_ptr() as *mut c_char,
            media_name: media_name.as_ptr() as *mut c_char,
            media_width_mm100: cfg.media_width_mm100 as c_int,
            media_length_mm100: cfg.media_length_mm100 as c_int,
            xdpi: cfg.xdpi as c_int,
            ydpi: cfg.ydpi as c_int,
            pixel_width: cfg.pixel_width as c_uint,
            pixel_height: cfg.pixel_height as c_uint,
            is_color: if cfg.is_color { 1 } else { 0 },
            supports_create_job: if cfg.supports_create_job { 1 } else { 0 },
        };

        Ok(Self {
            _active_uri: active_uri,
            _document_format: document_format,
            _raster_type: raster_type,
            _media_name: media_name,
            raw,
        })
    }
}

struct OwnedCPrintOptions {
    _media_name: Option<CString>,
    _media_type: Option<CString>,
    _media_source: Option<CString>,
    _color_mode: Option<CString>,
    _sides: Option<CString>,
    _print_scaling: Option<CString>,
    _page_range_lowers: Vec<c_int>,
    _page_range_uppers: Vec<c_int>,
    raw: ImprintPrintOptions,
}

impl OwnedCPrintOptions {
    fn new(opts: &PrintJobOptions) -> Result<Self, CupsError> {
        let opt_cstr = |s: Option<&str>, label: &str| -> Result<Option<CString>, CupsError> {
            match s.map(str::trim).filter(|v| !v.is_empty()) {
                Some(v) => Ok(Some(CString::new(v).map_err(|_| CupsError {
                    message: format!("{label} contains invalid NUL byte"),
                })?)),
                None => Ok(None),
            }
        };

        let media_name = opt_cstr(opts.media.as_deref(), "Media name")?;
        let media_type = opt_cstr(opts.media_type.as_deref(), "Media type")?;
        let media_source = opt_cstr(opts.media_source.as_deref(), "Media source")?;
        let color_mode = opt_cstr(opts.color_mode.as_deref(), "Color mode")?;
        let sides = opt_cstr(opts.sides.as_deref(), "Sides")?;
        let print_scaling = opt_cstr(opts.print_scaling.as_deref(), "Print scaling")?;
        let page_range_lowers: Vec<c_int> =
            opts.page_ranges.iter().map(|&(lo, _)| lo as c_int).collect();
        let page_range_uppers: Vec<c_int> =
            opts.page_ranges.iter().map(|&(_, hi)| hi as c_int).collect();
        let num_page_ranges = c_int::try_from(opts.page_ranges.len()).unwrap_or(0);

        let raw = ImprintPrintOptions {
            media_name: media_name.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            media_type: media_type.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            media_source: media_source
                .as_ref()
                .map_or(std::ptr::null(), |s| s.as_ptr()),
            borderless: if opts.borderless { 1 } else { 0 },
            color_mode: color_mode.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            sides: sides.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            print_quality: opts.quality_ipp_code() as c_int,
            resolution_dpi: opts.resolution_dpi.unwrap_or(0) as c_int,
            copies: opts.copies.max(1) as c_int,
            orientation_requested: opts.orientation_requested.unwrap_or(0) as c_int,
            print_scaling: print_scaling.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            page_range_lowers: if num_page_ranges > 0 {
                page_range_lowers.as_ptr()
            } else {
                std::ptr::null()
            },
            page_range_uppers: if num_page_ranges > 0 {
                page_range_uppers.as_ptr()
            } else {
                std::ptr::null()
            },
            num_page_ranges,
        };

        Ok(Self {
            _media_name: media_name,
            _media_type: media_type,
            _media_source: media_source,
            _color_mode: color_mode,
            _sides: sides,
            _print_scaling: print_scaling,
            _page_range_lowers: page_range_lowers,
            _page_range_uppers: page_range_uppers,
            raw,
        })
    }
}

pub fn resolve_media_dimensions(media_name: &str) -> Option<(i32, i32)> {
    let c_media = CString::new(media_name.trim()).ok()?;
    let mut w: c_int = 0;
    let mut l: c_int = 0;
    let rc = unsafe { imprint_resolve_media_dimensions(c_media.as_ptr(), &mut w, &mut l) };
    if rc == 0 && w > 0 && l > 0 {
        Some((w as i32, l as i32))
    } else {
        None
    }
}

pub fn query_raster_config(
    uri: &str,
    fallback_uri: Option<&str>,
    timeout_ms: i32,
) -> Result<RasterConfig, CupsError> {
    query_raster_config_with_options(uri, fallback_uri, timeout_ms, None)
}

pub fn query_raster_config_with_options(
    uri: &str,
    fallback_uri: Option<&str>,
    timeout_ms: i32,
    opts: Option<&PrintJobOptions>,
) -> Result<RasterConfig, CupsError> {
    let c_uri = CString::new(uri).map_err(|_| CupsError {
        message: "Printer URI contains invalid NUL byte".to_string(),
    })?;
    let c_fallback = match fallback_uri {
        Some(f) if !f.is_empty() => Some(CString::new(f).map_err(|_| CupsError {
            message: "Fallback URI contains invalid NUL byte".to_string(),
        })?),
        _ => None,
    };
    let c_opts = opts.map(OwnedCPrintOptions::new).transpose()?;

    let mut raw = unsafe { std::mem::zeroed::<ImprintRasterConfig>() };
    let mut err_buf = vec![0u8; 512];

    let rc = unsafe {
        match c_opts.as_ref() {
            Some(o) => imprint_query_raster_config_with_options(
                c_uri.as_ptr(),
                c_fallback.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                timeout_ms as c_int,
                &o.raw,
                &mut raw,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            ),
            None => imprint_query_raster_config(
                c_uri.as_ptr(),
                c_fallback.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                timeout_ms as c_int,
                &mut raw,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            ),
        }
    };

    if rc != 0 {
        unsafe { imprint_free_raster_config(&mut raw) };
        return Err(c_err_message(&err_buf, "Failed to negotiate raster format"));
    }

    let cfg = RasterConfig {
        active_uri: unsafe { ptr_to_opt_string(raw.active_uri) }.unwrap_or_else(|| uri.to_string()),
        document_format: unsafe { ptr_to_opt_string(raw.document_format) }.unwrap_or_default(),
        raster_type: unsafe { ptr_to_opt_string(raw.raster_type) }.unwrap_or_default(),
        media_name: unsafe { ptr_to_opt_string(raw.media_name) }.unwrap_or_default(),
        media_width_mm100: raw.media_width_mm100 as i32,
        media_length_mm100: raw.media_length_mm100 as i32,
        xdpi: raw.xdpi as i32,
        ydpi: raw.ydpi as i32,
        pixel_width: raw.pixel_width as u32,
        pixel_height: raw.pixel_height as u32,
        is_color: raw.is_color != 0,
        supports_create_job: raw.supports_create_job != 0,
    };

    unsafe { imprint_free_raster_config(&mut raw) };
    Ok(cfg)
}

fn raster_type_is_color(raster_type: &str) -> bool {
    !matches!(
        raster_type,
        "sgray_8" | "sgray_1" | "sgray_16" | "black_8" | "black_1" | "black_16"
    )
}

/// Builds a `RasterConfig` locally from already-probed `PrinterDetails` with zero
/// network round-trips. Matches the format, media, resolution, and color-space
/// negotiation rules in `imprint_query_raster_config_with_options`.
pub fn build_raster_config_from_details(
    details: &PrinterDetails,
    opts: Option<&PrintJobOptions>,
) -> Result<RasterConfig, CupsError> {
    let formats = split_csv_unique(details.document_formats.as_deref());
    let doc_format = if formats
        .iter()
        .any(|f| f.eq_ignore_ascii_case("image/pwg-raster"))
    {
        "image/pwg-raster"
    } else if formats.iter().any(|f| f.eq_ignore_ascii_case("image/urf")) {
        "image/urf"
    } else {
        return Err(CupsError {
            message: "Printer does not advertise image/pwg-raster or image/urf".to_string(),
        });
    };

    let media_choices = details.supported_media();
    let preferred_media = opts
        .and_then(|o| o.media.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let media_name = preferred_media
        .filter(|m| resolve_media_dimensions(m).is_some())
        .or_else(|| {
            details.media_default.as_deref().filter(|def| {
                media_choices
                    .iter()
                    .any(|m| m.is_ready && m.keyword.eq_ignore_ascii_case(def))
            })
        })
        .or_else(|| {
            media_choices
                .iter()
                .find(|m| m.is_ready && m.keyword.eq_ignore_ascii_case("iso_a4_210x297mm"))
                .or_else(|| {
                    media_choices
                        .iter()
                        .find(|m| m.is_ready && m.keyword.eq_ignore_ascii_case("na_letter_8.5x11in"))
                })
                .or_else(|| media_choices.iter().find(|m| m.is_ready))
                .map(|m| m.keyword.as_str())
        })
        .or(details.media_default.as_deref())
        .unwrap_or("iso_a4_210x297mm");

    let dpis = details.supported_dpis();
    let desired_dpi = opts.and_then(|o| o.resolution_dpi).unwrap_or(0);
    let dpi = if desired_dpi > 0 {
        if dpis.contains(&desired_dpi) {
            desired_dpi
        } else {
            dpis.iter()
                .copied()
                .min_by_key(|&d| (d - desired_dpi).abs())
                .unwrap_or(desired_dpi)
        }
    } else if dpis.contains(&300) {
        300
    } else {
        dpis.iter()
            .copied()
            .find(|&d| d >= 300)
            .or_else(|| dpis.iter().copied().max())
            .unwrap_or(300)
    };

    let wants_mono = opts.is_some_and(PrintJobOptions::is_monochrome);
    let raster_type = if doc_format == "image/pwg-raster" {
        let types = split_csv_unique(details.pwg_raster_types.as_deref());
        let has_type = |t: &str| types.iter().any(|x| x.eq_ignore_ascii_case(t));
        if wants_mono {
            if has_type("sgray_8") {
                "sgray_8"
            } else if has_type("black_8") {
                "black_8"
            } else {
                "sgray_8"
            }
        } else if !types.is_empty() {
            if has_type("srgb_8") {
                "srgb_8"
            } else if has_type("rgb_8") {
                "rgb_8"
            } else if has_type("cmyk_8") {
                "cmyk_8"
            } else if has_type("sgray_8") {
                "sgray_8"
            } else if has_type("black_8") {
                "black_8"
            } else {
                "srgb_8"
            }
        } else {
            let cmodes = split_csv_unique(details.color_modes.as_deref());
            if cmodes.iter().any(|m| m.eq_ignore_ascii_case("color")) {
                "srgb_8"
            } else {
                "sgray_8"
            }
        }
    } else {
        let urf = split_csv_unique(details.urf_supported.as_deref());
        let has_urf = |t: &str| urf.iter().any(|x| x.eq_ignore_ascii_case(t));
        if wants_mono {
            "sgray_8"
        } else if has_urf("SRGB24") {
            "srgb_8"
        } else if has_urf("ADOBERGB24") {
            "adobe-rgb_8"
        } else if has_urf("W8") {
            "sgray_8"
        } else {
            let cmodes = split_csv_unique(details.color_modes.as_deref());
            if !cmodes.is_empty() && !cmodes.iter().any(|m| m.eq_ignore_ascii_case("color")) {
                "sgray_8"
            } else {
                "srgb_8"
            }
        }
    };

    let is_color = !wants_mono && raster_type_is_color(raster_type);
    let media_type = opts
        .and_then(|o| o.media_type.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let sides = opts
        .and_then(|o| o.sides.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("one-sided");
    let quality = opts.map_or(4, PrintJobOptions::quality_ipp_code);

    let c_uri = CString::new(details.active_uri.as_str()).map_err(|_| CupsError {
        message: "Active URI contains invalid NUL byte".to_string(),
    })?;
    let c_fmt = CString::new(doc_format).map_err(|_| CupsError {
        message: "Document format contains invalid NUL byte".to_string(),
    })?;
    let c_rtype = CString::new(raster_type).map_err(|_| CupsError {
        message: "Raster type contains invalid NUL byte".to_string(),
    })?;
    let c_media = CString::new(media_name).map_err(|_| CupsError {
        message: "Media name contains invalid NUL byte".to_string(),
    })?;
    let c_mtype = media_type
        .map(|s| {
            CString::new(s).map_err(|_| CupsError {
                message: "Media type contains invalid NUL byte".to_string(),
            })
        })
        .transpose()?;
    let c_sides = CString::new(sides).map_err(|_| CupsError {
        message: "Sides contains invalid NUL byte".to_string(),
    })?;

    let mut raw = unsafe { std::mem::zeroed::<ImprintRasterConfig>() };
    let mut err_buf = vec![0u8; 512];
    let rc = unsafe {
        imprint_build_raster_config(
            c_uri.as_ptr(),
            c_fmt.as_ptr(),
            c_rtype.as_ptr(),
            c_media.as_ptr(),
            dpi as c_int,
            if is_color { 1 } else { 0 },
            c_mtype.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            c_sides.as_ptr(),
            quality as c_int,
            if details.supports_create_job { 1 } else { 0 },
            &mut raw,
            err_buf.as_mut_ptr() as *mut c_char,
            err_buf.len(),
        )
    };
    if rc != 0 {
        unsafe { imprint_free_raster_config(&mut raw) };
        return Err(c_err_message(&err_buf, "Failed to build raster config"));
    }

    let cfg = RasterConfig {
        active_uri: unsafe { ptr_to_opt_string(raw.active_uri) }
            .unwrap_or_else(|| details.active_uri.clone()),
        document_format: unsafe { ptr_to_opt_string(raw.document_format) }.unwrap_or_default(),
        raster_type: unsafe { ptr_to_opt_string(raw.raster_type) }.unwrap_or_default(),
        media_name: unsafe { ptr_to_opt_string(raw.media_name) }.unwrap_or_default(),
        media_width_mm100: raw.media_width_mm100 as i32,
        media_length_mm100: raw.media_length_mm100 as i32,
        xdpi: raw.xdpi as i32,
        ydpi: raw.ydpi as i32,
        pixel_width: raw.pixel_width as u32,
        pixel_height: raw.pixel_height as u32,
        is_color: raw.is_color != 0,
        supports_create_job: raw.supports_create_job != 0,
    };
    unsafe { imprint_free_raster_config(&mut raw) };
    Ok(cfg)
}

fn validate_surface_slice(
    cairo_xrgb_data: &[u8],
    stride: i32,
    width: u32,
    height: u32,
) -> Result<(), CupsError> {
    if stride <= 0 || width == 0 || height == 0 {
        return Err(CupsError {
            message: "Invalid image dimensions or stride".to_string(),
        });
    }
    let min_stride = (width as usize).saturating_mul(4);
    if (stride as usize) < min_stride {
        return Err(CupsError {
            message: "Image stride is smaller than row width".to_string(),
        });
    }
    let required = (stride as usize).saturating_mul(height as usize);
    if cairo_xrgb_data.len() < required {
        return Err(CupsError {
            message: "Image buffer is smaller than expected surface size".to_string(),
        });
    }
    Ok(())
}

pub fn encode_raster_page(
    cfg: &RasterConfig,
    cairo_xrgb_data: &[u8],
    stride: i32,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, CupsError> {
    validate_surface_slice(cairo_xrgb_data, stride, width, height)?;
    let c_cfg = OwnedCRasterConfig::new(cfg)?;
    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_len: usize = 0;
    let mut err_buf = vec![0u8; 512];

    let rc = unsafe {
        imprint_encode_raster_page(
            &c_cfg.raw,
            cairo_xrgb_data.as_ptr(),
            stride as c_int,
            width as c_uint,
            height as c_uint,
            &mut out_ptr,
            &mut out_len,
            err_buf.as_mut_ptr() as *mut c_char,
            err_buf.len(),
        )
    };

    if rc != 0 || out_ptr.is_null() {
        if !out_ptr.is_null() {
            unsafe { imprint_free_buffer(out_ptr) };
        }
        return Err(c_err_message(&err_buf, "Failed to encode raster page"));
    }

    let encoded = unsafe { std::slice::from_raw_parts(out_ptr, out_len) }.to_vec();
    unsafe { imprint_free_buffer(out_ptr) };
    Ok(encoded)
}

pub struct RasterStream {
    ptr: *mut ImprintRasterStream,
}

impl RasterStream {
    pub fn new(
        cfg: &RasterConfig,
        opts: Option<&PrintJobOptions>,
        total_pages: u32,
    ) -> Result<Self, CupsError> {
        let c_cfg = OwnedCRasterConfig::new(cfg)?;
        let c_opts = opts.map(OwnedCPrintOptions::new).transpose()?;
        let mut ptr: *mut ImprintRasterStream = std::ptr::null_mut();
        let mut err_buf = vec![0u8; 512];

        let rc = unsafe {
            imprint_raster_stream_new(
                &c_cfg.raw,
                c_opts.as_ref().map_or(std::ptr::null(), |o| &o.raw),
                total_pages as c_uint,
                &mut ptr,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };

        if rc != 0 || ptr.is_null() {
            if !ptr.is_null() {
                unsafe { imprint_raster_stream_free(ptr) };
            }
            return Err(c_err_message(&err_buf, "Failed to initialize raster stream"));
        }

        Ok(Self { ptr })
    }

    pub fn write_page(
        &mut self,
        cairo_xrgb_data: &[u8],
        stride: i32,
        width: u32,
        height: u32,
    ) -> Result<(), CupsError> {
        validate_surface_slice(cairo_xrgb_data, stride, width, height)?;
        let mut err_buf = vec![0u8; 512];
        let rc = unsafe {
            imprint_raster_stream_write_page(
                self.ptr,
                cairo_xrgb_data.as_ptr(),
                stride as c_int,
                width as c_uint,
                height as c_uint,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };
        if rc != 0 {
            return Err(c_err_message(&err_buf, "Failed to write raster page"));
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Vec<u8>, CupsError> {
        let mut out_ptr: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        let mut err_buf = vec![0u8; 512];

        let ptr = self.ptr;
        self.ptr = std::ptr::null_mut();

        let rc = unsafe {
            imprint_raster_stream_finish(
                ptr,
                &mut out_ptr,
                &mut out_len,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };

        if rc != 0 || out_ptr.is_null() {
            if !out_ptr.is_null() {
                unsafe { imprint_free_buffer(out_ptr) };
            }
            return Err(c_err_message(&err_buf, "Failed to finalize raster stream"));
        }

        let encoded = unsafe { std::slice::from_raw_parts(out_ptr, out_len) }.to_vec();
        unsafe { imprint_free_buffer(out_ptr) };
        Ok(encoded)
    }
}

impl Drop for RasterStream {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { imprint_raster_stream_free(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// Chunked HTTP streaming IPP `Print-Job` handle for PWG Raster / Apple Raster (URF).
/// Writes each rendered page straight to the network socket in O(1 page) memory and
/// supports clean mid-job cancellation.
pub struct LiveRasterJob {
    ptr: *mut ImprintLiveRasterJob,
    cfg: RasterConfig,
}

impl LiveRasterJob {
    pub fn new(
        uri: &str,
        fallback_uri: Option<&str>,
        timeout_ms: i32,
        job_name: &str,
        cfg: &RasterConfig,
        opts: Option<&PrintJobOptions>,
        total_pages: u32,
    ) -> Result<Self, CupsError> {
        let c_uri = CString::new(uri).map_err(|_| CupsError {
            message: "Printer URI contains invalid NUL byte".to_string(),
        })?;
        let c_fallback = match fallback_uri {
            Some(f) if !f.is_empty() => Some(CString::new(f).map_err(|_| CupsError {
                message: "Fallback URI contains invalid NUL byte".to_string(),
            })?),
            _ => None,
        };
        let c_job_name = CString::new(job_name).map_err(|_| CupsError {
            message: "Job name contains invalid NUL byte".to_string(),
        })?;
        let c_cfg = OwnedCRasterConfig::new(cfg)?;
        let c_opts = opts.map(OwnedCPrintOptions::new).transpose()?;
        let mut ptr: *mut ImprintLiveRasterJob = std::ptr::null_mut();
        let mut err_buf = vec![0u8; 512];

        let rc = unsafe {
            imprint_live_raster_job_new(
                c_uri.as_ptr(),
                c_fallback.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                timeout_ms as c_int,
                c_job_name.as_ptr(),
                &c_cfg.raw,
                c_opts.as_ref().map_or(std::ptr::null(), |o| &o.raw),
                total_pages as c_uint,
                &mut ptr,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };
        if rc != 0 || ptr.is_null() {
            if !ptr.is_null() {
                unsafe { imprint_live_raster_job_cancel(ptr) };
            }
            return Err(c_err_message(
                &err_buf,
                "Failed to start streaming raster print job",
            ));
        }

        Ok(Self {
            ptr,
            cfg: cfg.clone(),
        })
    }

    pub fn write_page(
        &mut self,
        cairo_xrgb_data: &[u8],
        stride: i32,
        width: u32,
        height: u32,
    ) -> Result<(), CupsError> {
        validate_surface_slice(cairo_xrgb_data, stride, width, height)?;
        let mut err_buf = vec![0u8; 512];
        let rc = unsafe {
            imprint_live_raster_job_write_page(
                self.ptr,
                cairo_xrgb_data.as_ptr(),
                stride as c_int,
                width as c_uint,
                height as c_uint,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };
        if rc != 0 {
            return Err(c_err_message(
                &err_buf,
                "Failed to stream raster page to printer",
            ));
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<PrintJobResult, CupsError> {
        let mut raw = unsafe { std::mem::zeroed::<ImprintPrintResult>() };
        let mut err_buf = vec![0u8; 512];
        let ptr = self.ptr;
        self.ptr = std::ptr::null_mut();

        let rc = unsafe {
            imprint_live_raster_job_finish(
                ptr,
                &mut raw,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };
        if rc != 0 {
            unsafe { imprint_free_print_result(&mut raw) };
            return Err(c_err_message(
                &err_buf,
                "Failed to finalize streaming raster print job",
            ));
        }

        let result = PrintJobResult {
            job_id: raw.job_id as i32,
            bytes_sent: raw.bytes_sent,
            active_uri: unsafe { ptr_to_opt_string(raw.active_uri) }
                .unwrap_or_else(|| self.cfg.active_uri.clone()),
            document_format: unsafe { ptr_to_opt_string(raw.document_format) }
                .unwrap_or_else(|| self.cfg.document_format.clone()),
            raster_config: self.cfg.clone(),
        };
        unsafe { imprint_free_print_result(&mut raw) };
        Ok(result)
    }

    pub fn cancel(mut self) {
        if !self.ptr.is_null() {
            let ptr = self.ptr;
            self.ptr = std::ptr::null_mut();
            unsafe { imprint_live_raster_job_cancel(ptr) };
        }
    }
}

impl Drop for LiveRasterJob {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { imprint_live_raster_job_cancel(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn submit_document(
    uri: &str,
    fallback_uri: Option<&str>,
    timeout_ms: i32,
    job_name: &str,
    document_format: &str,
    supports_create_job: bool,
    opts: Option<&PrintJobOptions>,
    cfg: &RasterConfig,
    doc_data: &[u8],
) -> Result<PrintJobResult, CupsError> {
    if doc_data.is_empty() {
        return Err(CupsError {
            message: "Cannot submit an empty document".to_string(),
        });
    }
    let c_uri = CString::new(uri).map_err(|_| CupsError {
        message: "Printer URI contains invalid NUL byte".to_string(),
    })?;
    let c_fallback = match fallback_uri {
        Some(f) if !f.is_empty() => Some(CString::new(f).map_err(|_| CupsError {
            message: "Fallback URI contains invalid NUL byte".to_string(),
        })?),
        _ => None,
    };
    let c_job_name = CString::new(job_name).map_err(|_| CupsError {
        message: "Job name contains invalid NUL byte".to_string(),
    })?;
    let c_format = CString::new(document_format).map_err(|_| CupsError {
        message: "Document format contains invalid NUL byte".to_string(),
    })?;
    let c_opts = opts.map(OwnedCPrintOptions::new).transpose()?;
    let c_cfg = OwnedCRasterConfig::new(cfg)?;

    let mut raw = unsafe { std::mem::zeroed::<ImprintPrintResult>() };
    let mut err_buf = vec![0u8; 512];

    let rc = unsafe {
        imprint_submit_document(
            c_uri.as_ptr(),
            c_fallback.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            timeout_ms as c_int,
            c_job_name.as_ptr(),
            c_format.as_ptr(),
            if supports_create_job { 1 } else { 0 },
            c_opts.as_ref().map_or(std::ptr::null(), |o| &o.raw),
            &c_cfg.raw,
            doc_data.as_ptr(),
            doc_data.len(),
            &mut raw,
            err_buf.as_mut_ptr() as *mut c_char,
            err_buf.len(),
        )
    };

    if rc != 0 {
        unsafe { imprint_free_print_result(&mut raw) };
        return Err(c_err_message(&err_buf, "Failed to submit IPP print job"));
    }

    let result = PrintJobResult {
        job_id: raw.job_id as i32,
        bytes_sent: raw.bytes_sent,
        active_uri: unsafe { ptr_to_opt_string(raw.active_uri) }
            .unwrap_or_else(|| cfg.active_uri.clone()),
        document_format: unsafe { ptr_to_opt_string(raw.document_format) }
            .unwrap_or_else(|| document_format.to_string()),
        raster_config: cfg.clone(),
    };

    unsafe { imprint_free_print_result(&mut raw) };
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
pub fn submit_raster_page(
    uri: &str,
    fallback_uri: Option<&str>,
    timeout_ms: i32,
    job_name: &str,
    cfg: &RasterConfig,
    cairo_xrgb_data: &[u8],
    stride: i32,
    width: u32,
    height: u32,
) -> Result<PrintJobResult, CupsError> {
    validate_surface_slice(cairo_xrgb_data, stride, width, height)?;
    let c_uri = CString::new(uri).map_err(|_| CupsError {
        message: "Printer URI contains invalid NUL byte".to_string(),
    })?;
    let c_fallback = match fallback_uri {
        Some(f) if !f.is_empty() => Some(CString::new(f).map_err(|_| CupsError {
            message: "Fallback URI contains invalid NUL byte".to_string(),
        })?),
        _ => None,
    };
    let c_job_name = CString::new(job_name).map_err(|_| CupsError {
        message: "Job name contains invalid NUL byte".to_string(),
    })?;
    let c_cfg = OwnedCRasterConfig::new(cfg)?;

    let mut raw = unsafe { std::mem::zeroed::<ImprintPrintResult>() };
    let mut err_buf = vec![0u8; 512];

    let rc = unsafe {
        imprint_submit_raster_page(
            c_uri.as_ptr(),
            c_fallback.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            timeout_ms as c_int,
            c_job_name.as_ptr(),
            &c_cfg.raw,
            cairo_xrgb_data.as_ptr(),
            stride as c_int,
            width as c_uint,
            height as c_uint,
            &mut raw,
            err_buf.as_mut_ptr() as *mut c_char,
            err_buf.len(),
        )
    };

    if rc != 0 {
        unsafe { imprint_free_print_result(&mut raw) };
        return Err(c_err_message(&err_buf, "Failed to submit IPP print job"));
    }

    let result = PrintJobResult {
        job_id: raw.job_id as i32,
        bytes_sent: raw.bytes_sent,
        active_uri: unsafe { ptr_to_opt_string(raw.active_uri) }
            .unwrap_or_else(|| cfg.active_uri.clone()),
        document_format: unsafe { ptr_to_opt_string(raw.document_format) }
            .unwrap_or_else(|| cfg.document_format.clone()),
        raster_config: cfg.clone(),
    };

    unsafe { imprint_free_print_result(&mut raw) };
    Ok(result)
}

pub fn supports_driverless_raster(details: &PrinterDetails) -> bool {
    let Some(formats) = details.document_formats.as_deref() else {
        return false;
    };
    formats.split(',').any(|fmt| {
        let trimmed = fmt.trim();
        trimmed.eq_ignore_ascii_case("image/pwg-raster")
            || trimmed.eq_ignore_ascii_case("image/urf")
    })
}

fn split_csv_unique(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !out.iter().any(|existing: &String| existing.eq_ignore_ascii_case(item)) {
            out.push(item.to_string());
        }
    }
    out
}

pub fn friendly_media_label(keyword: &str) -> String {
    friendly_media_label_inner(keyword, false)
}

pub fn friendly_media_ui_label(keyword: &str) -> String {
    friendly_media_label_inner(keyword, true)
}

fn friendly_media_label_inner(keyword: &str, translate: bool) -> String {
    let (w_mm100, l_mm100) = resolve_media_dimensions(keyword)
        .or_else(|| parse_media_suffix_mm100(keyword))
        .unwrap_or((0, 0));

    let raw_name = match keyword {
        k if k.starts_with("iso_a4_") => "A4",
        k if k.starts_with("iso_a5_") => "A5",
        k if k.starts_with("iso_a3_") => "A3",
        k if k.starts_with("iso_a6_") => "A6",
        k if k.starts_with("na_letter_") => "US Letter",
        k if k.starts_with("na_legal_") => "US Legal",
        k if k.starts_with("na_ledger_") => "US Ledger",
        k if k.starts_with("na_executive_") => "Executive",
        k if k.starts_with("jis_b5_") => "JIS B5",
        k if k.starts_with("iso_b5_") => "ISO B5",
        k if k.starts_with("iso_c5_") => "Envelope C5",
        k if k.starts_with("iso_dl_") => "Envelope DL",
        k if k.starts_with("na_number-10_") => "Envelope #10",
        k if k.starts_with("oe_photo-l_") => "Photo L",
        k if k.starts_with("oe_photo-4x6_") || k.starts_with("na_index-4x6_") => "4×6 Photo",
        k if k.starts_with("na_5x7_") => "5×7 Photo",
        k if k.starts_with("na_govt-letter_") => "Government Letter",
        _ => keyword,
    };

    let base_name = if translate && raw_name != keyword {
        i18n::tr(raw_name)
    } else {
        raw_name.to_string()
    };

    if w_mm100 > 0 && l_mm100 > 0 {
        let w_mm = (w_mm100 as f64 / 100.0).round() as i32;
        let l_mm = (l_mm100 as f64 / 100.0).round() as i32;
        format!("{base_name} ({w_mm} × {l_mm} mm)")
    } else {
        base_name
    }
}

fn parse_media_suffix_mm100(keyword: &str) -> Option<(i32, i32)> {
    let dims = keyword.rsplit('_').next()?;
    if let Some(body) = dims.strip_suffix("mm") {
        let (w, l) = body.split_once('x')?;
        let wf: f64 = w.parse().ok()?;
        let lf: f64 = l.parse().ok()?;
        return Some(((wf * 100.0).round() as i32, (lf * 100.0).round() as i32));
    }
    if let Some(body) = dims.strip_suffix("in") {
        let (w, l) = body.split_once('x')?;
        let wf: f64 = w.parse().ok()?;
        let lf: f64 = l.parse().ok()?;
        return Some(((wf * 2540.0).round() as i32, (lf * 2540.0).round() as i32));
    }
    None
}

pub fn friendly_option_ui_label(value: &str) -> String {
    let english = friendly_option_label(value);
    i18n::tr(&english)
}

pub fn friendly_option_label(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "auto" => "Auto".to_string(),
        "auto-monochrome" => "Auto Monochrome".to_string(),
        "color" => "Color".to_string(),
        "monochrome" => "Monochrome".to_string(),
        "process-monochrome" => "Process Monochrome".to_string(),
        "one-sided" => "One-Sided".to_string(),
        "two-sided-long-edge" => "Two-Sided (Long Edge)".to_string(),
        "two-sided-short-edge" => "Two-Sided (Short Edge)".to_string(),
        "draft" | "3" => "Draft".to_string(),
        "normal" | "4" => "Normal".to_string(),
        "high" | "5" => "High".to_string(),
        "stationery" => "Plain Paper".to_string(),
        "stationery-coated" => "Coated Paper".to_string(),
        "stationery-heavyweight" => "Heavyweight Paper".to_string(),
        "photographic" => "Photo Paper".to_string(),
        "photographic-glossy" => "Glossy Photo Paper".to_string(),
        "photographic-high-gloss" => "High Gloss Photo Paper".to_string(),
        "photographic-matte" => "Matte Photo Paper".to_string(),
        "photographic-satin" => "Satin Photo Paper".to_string(),
        "photographic-semi-gloss" => "Semi-Gloss Photo Paper".to_string(),
        "envelope" => "Envelope".to_string(),
        "cardstock" => "Cardstock".to_string(),
        "labels" => "Labels".to_string(),
        "transparency" => "Transparency".to_string(),
        other => other
            .split('-')
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

pub fn friendly_media_source_label(value: &str) -> String {
    friendly_media_source_label_inner(value, false)
}

pub fn friendly_media_source_ui_label(value: &str) -> String {
    friendly_media_source_label_inner(value, true)
}

fn friendly_media_source_label_inner(value: &str, translate: bool) -> String {
    let lower = value.trim().to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("tray-")
        && !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
    {
        return if translate {
            i18n::tr_fmt("Tray {n}", &[("n", rest)])
        } else {
            format!("Tray {rest}")
        };
    }
    if let Some(rest) = lower.strip_prefix("roll-")
        && !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
    {
        return if translate {
            i18n::tr_fmt("Roll {n}", &[("n", rest)])
        } else {
            format!("Roll {rest}")
        };
    }

    let known = match lower.as_str() {
        "auto" => Some("Auto"),
        "main" => Some("Main Tray"),
        "alternate" => Some("Alternate Tray"),
        "manual" => Some("Manual Feed"),
        "photo" => Some("Photo Tray"),
        "rear" => Some("Rear Feed"),
        "top" => Some("Top Tray"),
        "middle" => Some("Middle Tray"),
        "bottom" => Some("Bottom Tray"),
        "side" => Some("Side Tray"),
        "left" => Some("Left Tray"),
        "right" => Some("Right Tray"),
        "center" => Some("Center Tray"),
        "by-pass-tray" => Some("Bypass Tray"),
        "large-capacity" => Some("Large Capacity Tray"),
        "main-roll" => Some("Main Roll"),
        "alternate-roll" => Some("Alternate Roll"),
        "disc" => Some("Disc Tray"),
        "hagaki" => Some("Hagaki Tray"),
        "envelope" => Some("Envelope Feeder"),
        _ => None,
    };

    if let Some(label) = known {
        return if translate {
            i18n::tr(label)
        } else {
            label.to_string()
        };
    }

    lower
        .split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl PrinterDetails {
    pub fn supports_pdf_direct(&self) -> bool {
        self.document_formats.as_deref().is_some_and(|formats| {
            formats
                .split(',')
                .any(|f| f.trim().eq_ignore_ascii_case("application/pdf"))
        })
    }

    pub fn supports_pdf_printing(&self) -> bool {
        supports_driverless_raster(self) || self.supports_pdf_direct()
    }

    /// Selects the most appropriate `identify-actions` keyword advertised by the printer.
    pub fn preferred_identify_action(&self) -> Option<String> {
        let actions = split_csv_unique(self.identify_actions.as_deref());
        for preferred in ["flash", "sound", "display", "default"] {
            if let Some(found) = actions.iter().find(|a| a.eq_ignore_ascii_case(preferred)) {
                return Some(found.clone());
            }
        }
        actions.into_iter().next()
    }

    pub fn supported_color_modes(&self) -> Vec<String> {
        let modes = split_csv_unique(self.color_modes.as_deref());
        if modes.is_empty() {
            vec!["color".to_string(), "monochrome".to_string()]
        } else {
            modes
        }
    }

    pub fn supported_sides(&self) -> Vec<String> {
        let sides = split_csv_unique(self.sides_supported.as_deref());
        if sides.is_empty() {
            vec!["one-sided".to_string()]
        } else {
            sides
        }
    }

    pub fn supported_qualities(&self) -> Vec<String> {
        let qualities = split_csv_unique(self.print_qualities.as_deref());
        if qualities.is_empty() {
            vec!["normal".to_string()]
        } else {
            qualities
        }
    }

    pub fn supported_media_types(&self) -> Vec<String> {
        split_csv_unique(self.media_types.as_deref())
    }

    pub fn supported_media_sources(&self) -> Vec<String> {
        split_csv_unique(self.media_sources.as_deref())
    }

    pub fn hardware_margins_mm100(&self) -> PageMarginsMm100 {
        PageMarginsMm100 {
            top: self.margin_top_mm100.unwrap_or(0).max(0),
            bottom: self.margin_bottom_mm100.unwrap_or(0).max(0),
            left: self.margin_left_mm100.unwrap_or(0).max(0),
            right: self.margin_right_mm100.unwrap_or(0).max(0),
        }
    }

    pub fn effective_margins_mm100(&self, borderless: bool) -> PageMarginsMm100 {
        if borderless && self.supports_borderless {
            PageMarginsMm100::ZERO
        } else {
            self.hardware_margins_mm100()
        }
    }

    pub fn supported_dpis(&self) -> Vec<i32> {
        let mut dpis = Vec::new();

        let is_pwg = self
            .document_formats
            .as_deref()
            .is_some_and(|f| f.to_ascii_lowercase().contains("image/pwg-raster"));

        let res_source = if is_pwg {
            self.pwg_resolutions
                .as_deref()
                .or(self.printer_resolutions.as_deref())
        } else {
            None
        };

        if let Some(src) = res_source {
            for token in src.split(',').map(str::trim) {
                if let Some(digits) = token.strip_suffix("dpi") {
                    let first = digits.split('x').next().unwrap_or(digits);
                    if let Ok(val) = first.parse::<i32>() {
                        push_dpi(&mut dpis, val);
                    }
                } else if let Some(digits) = token.strip_suffix("dpcm") {
                    let first = digits.split('x').next().unwrap_or(digits);
                    if let Ok(val) = first.parse::<i32>() {
                        push_dpi(&mut dpis, (val as f64 * 2.54).round() as i32);
                    }
                }
            }
        }

        if dpis.is_empty()
            && let Some(urf) = self.urf_supported.as_deref()
        {
            for token in urf.split(',').map(str::trim) {
                if let Some(rest) = token.strip_prefix("RS") {
                    for part in rest.split('-') {
                        if let Ok(val) = part.parse::<i32>() {
                            push_dpi(&mut dpis, val);
                        }
                    }
                }
            }
        }

        if dpis.is_empty()
            && let Some(src) = self.printer_resolutions.as_deref()
        {
            for token in src.split(',').map(str::trim) {
                if let Some(digits) = token.strip_suffix("dpi") {
                    let first = digits.split('x').next().unwrap_or(digits);
                    if let Ok(val) = first.parse::<i32>() {
                        push_dpi(&mut dpis, val);
                    }
                }
            }
        }

        if dpis.is_empty() {
            dpis.push(300);
        }
        dpis.sort_unstable();
        dpis
    }

    pub fn supported_media(&self) -> Vec<MediaChoice> {
        let ready_list = split_csv_unique(self.media_ready.as_deref());
        let supported_list = split_csv_unique(self.media_supported.as_deref());
        let mut choices = Vec::new();

        for kw in &ready_list {
            push_media_choice(&mut choices, kw, true);
        }
        if let Some(def) = self.media_default.as_deref() {
            push_media_choice(
                &mut choices,
                def,
                ready_list.iter().any(|r| r.eq_ignore_ascii_case(def)),
            );
        }
        for kw in &supported_list {
            push_media_choice(&mut choices, kw, false);
        }

        if choices.is_empty() {
            push_media_choice(&mut choices, "iso_a4_210x297mm", true);
            push_media_choice(&mut choices, "na_letter_8.5x11in", false);
        }
        choices
    }
}

fn push_dpi(dpis: &mut Vec<i32>, dpi: i32) {
    if dpi > 0 && !dpis.contains(&dpi) {
        dpis.push(dpi);
    }
}

fn push_media_choice(choices: &mut Vec<MediaChoice>, kw: &str, is_ready: bool) {
    if kw.starts_with("custom_") {
        return;
    }
    if let Some(existing) = choices
        .iter_mut()
        .find(|c| c.keyword.eq_ignore_ascii_case(kw))
    {
        existing.is_ready |= is_ready;
        return;
    }
    let (w, l) = resolve_media_dimensions(kw)
        .or_else(|| parse_media_suffix_mm100(kw))
        .unwrap_or((0, 0));
    if w > 0 && l > 0 {
        choices.push(MediaChoice {
            keyword: kw.to_string(),
            label: friendly_media_label(kw),
            width_mm100: w,
            length_mm100: l,
            is_ready,
        });
    }
}

pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Normalizes a user-supplied IP address, hostname, or IPP/IPPS URI into a primary URI
/// and an optional fallback URI.
pub fn normalize_manual_uri(input: &str) -> Result<(String, Option<String>, String), CupsError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CupsError {
            message: "Please enter an IP address, hostname, or IPP URI".to_string(),
        });
    }

    if let Some(rest) = trimmed.strip_prefix("ipps://") {
        let host = extract_host(rest);
        let uri = ensure_ipp_path("ipps", rest);
        let fallback = ensure_ipp_path("ipp", rest);
        return Ok((uri, Some(fallback), host));
    }

    if let Some(rest) = trimmed.strip_prefix("ipp://") {
        let host = extract_host(rest);
        let uri = ensure_ipp_path("ipp", rest);
        return Ok((uri, None, host));
    }

    if trimmed.contains("://") {
        return Err(CupsError {
            message: "Unsupported URI scheme. Use ipp://, ipps://, or a bare IP/hostname".to_string(),
        });
    }

    let host = extract_host(trimmed);
    let ipps = ensure_ipp_path("ipps", trimmed);
    let ipp = ensure_ipp_path("ipp", trimmed);
    Ok((ipps, Some(ipp), host))
}

fn extract_host(authority_and_path: &str) -> String {
    let authority = authority_and_path.split('/').next().unwrap_or(authority_and_path);
    if authority.starts_with('[')
        && let Some(end) = authority.find(']')
    {
        return authority[..=end].to_string();
    }
    authority.split(':').next().unwrap_or(authority).to_string()
}

/// Extracts `(host, port, resource)` from an `ipp://`, `ipps://`, or bare host string.
/// Handles IPv4, hostnames, bracketed IPv6 (`ipps://[::1]:8631/ipp/queue`), custom ports,
/// and falls back to port `631` and resource `"/ipp/print"`.
pub fn parse_ipp_uri_parts(uri: &str) -> (String, i32, String) {
    let trimmed = uri.trim();
    let without_scheme = trimmed
        .strip_prefix("ipps://")
        .or_else(|| trimmed.strip_prefix("ipp://"))
        .unwrap_or(trimmed);

    let (authority, resource) = match without_scheme.find('/') {
        Some(idx) => {
            let path = without_scheme[idx..].trim();
            let res = if path.is_empty() { "/ipp/print" } else { path };
            (&without_scheme[..idx], res.to_string())
        }
        None => (without_scheme, "/ipp/print".to_string()),
    };

    let (host, port) = if authority.starts_with('[') {
        if let Some(end) = authority.find(']') {
            let h = authority[..=end].to_string();
            let rest = &authority[end + 1..];
            let p = rest
                .strip_prefix(':')
                .and_then(|s| s.parse::<i32>().ok())
                .filter(|&p| p > 0)
                .unwrap_or(631);
            (h, p)
        } else {
            (authority.to_string(), 631)
        }
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let p = p_str.parse::<i32>().ok().filter(|&p| p > 0).unwrap_or(631);
        (h.to_string(), p)
    } else {
        (authority.to_string(), 631)
    };

    (host, port, resource)
}

fn ensure_ipp_path(scheme: &str, authority_and_path: &str) -> String {
    let (authority, path) = match authority_and_path.find('/') {
        Some(idx) => (&authority_and_path[..idx], &authority_and_path[idx..]),
        None => (authority_and_path, "/ipp/print"),
    };
    let has_port = if authority.starts_with('[') {
        authority.contains("]:")
    } else {
        authority.contains(':')
    };
    if has_port {
        format!("{scheme}://{authority}{path}")
    } else {
        format!("{scheme}://{authority}:631{path}")
    }
}

pub fn best_raster_capability(details: &PrinterDetails) -> String {
    best_raster_capability_inner(details, false)
}

pub fn best_raster_capability_ui(details: &PrinterDetails) -> String {
    best_raster_capability_inner(details, true)
}

fn best_raster_capability_inner(details: &PrinterDetails, translate: bool) -> String {
    let formats = details.document_formats.as_deref().unwrap_or("");
    let has_pdf = formats.contains("application/pdf");
    let has_pwg = formats.contains("image/pwg-raster");
    let has_urf = formats.contains("image/urf");
    let has_jpeg = formats.contains("image/jpeg");

    let t = |s: &str| {
        if translate {
            i18n::tr(s)
        } else {
            s.to_string()
        }
    };

    let mut parts = Vec::new();
    if has_pdf {
        parts.push(t("Direct PDF"));
    }
    if has_pwg {
        let pwg_res = details.pwg_resolutions.as_deref().unwrap_or("unknown dpi");
        let pwg_label = if details.pwg_resolutions.is_none() && translate {
            i18n::tr("unknown dpi")
        } else {
            pwg_res.to_string()
        };
        parts.push(format!("PWG Raster ({pwg_label})"));
    }
    if has_urf {
        parts.push("Apple Raster (URF)".to_string());
    }
    if has_jpeg {
        parts.push(t("Direct JPEG"));
    }

    if parts.is_empty() {
        t("No standard driverless format advertised")
    } else {
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_manual_uri_bare_ip() {
        let (uri, fallback, host) = normalize_manual_uri("192.168.15.161").unwrap();
        assert_eq!(uri, "ipps://192.168.15.161:631/ipp/print");
        assert_eq!(fallback.as_deref(), Some("ipp://192.168.15.161:631/ipp/print"));
        assert_eq!(host, "192.168.15.161");
    }

    #[test]
    fn test_normalize_manual_uri_explicit_ipp() {
        let (uri, fallback, host) = normalize_manual_uri("ipp://printer.local:631/ipp/print").unwrap();
        assert_eq!(uri, "ipp://printer.local:631/ipp/print");
        assert_eq!(fallback, None);
        assert_eq!(host, "printer.local");
    }

    #[test]
    fn test_normalize_manual_uri_rejects_empty_and_http() {
        assert!(normalize_manual_uri("   ").is_err());
        assert!(normalize_manual_uri("http://192.168.15.161").is_err());
    }

    #[test]
    fn test_marker_low_ink_and_color_sanitization() {
        let black = MarkerInfo {
            name: "Black ink".to_string(),
            color: "#000000".to_string(),
            marker_type: "ink".to_string(),
            level: 15,
            low_level: 15,
            high_level: 100,
        };
        assert!(black.is_low());
        assert!((black.fraction() - 0.15).abs() < 1e-6);
        assert_eq!(black.sanitized_hex_color(), "#000000");

        let weird = MarkerInfo {
            name: "Cyan".to_string(),
            color: "not-a-color; bad".to_string(),
            marker_type: "ink".to_string(),
            level: 31,
            low_level: 15,
            high_level: 100,
        };
        assert!(!weird.is_low());
        assert_eq!(weird.sanitized_hex_color(), "#77767b");
    }

    #[test]
    fn test_best_raster_capability_summary() {
        let details = PrinterDetails {
            active_uri: "ipps://192.168.15.161:631/ipp/print".to_string(),
            resolved_ip: "192.168.15.161".to_string(),
            name: Some("EPSON ET-3850 Series".to_string()),
            make_and_model: Some("EPSON ET-3850 Series".to_string()),
            info: None,
            location: None,
            uuid: None,
            firmware: None,
            supply_info_uri: None,
            more_info_uri: None,
            state: PrinterState::Idle,
            state_reasons: None,
            color_mode_default: Some("auto".to_string()),
            document_formats: Some("application/octet-stream, image/pwg-raster, image/urf, image/jpeg".to_string()),
            pwg_resolutions: Some("300dpi, 600dpi".to_string()),
            printer_resolutions: None,
            urf_supported: None,
            color_modes: Some("color, monochrome, auto".to_string()),
            sides_supported: Some("one-sided, two-sided-long-edge".to_string()),
            sides_default: Some("one-sided".to_string()),
            print_qualities: Some("draft, normal, high".to_string()),
            print_quality_default: Some("normal".to_string()),
            media_types: Some("stationery, photographic-glossy".to_string()),
            media_type_default: Some("stationery".to_string()),
            media_sources: Some("main, photo, manual".to_string()),
            media_source_default: Some("main".to_string()),
            media_supported: Some("iso_a4_210x297mm, na_letter_8.5x11in".to_string()),
            media_ready: Some("iso_a4_210x297mm".to_string()),
            media_default: Some("iso_a4_210x297mm".to_string()),
            margin_top_mm100: Some(423),
            margin_bottom_mm100: Some(423),
            margin_left_mm100: Some(423),
            margin_right_mm100: Some(423),
            supports_borderless: true,
            pwg_raster_types: Some("srgb_8, sgray_8".to_string()),
            copies_max: 99,
            supports_create_job: true,
            operations_supported: Some(
                "Print-Job, Validate-Job, Get-Printer-Attributes, Identify-Printer".to_string(),
            ),
            identify_actions: Some("display, flash".to_string()),
            supports_identify_printer: true,
            markers: vec![],
        };
        let summary = best_raster_capability(&details);
        assert!(summary.contains("PWG Raster (300dpi, 600dpi)"));
        assert!(summary.contains("Apple Raster (URF)"));
        assert!(summary.contains("Direct JPEG"));
        assert_eq!(details.supported_dpis(), vec![300, 600]);
        assert_eq!(details.preferred_identify_action().as_deref(), Some("flash"));
        let opts = PrintJobOptions::from_printer_details(&details);
        assert_eq!(opts.color_mode.as_deref(), Some("auto"));
        assert_eq!(opts.media.as_deref(), Some("iso_a4_210x297mm"));
        assert_eq!(opts.resolution_dpi, Some(300));
    }

    #[test]
    fn test_supports_driverless_raster_and_format_bytes() {
        let mut details = PrinterDetails {
            active_uri: "ipps://192.168.15.161:631/ipp/print".to_string(),
            resolved_ip: "192.168.15.161".to_string(),
            name: None,
            make_and_model: None,
            info: None,
            location: None,
            uuid: None,
            firmware: None,
            supply_info_uri: None,
            more_info_uri: None,
            state: PrinterState::Idle,
            state_reasons: None,
            color_mode_default: None,
            document_formats: Some("application/pdf, image/pwg-raster".to_string()),
            pwg_resolutions: None,
            printer_resolutions: None,
            urf_supported: Some("RS300-600, W8, SRGB24".to_string()),
            color_modes: None,
            sides_supported: None,
            sides_default: None,
            print_qualities: None,
            print_quality_default: None,
            media_types: None,
            media_type_default: None,
            media_sources: None,
            media_source_default: None,
            media_supported: None,
            media_ready: None,
            media_default: None,
            margin_top_mm100: None,
            margin_bottom_mm100: None,
            margin_left_mm100: None,
            margin_right_mm100: None,
            supports_borderless: false,
            pwg_raster_types: None,
            copies_max: 99,
            supports_create_job: true,
            operations_supported: None,
            identify_actions: None,
            supports_identify_printer: false,
            markers: Vec::new(),
        };
        assert!(supports_driverless_raster(&details));
        assert!(details.supports_pdf_direct());
        assert_eq!(details.supported_dpis(), vec![300, 600]);

        details.document_formats = Some("image/urf".to_string());
        assert!(supports_driverless_raster(&details));
        assert!(!details.supports_pdf_direct());

        details.document_formats = Some("application/postscript, image/jpeg".to_string());
        assert!(!supports_driverless_raster(&details));

        details.document_formats = None;
        assert!(!supports_driverless_raster(&details));

        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KiB");
        assert_eq!(format_bytes(1024 * 1024 * 3 / 2), "1.50 MiB");
        assert_eq!(friendly_media_label("iso_a4_210x297mm"), "A4 (210 × 297 mm)");
        assert_eq!(friendly_media_label("na_letter_8.5x11in"), "US Letter (216 × 279 mm)");
    }

    #[test]
    fn test_probe_printer_respects_http_read_timeout() {
        let listener =
            std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind silent test port");
        let port = listener.local_addr().expect("local addr").port();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();

        let server = std::thread::spawn(move || {
            if let Ok((_stream, _)) = listener.accept() {
                let _ = stop_rx.recv_timeout(std::time::Duration::from_secs(10));
            }
        });

        let uri = format!("ipp://127.0.0.1:{port}/ipp/print");
        let start = std::time::Instant::now();
        let res = probe_printer(&uri, None, 500);
        let elapsed = start.elapsed();

        let _ = stop_tx.send(());
        let _ = server.join();

        assert!(res.is_err(), "silent peer should fail probe_printer");
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "probe_printer should honor HTTP I/O timeout instead of 60s default (took {elapsed:?})"
        );
    }

    #[test]
    fn test_parse_ipp_uri_parts_variants() {
        assert_eq!(
            parse_ipp_uri_parts("ipps://192.168.1.50/ipp/print"),
            ("192.168.1.50".to_string(), 631, "/ipp/print".to_string())
        );
        assert_eq!(
            parse_ipp_uri_parts("ipp://127.0.0.1:8631/ipp/queue2"),
            ("127.0.0.1".to_string(), 8631, "/ipp/queue2".to_string())
        );
        assert_eq!(
            parse_ipp_uri_parts("ipps://[::1]:9631/ipp/color"),
            ("[::1]".to_string(), 9631, "/ipp/color".to_string())
        );
        assert_eq!(
            parse_ipp_uri_parts("printer.local"),
            ("printer.local".to_string(), 631, "/ipp/print".to_string())
        );
    }

    #[test]
    fn test_duplex_sheet_count_and_local_raster_config() {
        let mut opts = PrintJobOptions {
            copies: 3,
            sides: Some("one-sided".to_string()),
            ..PrintJobOptions::default()
        };
        assert!(!opts.is_duplex());
        assert_eq!(opts.sheet_count(3), 9);

        opts.sides = Some("two-sided-long-edge".to_string());
        assert!(opts.is_duplex());
        assert_eq!(opts.sheet_count(1), 3);
        assert_eq!(opts.sheet_count(2), 3);
        assert_eq!(opts.sheet_count(3), 6);
        assert_eq!(opts.sheet_count(4), 6);

        let details = PrinterDetails {
            active_uri: "ipp://127.0.0.1:18631/ipp/print".to_string(),
            resolved_ip: "127.0.0.1".to_string(),
            name: Some("Local".to_string()),
            make_and_model: Some("Local".to_string()),
            info: None,
            location: None,
            uuid: None,
            firmware: None,
            supply_info_uri: None,
            more_info_uri: None,
            state: PrinterState::Idle,
            state_reasons: None,
            color_mode_default: Some("auto".to_string()),
            document_formats: Some("image/pwg-raster, image/urf".to_string()),
            pwg_resolutions: Some("300dpi, 600dpi".to_string()),
            printer_resolutions: None,
            urf_supported: Some("RS300-600, W8, SRGB24".to_string()),
            color_modes: Some("color, monochrome".to_string()),
            sides_supported: Some("one-sided, two-sided-long-edge".to_string()),
            sides_default: Some("one-sided".to_string()),
            print_qualities: Some("normal".to_string()),
            print_quality_default: Some("normal".to_string()),
            media_types: Some("stationery".to_string()),
            media_type_default: Some("stationery".to_string()),
            media_sources: None,
            media_source_default: None,
            media_supported: Some("iso_a4_210x297mm, na_letter_8.5x11in".to_string()),
            media_ready: Some("iso_a4_210x297mm".to_string()),
            media_default: Some("iso_a4_210x297mm".to_string()),
            margin_top_mm100: None,
            margin_bottom_mm100: None,
            margin_left_mm100: None,
            margin_right_mm100: None,
            supports_borderless: false,
            pwg_raster_types: Some("srgb_8, sgray_8".to_string()),
            copies_max: 99,
            supports_create_job: true,
            operations_supported: None,
            identify_actions: None,
            supports_identify_printer: false,
            markers: Vec::new(),
        };

        let cfg = build_raster_config_from_details(&details, Some(&opts)).unwrap();
        assert_eq!(cfg.document_format, "image/pwg-raster");
        assert_eq!(cfg.raster_type, "srgb_8");
        assert_eq!(cfg.media_name, "iso_a4_210x297mm");
        assert_eq!(cfg.xdpi, 300);
        assert!(cfg.is_color);

        opts.color_mode = Some("monochrome".to_string());
        opts.resolution_dpi = Some(600);
        let mono_cfg = build_raster_config_from_details(&details, Some(&opts)).unwrap();
        assert_eq!(mono_cfg.raster_type, "sgray_8");
        assert_eq!(mono_cfg.xdpi, 600);
        assert!(!mono_cfg.is_color);
    }

    #[test]
    fn test_layout_types_and_imposition_helpers() {
        assert_eq!(PagesPerSheet::default(), PagesPerSheet::One);
        assert_eq!(PagesPerSheet::from_keyword("1").unwrap(), PagesPerSheet::One);
        assert_eq!(PagesPerSheet::from_keyword("1-up").unwrap(), PagesPerSheet::One);
        assert_eq!(PagesPerSheet::from_keyword("2").unwrap(), PagesPerSheet::Two);
        assert_eq!(PagesPerSheet::from_keyword("2-up").unwrap(), PagesPerSheet::Two);
        assert_eq!(PagesPerSheet::from_keyword("4").unwrap(), PagesPerSheet::Four);
        assert_eq!(PagesPerSheet::from_keyword("4-up").unwrap(), PagesPerSheet::Four);
        assert!(PagesPerSheet::from_keyword("8").is_err());

        assert_eq!(PagesPerSheet::One.count(), 1);
        assert_eq!(PagesPerSheet::Two.count(), 2);
        assert_eq!(PagesPerSheet::Four.count(), 4);
        assert_eq!(PagesPerSheet::One.label(), "1 Page per Sheet");
        assert_eq!(PagesPerSheet::Two.label(), "2 Pages per Sheet");
        assert_eq!(PagesPerSheet::Four.label(), "4 Pages per Sheet");

        assert_eq!(PageSubset::default(), PageSubset::All);
        assert_eq!(PageSubset::from_keyword("all").unwrap(), PageSubset::All);
        assert_eq!(PageSubset::from_keyword("odd").unwrap(), PageSubset::Odd);
        assert_eq!(PageSubset::from_keyword("even").unwrap(), PageSubset::Even);
        assert!(PageSubset::from_keyword("prime").is_err());
        assert_eq!(PageSubset::All.label(), "All Pages");
        assert_eq!(PageSubset::Odd.label(), "Odd Pages Only");
        assert_eq!(PageSubset::Even.label(), "Even Pages Only");

        let mut opts = PrintJobOptions::default();
        assert!(!opts.requires_raster_imposition());
        assert_eq!(opts.imposed_side_count(0), 0);
        assert_eq!(opts.imposed_side_count(5), 5);

        opts.pages_per_sheet = PagesPerSheet::Two;
        assert!(opts.requires_raster_imposition());
        assert_eq!(opts.imposed_side_count(1), 1);
        assert_eq!(opts.imposed_side_count(4), 2);
        assert_eq!(opts.imposed_side_count(5), 3);

        opts.pages_per_sheet = PagesPerSheet::Four;
        assert_eq!(opts.imposed_side_count(4), 1);
        assert_eq!(opts.imposed_side_count(5), 2);

        opts.pages_per_sheet = PagesPerSheet::One;
        opts.page_subset = PageSubset::Odd;
        assert!(opts.requires_raster_imposition());

        opts.page_subset = PageSubset::All;
        opts.reverse_order = true;
        assert!(opts.requires_raster_imposition());
    }

    #[test]
    fn test_margins_borderless_clamping_and_media_source_defaults() {
        assert!(PageMarginsMm100::ZERO.is_zero());
        let nonzero = PageMarginsMm100 {
            top: 423,
            bottom: 423,
            left: 340,
            right: 340,
        };
        assert!(!nonzero.is_zero());

        let mut details = PrinterDetails {
            active_uri: "ipp://127.0.0.1:631/ipp/print".to_string(),
            resolved_ip: "127.0.0.1".to_string(),
            name: None,
            make_and_model: None,
            info: None,
            location: None,
            uuid: None,
            firmware: None,
            supply_info_uri: None,
            more_info_uri: None,
            state: PrinterState::Idle,
            state_reasons: None,
            color_mode_default: None,
            document_formats: Some("image/pwg-raster".to_string()),
            pwg_resolutions: None,
            printer_resolutions: None,
            urf_supported: None,
            color_modes: None,
            sides_supported: None,
            sides_default: None,
            print_qualities: None,
            print_quality_default: None,
            media_types: None,
            media_type_default: None,
            media_sources: Some("rear, main, photo, tray-2".to_string()),
            media_source_default: Some("photo".to_string()),
            media_supported: None,
            media_ready: None,
            media_default: None,
            margin_top_mm100: Some(423),
            margin_bottom_mm100: Some(423),
            margin_left_mm100: Some(340),
            margin_right_mm100: None,
            supports_borderless: true,
            pwg_raster_types: None,
            copies_max: 99,
            supports_create_job: true,
            operations_supported: None,
            identify_actions: None,
            supports_identify_printer: false,
            markers: Vec::new(),
        };

        assert_eq!(
            details.supported_media_sources(),
            vec!["rear", "main", "photo", "tray-2"]
        );
        assert_eq!(
            details.hardware_margins_mm100(),
            PageMarginsMm100 {
                top: 423,
                bottom: 423,
                left: 340,
                right: 0,
            }
        );
        assert_eq!(
            details.effective_margins_mm100(true),
            PageMarginsMm100::ZERO
        );
        assert_eq!(
            details.effective_margins_mm100(false),
            details.hardware_margins_mm100()
        );

        details.supports_borderless = false;
        assert_eq!(
            details.effective_margins_mm100(true),
            details.hardware_margins_mm100()
        );

        let opts = PrintJobOptions::from_printer_details(&details);
        assert_eq!(opts.media_source.as_deref(), Some("photo"));
        assert!(!opts.borderless);

        // Fallback order: auto -> main -> first
        details.media_source_default = Some("missing".to_string());
        let opts_main = PrintJobOptions::from_printer_details(&details);
        assert_eq!(opts_main.media_source.as_deref(), Some("main"));

        details.media_sources = Some("rear, auto, main".to_string());
        let opts_auto = PrintJobOptions::from_printer_details(&details);
        assert_eq!(opts_auto.media_source.as_deref(), Some("auto"));

        details.media_sources = Some("rear, photo".to_string());
        let opts_first = PrintJobOptions::from_printer_details(&details);
        assert_eq!(opts_first.media_source.as_deref(), Some("rear"));

        // Verify OwnedCPrintOptions wires media_source and borderless cleanly
        let mut c_opts_in = opts_first;
        c_opts_in.borderless = true;
        let owned = OwnedCPrintOptions::new(&c_opts_in).unwrap();
        assert_eq!(owned.raw.borderless, 1);
        assert!(!owned.raw.media_source.is_null());
        let ms = unsafe { CStr::from_ptr(owned.raw.media_source) }
            .to_str()
            .unwrap();
        assert_eq!(ms, "rear");
    }

    #[test]
    fn test_friendly_media_source_labels() {
        assert_eq!(friendly_media_source_label("auto"), "Auto");
        assert_eq!(friendly_media_source_label("main"), "Main Tray");
        assert_eq!(friendly_media_source_label("alternate"), "Alternate Tray");
        assert_eq!(friendly_media_source_label("manual"), "Manual Feed");
        assert_eq!(friendly_media_source_label("photo"), "Photo Tray");
        assert_eq!(friendly_media_source_label("rear"), "Rear Feed");
        assert_eq!(friendly_media_source_label("top"), "Top Tray");
        assert_eq!(friendly_media_source_label("middle"), "Middle Tray");
        assert_eq!(friendly_media_source_label("bottom"), "Bottom Tray");
        assert_eq!(friendly_media_source_label("side"), "Side Tray");
        assert_eq!(friendly_media_source_label("left"), "Left Tray");
        assert_eq!(friendly_media_source_label("right"), "Right Tray");
        assert_eq!(friendly_media_source_label("center"), "Center Tray");
        assert_eq!(friendly_media_source_label("by-pass-tray"), "Bypass Tray");
        assert_eq!(
            friendly_media_source_label("large-capacity"),
            "Large Capacity Tray"
        );
        assert_eq!(friendly_media_source_label("main-roll"), "Main Roll");
        assert_eq!(
            friendly_media_source_label("alternate-roll"),
            "Alternate Roll"
        );
        assert_eq!(friendly_media_source_label("disc"), "Disc Tray");
        assert_eq!(friendly_media_source_label("hagaki"), "Hagaki Tray");
        assert_eq!(friendly_media_source_label("envelope"), "Envelope Feeder");
        assert_eq!(friendly_media_source_label("tray-1"), "Tray 1");
        assert_eq!(friendly_media_source_label("tray-12"), "Tray 12");
        assert_eq!(friendly_media_source_label("roll-2"), "Roll 2");
        assert_eq!(
            friendly_media_source_label("custom-cassette"),
            "Custom Cassette"
        );
        // Ensure media-type "envelope" still returns "Envelope" (no collision)
        assert_eq!(friendly_option_label("envelope"), "Envelope");
    }
}
