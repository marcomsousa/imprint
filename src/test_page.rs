use std::path::Path;

use gtk4::{cairo, gdk, gdk::prelude::*, glib};

use crate::cups::{self, CupsError, PrintJobResult, PrinterDetails, RasterConfig};

pub struct RenderedPage {
    pub data: Vec<u8>,
    pub stride: i32,
    pub width: u32,
    pub height: u32,
}

impl RenderedPage {
    pub fn to_texture(&self) -> gdk::MemoryTexture {
        #[cfg(target_endian = "little")]
        let format = gdk::MemoryFormat::B8g8r8x8;
        #[cfg(target_endian = "big")]
        let format = gdk::MemoryFormat::X8r8g8b8;

        let bytes = glib::Bytes::from(&self.data);
        gdk::MemoryTexture::new(
            self.width as i32,
            self.height as i32,
            format,
            &bytes,
            self.stride as usize,
        )
    }

    pub fn save_png(&self, path: &Path) -> Result<(), CupsError> {
        let texture = self.to_texture();
        texture.save_to_png(path).map_err(|e| CupsError {
            message: format!("Failed saving test page PNG to {}: {e}", path.display()),
        })
    }
}

fn cairo_err(action: &str, err: impl std::fmt::Display) -> CupsError {
    CupsError {
        message: format!("{action}: {err}"),
    }
}

fn draw_crosshair(cr: &cairo::Context, x: f64, y: f64, arm: f64) {
    cr.move_to(x - arm, y);
    cr.line_to(x + arm, y);
    cr.move_to(x, y - arm);
    cr.line_to(x, y + arm);
    cr.new_sub_path();
    cr.arc(x, y, arm * 0.45, 0.0, std::f64::consts::TAU);
}

fn draw_wrapped_text(
    cr: &cairo::Context,
    x: f64,
    mut y: f64,
    max_width: f64,
    line_height: f64,
    text: &str,
) -> Result<f64, CupsError> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Ok(y + line_height);
    }

    let mut line = String::new();
    for word in words {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        let ext = cr
            .text_extents(&candidate)
            .map_err(|e| cairo_err("Failed measuring text extents", e))?;
        if !line.is_empty() && ext.width() > max_width {
            cr.move_to(x, y);
            cr.show_text(&line)
                .map_err(|e| cairo_err("Failed rendering text", e))?;
            y += line_height;
            line = word.to_string();
        } else {
            line = candidate;
        }
    }

    if !line.is_empty() {
        cr.move_to(x, y);
        cr.show_text(&line)
            .map_err(|e| cairo_err("Failed rendering text", e))?;
        y += line_height;
    }

    Ok(y)
}

fn draw_diag_row(
    cr: &cairo::Context,
    label_x: f64,
    val_x: f64,
    y: f64,
    val_width: f64,
    label: &str,
    value: &str,
) -> Result<f64, CupsError> {
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(9.0);
    cr.set_source_rgb(0.25, 0.27, 0.30);
    cr.move_to(label_x, y);
    cr.show_text(label)
        .map_err(|e| cairo_err("Failed rendering diagnostic label", e))?;

    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    cr.set_source_rgb(0.08, 0.09, 0.11);
    draw_wrapped_text(cr, val_x, y, val_width, 12.0, value)
}

pub fn render_test_page(
    cfg: &RasterConfig,
    details: Option<&PrinterDetails>,
    printer_label: &str,
) -> Result<RenderedPage, CupsError> {
    let w = i32::try_from(cfg.pixel_width).map_err(|_| CupsError {
        message: "Raster pixel width exceeds i32 range".to_string(),
    })?;
    let h = i32::try_from(cfg.pixel_height).map_err(|_| CupsError {
        message: "Raster pixel height exceeds i32 range".to_string(),
    })?;

    let surface = cairo::ImageSurface::create(cairo::Format::Rgb24, w, h)
        .map_err(|e| cairo_err("Failed creating Cairo image surface", e))?;
    let stride = surface.stride();

    {
        let cr = cairo::Context::new(&surface)
            .map_err(|e| cairo_err("Failed creating Cairo context", e))?;

        cr.scale(cfg.xdpi as f64 / 72.0, cfg.ydpi as f64 / 72.0);

        let page_w = cfg.media_width_mm100 as f64 * 72.0 / 2540.0;
        let page_h = cfg.media_length_mm100 as f64 * 72.0 / 2540.0;
        let margin = 34.0;
        let content_x = margin + 16.0;
        let content_w = (page_w - 2.0 * content_x).max(200.0);

        // 1. Pure white background
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(0.0, 0.0, page_w, page_h);
        cr.fill().map_err(|e| cairo_err("Failed filling background", e))?;

        // Light gray outer margin border + corner alignment crosshairs
        cr.set_source_rgb(0.75, 0.77, 0.80);
        cr.set_line_width(0.75);
        cr.rectangle(margin, margin, page_w - 2.0 * margin, page_h - 2.0 * margin);
        cr.stroke().map_err(|e| cairo_err("Failed drawing border", e))?;

        cr.set_source_rgb(0.35, 0.37, 0.40);
        cr.set_line_width(0.6);
        let ch_arm = 7.0;
        draw_crosshair(&cr, margin, margin, ch_arm);
        draw_crosshair(&cr, page_w - margin, margin, ch_arm);
        draw_crosshair(&cr, margin, page_h - margin, ch_arm);
        draw_crosshair(&cr, page_w - margin, page_h - margin, ch_arm);
        cr.stroke().map_err(|e| cairo_err("Failed drawing crosshairs", e))?;

        // 2. Header + Adwaita blue divider (#3584e4)
        let mut y = margin + 32.0;
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(18.0);
        cr.set_source_rgb(0.08, 0.10, 0.14);
        cr.move_to(content_x, y);
        cr.show_text("Imprint — Driverless IPP Test Page")
            .map_err(|e| cairo_err("Failed rendering header", e))?;

        y += 16.0;
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(9.5);
        cr.set_source_rgb(0.36, 0.39, 0.44);
        let subtitle = format!(
            "Direct IPP/IPPS printing via libcups {} (no PPD)",
            cups::cups_version()
        );
        cr.move_to(content_x, y);
        cr.show_text(&subtitle)
            .map_err(|e| cairo_err("Failed rendering subtitle", e))?;

        y += 10.0;
        cr.set_source_rgb(0.208, 0.518, 0.894); // #3584e4
        cr.set_line_width(1.75);
        cr.move_to(content_x, y);
        cr.line_to(content_x + content_w, y);
        cr.stroke().map_err(|e| cairo_err("Failed drawing header divider", e))?;

        // 3. Printer & Job Diagnostics table
        y += 22.0;
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(11.0);
        cr.set_source_rgb(0.12, 0.15, 0.20);
        cr.move_to(content_x, y);
        cr.show_text("Printer & Job Diagnostics")
            .map_err(|e| cairo_err("Failed rendering diagnostics title", e))?;
        y += 16.0;

        let label_x = content_x;
        let val_x = content_x + 128.0;
        let val_w = (content_w - 128.0).max(120.0);

        let model_name = details
            .and_then(|d| d.make_and_model.as_deref().or(d.name.as_deref()))
            .unwrap_or(printer_label);
        y = draw_diag_row(&cr, label_x, val_x, y, val_w, "Printer", model_name)?;
        y = draw_diag_row(&cr, label_x, val_x, y, val_w, "Active IPP URI", &cfg.active_uri)?;

        if let Some(ip) = details.map(|d| d.resolved_ip.as_str()).filter(|s| !s.is_empty()) {
            y = draw_diag_row(&cr, label_x, val_x, y, val_w, "Resolved IP", ip)?;
        }
        if let Some(fw) = details.and_then(|d| d.firmware.as_deref()) {
            y = draw_diag_row(&cr, label_x, val_x, y, val_w, "Firmware", fw)?;
        }

        y = draw_diag_row(
            &cr,
            label_x,
            val_x,
            y,
            val_w,
            "Negotiated Format",
            &cfg.document_format,
        )?;
        let raster_info = format!(
            "{} · {}×{} dpi ({}×{} px)",
            cfg.raster_type, cfg.xdpi, cfg.ydpi, cfg.pixel_width, cfg.pixel_height
        );
        y = draw_diag_row(
            &cr,
            label_x,
            val_x,
            y,
            val_w,
            "Raster Mode",
            &raster_info,
        )?;

        let media_info = format!(
            "{} ({:.1}×{:.1} mm)",
            cfg.media_name,
            cfg.media_width_mm100 as f64 / 100.0,
            cfg.media_length_mm100 as f64 / 100.0
        );
        y = draw_diag_row(&cr, label_x, val_x, y, val_w, "Media", &media_info)?;

        if let Some(formats) = details.and_then(|d| d.document_formats.as_deref()) {
            y = draw_diag_row(
                &cr,
                label_x,
                val_x,
                y,
                val_w,
                "Supported Formats",
                formats,
            )?;
        }
        if let Some(res) = details.and_then(|d| {
            d.pwg_resolutions
                .as_deref()
                .or(d.printer_resolutions.as_deref())
        }) {
            y = draw_diag_row(
                &cr,
                label_x,
                val_x,
                y,
                val_w,
                "Supported Resolutions",
                res,
            )?;
        }

        // 4. Color & Grayscale Calibration Strips
        y += 14.0;
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(11.0);
        cr.set_source_rgb(0.12, 0.15, 0.20);
        cr.move_to(content_x, y);
        cr.show_text("Color & Grayscale Calibration")
            .map_err(|e| cairo_err("Failed rendering calibration title", e))?;
        y += 10.0;

        if cfg.is_color {
            let swatches: [(&str, (f64, f64, f64)); 7] = [
                ("Cyan", (0.0, 1.0, 1.0)),
                ("Magenta", (1.0, 0.0, 1.0)),
                ("Yellow", (1.0, 1.0, 0.0)),
                ("Key", (0.0, 0.0, 0.0)),
                ("Red", (1.0, 0.0, 0.0)),
                ("Green", (0.0, 0.85, 0.0)),
                ("Blue", (0.0, 0.2, 1.0)),
            ];
            let gap = 6.0;
            let sw_w = (content_w - gap * (swatches.len() as f64 - 1.0)) / swatches.len() as f64;
            let sw_h = 20.0;

            for (idx, (name, (r, g, b))) in swatches.iter().enumerate() {
                let sx = content_x + idx as f64 * (sw_w + gap);
                cr.set_source_rgb(*r, *g, *b);
                cr.rectangle(sx, y, sw_w, sw_h);
                cr.fill_preserve()
                    .map_err(|e| cairo_err("Failed filling color swatch", e))?;
                cr.set_source_rgb(0.65, 0.67, 0.70);
                cr.set_line_width(0.5);
                cr.stroke()
                    .map_err(|e| cairo_err("Failed stroking color swatch", e))?;

                cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                cr.set_font_size(7.5);
                cr.set_source_rgb(0.25, 0.27, 0.30);
                cr.move_to(sx, y + sw_h + 9.0);
                cr.show_text(name)
                    .map_err(|e| cairo_err("Failed labeling color swatch", e))?;
            }
            y += sw_h + 18.0;
        }

        // 10-step grayscale ramp (0% - 100% ink density)
        let steps = 10;
        let step_w = content_w / steps as f64;
        let ramp_h = 18.0;
        for i in 0..steps {
            let shade = 1.0 - (i as f64 / (steps - 1) as f64);
            let sx = content_x + i as f64 * step_w;
            cr.set_source_rgb(shade, shade, shade);
            cr.rectangle(sx, y, step_w, ramp_h);
            cr.fill_preserve()
                .map_err(|e| cairo_err("Failed filling gray step", e))?;
            cr.set_source_rgb(0.65, 0.67, 0.70);
            cr.set_line_width(0.4);
            cr.stroke()
                .map_err(|e| cairo_err("Failed stroking gray step", e))?;

            let pct = format!("{}%", i * 100 / (steps - 1));
            cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
            cr.set_font_size(7.0);
            cr.set_source_rgb(0.25, 0.27, 0.30);
            cr.move_to(sx + 2.0, y + ramp_h + 9.0);
            cr.show_text(&pct)
                .map_err(|e| cairo_err("Failed labeling gray step", e))?;
        }
        y += ramp_h + 30.0;

        // 5. Fine-line / Nozzle & Typography Check
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(11.0);
        cr.set_source_rgb(0.12, 0.15, 0.20);
        cr.move_to(content_x, y);
        cr.show_text("Line Weight & Typography Check")
            .map_err(|e| cairo_err("Failed rendering line check title", e))?;
        y += 12.0;

        let weights = [0.25, 0.5, 1.0, 2.0];
        let half_w = (content_w - 18.0) * 0.45;
        let line_start_y = y;
        for (i, lw) in weights.iter().enumerate() {
            let ly = line_start_y + i as f64 * 14.0;
            cr.set_source_rgb(0.1, 0.1, 0.1);
            cr.set_line_width(*lw);
            cr.move_to(content_x, ly);
            cr.line_to(content_x + half_w - 42.0, ly);
            cr.stroke()
                .map_err(|e| cairo_err("Failed drawing calibration line", e))?;

            cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
            cr.set_font_size(7.5);
            cr.set_source_rgb(0.30, 0.32, 0.35);
            cr.move_to(content_x + half_w - 36.0, ly + 2.5);
            cr.show_text(&format!("{lw:.2} pt"))
                .map_err(|e| cairo_err("Failed labeling calibration line", e))?;
        }

        let typo_x = content_x + half_w + 18.0;
        let mut ty = line_start_y + 4.0;
        for size in [6.0, 8.0, 10.0, 12.0, 16.0] {
            cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
            cr.set_font_size(size);
            cr.set_source_rgb(0.08, 0.09, 0.11);
            cr.move_to(typo_x, ty);
            cr.show_text(&format!("{size:.0}pt The quick brown fox"))
                .map_err(|e| cairo_err("Failed rendering font sample", e))?;
            ty += size + 4.5;
        }

        y = (line_start_y + weights.len() as f64 * 14.0).max(ty) + 12.0;

        // 6. Ink / Toner Levels (if reported)
        if let Some(markers) = details.map(|d| d.markers.as_slice()).filter(|m| !m.is_empty()) {
            cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
            cr.set_font_size(11.0);
            cr.set_source_rgb(0.12, 0.15, 0.20);
            cr.move_to(content_x, y);
            cr.show_text("Reported Supply Levels")
                .map_err(|e| cairo_err("Failed rendering supplies title", e))?;
            y += 14.0;

            let mut mx = content_x;
            for marker in markers {
                let level_str = if marker.level >= 0 {
                    format!("{} ({}%)", marker.name, marker.level)
                } else {
                    format!("{} (n/a)", marker.name)
                };
                cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                cr.set_font_size(8.5);
                let ext = cr
                    .text_extents(&level_str)
                    .map_err(|e| cairo_err("Failed measuring marker text", e))?;
                let item_w = 14.0 + ext.width() + 14.0;
                if mx + item_w > content_x + content_w {
                    mx = content_x;
                    y += 15.0;
                }

                let rgba = gdk::RGBA::parse(marker.sanitized_hex_color())
                    .unwrap_or_else(|_| gdk::RGBA::new(0.47, 0.46, 0.48, 1.0));
                cr.set_source_rgb(rgba.red() as f64, rgba.green() as f64, rgba.blue() as f64);
                cr.new_sub_path();
                cr.arc(mx + 4.5, y - 3.0, 4.5, 0.0, std::f64::consts::TAU);
                cr.fill_preserve()
                    .map_err(|e| cairo_err("Failed filling marker dot", e))?;
                cr.set_source_rgb(0.45, 0.47, 0.50);
                cr.set_line_width(0.5);
                cr.stroke()
                    .map_err(|e| cairo_err("Failed stroking marker dot", e))?;

                cr.set_source_rgb(0.12, 0.14, 0.18);
                cr.move_to(mx + 13.0, y);
                cr.show_text(&level_str)
                    .map_err(|e| cairo_err("Failed rendering marker text", e))?;
                mx += item_w;
            }
        }

        // 7. Footer: 100 mm physical scale ruler + attribution
        let footer_y = page_h - margin - 26.0;
        let ruler_pts = 100.0 * 72.0 / 25.4;
        cr.set_source_rgb(0.15, 0.17, 0.20);
        cr.set_line_width(0.8);
        cr.move_to(content_x, footer_y);
        cr.line_to(content_x + ruler_pts, footer_y);
        for mm in (0..=100).step_by(5) {
            let tx = content_x + (mm as f64) * 72.0 / 25.4;
            let tick_h = if mm % 10 == 0 { 7.0 } else { 4.0 };
            cr.move_to(tx, footer_y - tick_h);
            cr.line_to(tx, footer_y);
        }
        cr.stroke()
            .map_err(|e| cairo_err("Failed drawing scale ruler", e))?;

        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(7.5);
        cr.set_source_rgb(0.32, 0.35, 0.40);
        cr.move_to(content_x, footer_y + 10.0);
        cr.show_text("100 mm physical scale check")
            .map_err(|e| cairo_err("Failed rendering ruler label", e))?;

        let footer_note = "Generated by Imprint (io.github.marcomsousa.Imprint)";
        let note_ext = cr
            .text_extents(footer_note)
            .map_err(|e| cairo_err("Failed measuring footer text", e))?;
        cr.move_to(content_x + content_w - note_ext.width(), footer_y + 10.0);
        cr.show_text(footer_note)
            .map_err(|e| cairo_err("Failed rendering footer text", e))?;
    }

    surface.flush();
    let data = surface
        .take_data()
        .map_err(|e| cairo_err("Failed extracting rendered image buffer", e))?
        .to_vec();

    Ok(RenderedPage {
        data,
        stride,
        width: cfg.pixel_width,
        height: cfg.pixel_height,
    })
}

pub fn is_env_dry_run() -> bool {
    std::env::var("IMPRINT_DRY_RUN")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

pub fn print_test_page(
    uri: &str,
    fallback_uri: Option<&str>,
    details: Option<&PrinterDetails>,
    printer_label: &str,
    dry_run: bool,
    save_png: Option<&Path>,
) -> Result<PrintJobResult, CupsError> {
    let effective_dry_run = dry_run || is_env_dry_run();
    let cfg = match details {
        Some(d) => cups::build_raster_config_from_details(d, None)?,
        None => cups::query_raster_config(uri, fallback_uri, 10_000)?,
    };
    let page = render_test_page(&cfg, details, printer_label)?;
    if let Some(path) = save_png {
        page.save_png(path)?;
    }

    if effective_dry_run {
        let encoded = cups::encode_raster_page(
            &cfg,
            &page.data,
            page.stride,
            page.width,
            page.height,
        )?;
        let expected_magic: &[u8] = if cfg.document_format == "image/urf" {
            b"UNIRAST\0"
        } else {
            b"RaS2"
        };
        if !encoded.starts_with(expected_magic) {
            return Err(CupsError {
                message: format!(
                    "Encoded {} payload is missing expected magic header",
                    cfg.document_format
                ),
            });
        }
        return Ok(PrintJobResult {
            job_id: 0,
            bytes_sent: encoded.len(),
            active_uri: cfg.active_uri.clone(),
            document_format: cfg.document_format.clone(),
            raster_config: cfg,
        });
    }

    cups::submit_raster_page(
        uri,
        fallback_uri,
        30_000,
        "Imprint Test Page",
        &cfg,
        &page.data,
        page.stride,
        page.width,
        page.height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cups::{MarkerInfo, PrinterState};

    fn sample_details() -> PrinterDetails {
        PrinterDetails {
            active_uri: "ipp://127.0.0.1:18631/ipp/print".to_string(),
            resolved_ip: "127.0.0.1".to_string(),
            name: Some("Mock Printer".to_string()),
            make_and_model: Some("Imprint Mock Color".to_string()),
            info: None,
            location: Some("Lab".to_string()),
            uuid: None,
            firmware: Some("1.0.0".to_string()),
            supply_info_uri: None,
            more_info_uri: None,
            state: PrinterState::Idle,
            state_reasons: Some("none".to_string()),
            color_mode_default: Some("auto".to_string()),
            document_formats: Some("image/pwg-raster, image/urf".to_string()),
            pwg_resolutions: Some("300dpi, 600dpi".to_string()),
            printer_resolutions: Some("300dpi, 600dpi".to_string()),
            urf_supported: None,
            color_modes: Some("color, monochrome".to_string()),
            sides_supported: Some("one-sided".to_string()),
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
            markers: vec![
                MarkerInfo {
                    name: "Black".to_string(),
                    color: "#000000".to_string(),
                    marker_type: "ink".to_string(),
                    level: 12,
                    low_level: 15,
                    high_level: 100,
                },
                MarkerInfo {
                    name: "Cyan".to_string(),
                    color: "#00FFFF".to_string(),
                    marker_type: "ink".to_string(),
                    level: 80,
                    low_level: 15,
                    high_level: 100,
                },
                MarkerInfo {
                    name: "Magenta".to_string(),
                    color: "#FF00FF".to_string(),
                    marker_type: "ink".to_string(),
                    level: 64,
                    low_level: 15,
                    high_level: 100,
                },
                MarkerInfo {
                    name: "Yellow".to_string(),
                    color: "#FFFF00".to_string(),
                    marker_type: "ink".to_string(),
                    level: 50,
                    low_level: 15,
                    high_level: 100,
                },
            ],
        }
    }

    #[test]
    fn test_render_and_encode_pwg_raster_a4_color() {
        let cfg = RasterConfig {
            active_uri: "ipp://127.0.0.1:18631/ipp/print".to_string(),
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

        let details = sample_details();
        let page = render_test_page(&cfg, Some(&details), "Mock Color").unwrap();
        assert_eq!(page.width, 2480);
        assert_eq!(page.height, 3507);
        assert!(
            page.data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] != 0xff || px[1] != 0xff || px[2] != 0xff)
        );

        let encoded =
            cups::encode_raster_page(&cfg, &page.data, page.stride, page.width, page.height)
                .unwrap();
        assert!(encoded.starts_with(b"RaS2"));
        assert!(encoded.len() > 10_000);
    }

    #[test]
    fn test_render_and_encode_urf_letter_grayscale() {
        let cfg = RasterConfig {
            active_uri: "ipp://127.0.0.1:18632/ipp/print".to_string(),
            document_format: "image/urf".to_string(),
            raster_type: "sgray_8".to_string(),
            media_name: "na_letter_8.5x11in".to_string(),
            media_width_mm100: 21590,
            media_length_mm100: 27940,
            xdpi: 300,
            ydpi: 300,
            pixel_width: 2550,
            pixel_height: 3300,
            is_color: false,
            supports_create_job: true,
        };

        let page = render_test_page(&cfg, None, "Mock Mono").unwrap();
        let encoded =
            cups::encode_raster_page(&cfg, &page.data, page.stride, page.width, page.height)
                .unwrap();
        assert!(encoded.starts_with(b"UNIRAST\0"));
        assert_eq!(&encoded[8..12], &[0, 0, 0, 1]);
        assert!(encoded.len() > 5_000);
    }

    #[test]
    fn test_save_png_produces_valid_png_signature() {
        let cfg = RasterConfig {
            active_uri: "ipp://127.0.0.1:18631/ipp/print".to_string(),
            document_format: "image/pwg-raster".to_string(),
            raster_type: "srgb_8".to_string(),
            media_name: "iso_a4_210x297mm".to_string(),
            media_width_mm100: 21000,
            media_length_mm100: 29700,
            xdpi: 72,
            ydpi: 72,
            pixel_width: 595,
            pixel_height: 841,
            is_color: true,
            supports_create_job: true,
        };

        let page = render_test_page(&cfg, None, "PNG Test").unwrap();
        let path = std::env::temp_dir().join(format!("imprint-test-{}.png", std::process::id()));
        page.save_png(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
