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
    print_qualities: *mut c_char,
    media_types: *mut c_char,
    markers: *mut ImprintMarker,
    num_markers: usize,
}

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
    fn imprint_free_printer_details(details: *mut ImprintPrinterDetails);
    fn imprint_query_raster_config(
        uri: *const c_char,
        fallback_uri: *const c_char,
        timeout_ms: c_int,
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
    pub print_qualities: Option<String>,
    pub media_types: Option<String>,
    pub markers: Vec<MarkerInfo>,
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
                port: item.port as i32,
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
    printers.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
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
                level: m.level as i32,
                low_level: m.low_level as i32,
                high_level: m.high_level as i32,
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
        print_qualities: unsafe { ptr_to_opt_string(raw.print_qualities) },
        media_types: unsafe { ptr_to_opt_string(raw.media_types) },
        markers,
    };

    unsafe { imprint_free_printer_details(&mut raw) };
    Ok(details)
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

pub fn query_raster_config(
    uri: &str,
    fallback_uri: Option<&str>,
    timeout_ms: i32,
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

    let mut raw = unsafe { std::mem::zeroed::<ImprintRasterConfig>() };
    let mut err_buf = vec![0u8; 512];

    let rc = unsafe {
        imprint_query_raster_config(
            c_uri.as_ptr(),
            c_fallback.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            timeout_ms as c_int,
            &mut raw,
            err_buf.as_mut_ptr() as *mut c_char,
            err_buf.len(),
        )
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
    let formats = details.document_formats.as_deref().unwrap_or("");
    let has_pdf = formats.contains("application/pdf");
    let has_pwg = formats.contains("image/pwg-raster");
    let has_urf = formats.contains("image/urf");
    let has_jpeg = formats.contains("image/jpeg");

    let mut parts = Vec::new();
    if has_pdf {
        parts.push("Direct PDF".to_string());
    }
    if has_pwg {
        let pwg_res = details.pwg_resolutions.as_deref().unwrap_or("unknown dpi");
        parts.push(format!("PWG Raster ({pwg_res})"));
    }
    if has_urf {
        parts.push("Apple Raster (URF)".to_string());
    }
    if has_jpeg {
        parts.push("Direct JPEG".to_string());
    }

    if parts.is_empty() {
        "No standard driverless format advertised".to_string()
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
            sides_supported: None,
            print_qualities: None,
            media_types: None,
            markers: vec![],
        };
        let summary = best_raster_capability(&details);
        assert!(summary.contains("PWG Raster (300dpi, 600dpi)"));
        assert!(summary.contains("Apple Raster (URF)"));
        assert!(summary.contains("Direct JPEG"));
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
            urf_supported: None,
            color_modes: None,
            sides_supported: None,
            print_qualities: None,
            media_types: None,
            markers: vec![],
        };
        assert!(supports_driverless_raster(&details));

        details.document_formats = Some("image/urf".to_string());
        assert!(supports_driverless_raster(&details));

        details.document_formats = Some("application/postscript, image/jpeg".to_string());
        assert!(!supports_driverless_raster(&details));

        details.document_formats = None;
        assert!(!supports_driverless_raster(&details));

        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KiB");
        assert_eq!(format_bytes(1024 * 1024 * 3 / 2), "1.50 MiB");
    }
}
