use imprint::{cups, diagnostics, i18n, pdf, test_page, window};

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk4::{gio, glib};
use libadwaita as adw;

const APP_ID: &str = "io.github.marcomsousa.Imprint";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_usage() {
    println!(
        "\
Imprint {APP_VERSION} — Driverless IPP/IPPS Network Printing (libcups {})

Usage:
  imprint [file.pdf]                         Launch the GUI (optionally opening a PDF)
  imprint --discover-cli [--json]            Discover IPP/IPPS printers on the local network
  imprint --probe <ip-or-uri> [--json]       Query IPP capabilities of a printer
  imprint --identify <ip-or-uri> [options]   Send IPP Identify-Printer signal
      --action <action>                      Identify action (e.g. flash, sound, display)
      --message <text>                       Optional message for the printer display
      --dry-run                              Validate arguments without sending a signal
  imprint --test-print <ip-or-uri> [options] Print a diagnostic test page
      --dry-run                              Render & encode without submitting a job
      --save-png <path>                      Save the rendered test page as PNG
  imprint --print-pdf <ip-or-uri> <file.pdf> [options]
      --pages <range>                        Page range (e.g. 1-3,5)
      --copies <n>                           Number of copies
      --color <mode>                         IPP print-color-mode
      --sides <mode>                         one-sided, two-sided-long-edge, two-sided-short-edge
      --media <keyword>                      PWG media keyword (e.g. iso_a4_210x297mm)
      --media-type <type>                    IPP media-type keyword
      --media-source <source>                IPP media-source tray keyword
      --borderless                           Print borderless when supported
      --nup <1|2|4>                          Pages per sheet (1, 2, or 4)
      --page-set <all|odd|even>              Print all, odd, or even pages
      --reverse                              Print sheets in reverse order
      --quality <draft|normal|high>          Print quality
      --dpi <n>                              Raster resolution in DPI
      --orientation <auto|portrait|landscape>
      --scaling <fit|none|fill>              Page scaling mode
      --password <pw>                        Unlock password-protected PDF
      --dry-run                              Render & encode without submitting a job
      --save-preview-png <path>              Save first page preview as PNG
  imprint --diagnostics <ip-or-uri>          Print redacted printer diagnostics report
  imprint -h, --help                         Show this help text and exit
  imprint -V, --version                      Show version information and exit",
        cups::cups_version()
    );
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_opt_str(s: Option<&str>) -> String {
    match s {
        Some(v) => json_escape(v),
        None => "null".to_string(),
    }
}

fn json_csv_array(csv: Option<&str>) -> String {
    let items: Vec<String> = csv
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(json_escape)
        .collect();
    format!("[{}]", items.join(", "))
}

fn format_discovered_json(printers: &[cups::DiscoveredPrinter]) -> String {
    let mut items = Vec::with_capacity(printers.len());
    for p in printers {
        items.push(format!(
            concat!(
                "  {{\n",
                "    \"name\": {},\n",
                "    \"uri\": {},\n",
                "    \"fallback_uri\": {},\n",
                "    \"host\": {},\n",
                "    \"port\": {},\n",
                "    \"resource\": {},\n",
                "    \"make_model\": {},\n",
                "    \"uuid\": {},\n",
                "    \"location\": {},\n",
                "    \"is_ipps\": {},\n",
                "    \"supports_color\": {},\n",
                "    \"supports_duplex\": {},\n",
                "    \"source\": {}\n",
                "  }}"
            ),
            json_escape(&p.name),
            json_escape(&p.uri),
            json_opt_str(p.fallback_uri.as_deref()),
            json_escape(&p.host),
            p.port,
            json_escape(&p.resource),
            json_opt_str(p.make_and_model.as_deref()),
            json_opt_str(p.uuid.as_deref()),
            json_opt_str(p.location.as_deref()),
            p.is_ipps,
            p.supports_color,
            p.supports_duplex,
            json_escape(if p.is_manual { "manual" } else { "mdns" }),
        ));
    }
    if items.is_empty() {
        "[]\n".to_string()
    } else {
        format!("[\n{}\n]\n", items.join(",\n"))
    }
}

fn format_details_json(d: &cups::PrinterDetails) -> String {
    let markers_json: Vec<String> = d
        .markers
        .iter()
        .map(|m| {
            format!(
                "{{\"name\": {}, \"type\": {}, \"color\": {}, \"level\": {}, \"low_level\": {}, \"high_level\": {}, \"is_low\": {}}}",
                json_escape(&m.name),
                json_escape(&m.marker_type),
                json_escape(&m.color),
                m.level,
                m.low_level,
                m.high_level,
                m.is_low()
            )
        })
        .collect();

    let margins_json = if d.margin_top_mm100.is_some()
        || d.margin_bottom_mm100.is_some()
        || d.margin_left_mm100.is_some()
        || d.margin_right_mm100.is_some()
    {
        let opt_i32 = |v: Option<i32>| v.map_or_else(|| "null".to_string(), |n| n.to_string());
        format!(
            "{{\"top\": {}, \"bottom\": {}, \"left\": {}, \"right\": {}}}",
            opt_i32(d.margin_top_mm100),
            opt_i32(d.margin_bottom_mm100),
            opt_i32(d.margin_left_mm100),
            opt_i32(d.margin_right_mm100),
        )
    } else {
        "null".to_string()
    };

    format!(
        concat!(
            "{{\n",
            "  \"name\": {},\n",
            "  \"active_uri\": {},\n",
            "  \"resolved_ip\": {},\n",
            "  \"make_model\": {},\n",
            "  \"location\": {},\n",
            "  \"state\": {},\n",
            "  \"state_reasons\": {},\n",
            "  \"uuid\": {},\n",
            "  \"firmware\": {},\n",
            "  \"formats\": {},\n",
            "  \"resolutions\": {},\n",
            "  \"color_modes\": {},\n",
            "  \"color_mode_default\": {},\n",
            "  \"sides\": {},\n",
            "  \"sides_default\": {},\n",
            "  \"media\": {},\n",
            "  \"media_ready\": {},\n",
            "  \"media_default\": {},\n",
            "  \"media_sources\": {},\n",
            "  \"media_source_default\": {},\n",
            "  \"supports_borderless\": {},\n",
            "  \"margins_mm100\": {},\n",
            "  \"copies_max\": {},\n",
            "  \"supports_create_job\": {},\n",
            "  \"supports_identify_printer\": {},\n",
            "  \"markers\": [{}]\n",
            "}}\n"
        ),
        json_opt_str(d.name.as_deref()),
        json_escape(&d.active_uri),
        json_escape(&d.resolved_ip),
        json_opt_str(d.make_and_model.as_deref()),
        json_opt_str(d.location.as_deref()),
        json_escape(d.state.label()),
        json_opt_str(d.state_reasons.as_deref()),
        json_opt_str(d.uuid.as_deref()),
        json_opt_str(d.firmware.as_deref()),
        json_csv_array(d.document_formats.as_deref()),
        json_csv_array(
            d.pwg_resolutions
                .as_deref()
                .or(d.printer_resolutions.as_deref())
        ),
        json_csv_array(d.color_modes.as_deref()),
        json_opt_str(d.color_mode_default.as_deref()),
        json_csv_array(d.sides_supported.as_deref()),
        json_opt_str(d.sides_default.as_deref()),
        json_csv_array(d.media_supported.as_deref()),
        json_csv_array(d.media_ready.as_deref()),
        json_opt_str(d.media_default.as_deref()),
        json_csv_array(d.media_sources.as_deref()),
        json_opt_str(d.media_source_default.as_deref()),
        d.supports_borderless,
        margins_json,
        d.copies_max,
        d.supports_create_job,
        d.supports_identify_printer,
        markers_json.join(", "),
    )
}

fn run_cli_discover(probe_target: Option<&str>, json_output: bool) -> std::process::ExitCode {
    if !json_output {
        println!("Imprint CLI (libcups {})", cups::cups_version());
    }

    if let Some(target) = probe_target {
        match cups::normalize_manual_uri(target) {
            Ok((uri, fallback, _host)) => {
                if !json_output {
                    println!("Probing {uri}...");
                }
                match cups::probe_printer(&uri, fallback.as_deref(), 5000) {
                    Ok(details) => {
                        if json_output {
                            print!("{}", format_details_json(&details));
                            return std::process::ExitCode::SUCCESS;
                        }
                        print_printer_details(&details);
                        match cups::build_raster_config_from_details(&details, None) {
                            Ok(cfg) => {
                                println!(
                                    "    Test Print  : {} · {} · {}x{} dpi · {} ({}x{} px)",
                                    cfg.document_format,
                                    cfg.raster_type,
                                    cfg.xdpi,
                                    cfg.ydpi,
                                    cfg.media_name,
                                    cfg.pixel_width,
                                    cfg.pixel_height
                                );
                            }
                            Err(e) => {
                                println!("    Test Print  : Unsupported ({e})");
                            }
                        }
                        return std::process::ExitCode::SUCCESS;
                    }
                    Err(e) => {
                        eprintln!("Error probing {target}: {e}");
                        return std::process::ExitCode::FAILURE;
                    }
                }
            }
            Err(e) => {
                eprintln!("Invalid target '{target}': {e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }

    if !json_output {
        println!("Scanning local network for IPP/IPPS printers...");
    }
    let printers = match cups::discover_printers(5000) {
        Ok(list) => list,
        Err(e) => {
            eprintln!("Discovery failed: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    if json_output {
        print!("{}", format_discovered_json(&printers));
        return std::process::ExitCode::SUCCESS;
    }

    if printers.is_empty() {
        println!("No IPP/IPPS printers discovered.");
        return std::process::ExitCode::SUCCESS;
    }

    println!("Discovered {} printer(s):\n", printers.len());
    for (idx, printer) in printers.iter().enumerate() {
        println!(
            "[{}] {} ({})",
            idx + 1,
            printer.name,
            if printer.is_ipps { "IPPS" } else { "IPP" }
        );
        println!("    Primary URI : {}", printer.uri);
        if let Some(fb) = &printer.fallback_uri {
            println!("    Fallback URI: {fb}");
        }
        if let Some(model) = &printer.make_and_model {
            println!("    DNS-SD Model: {model}");
        }
        if let Some(uuid) = &printer.uuid {
            println!("    UUID        : {uuid}");
        }

        match cups::probe_printer(&printer.uri, printer.fallback_uri.as_deref(), 5000) {
            Ok(details) => print_printer_details(&details),
            Err(e) => println!("    Probe Error : {e}"),
        }
        println!();
    }

    std::process::ExitCode::SUCCESS
}

fn print_printer_details(details: &cups::PrinterDetails) {
    if let Some(model) = &details.make_and_model {
        println!("    IPP Model   : {model}");
    }
    println!(
        "    State       : {} ({})",
        details.state.label(),
        details.state_reasons.as_deref().unwrap_or("none")
    );
    println!("    Active URI  : {}", details.active_uri);
    println!("    Resolved IP : {}", details.resolved_ip);
    if let Some(fw) = &details.firmware {
        println!("    Firmware    : {fw}");
    }
    println!("    Print Path  : {}", cups::best_raster_capability(details));
    if let Some(formats) = &details.document_formats {
        println!("    Formats     : {formats}");
    }
    if let Some(pwg) = &details.pwg_resolutions {
        println!("    PWG Res     : {pwg}");
    }
    if let Some(colors) = &details.color_modes {
        println!(
            "    Color Modes : {} (default: {})",
            colors,
            details.color_mode_default.as_deref().unwrap_or("n/a")
        );
    }
    if let Some(sides) = &details.sides_supported {
        println!("    Duplex      : {sides}");
    }
    if let Some(sources) = &details.media_sources {
        println!(
            "    Paper Trays : {} (default: {})",
            sources,
            details.media_source_default.as_deref().unwrap_or("n/a")
        );
    }
    if details.supports_borderless {
        println!("    Borderless  : Supported");
    }
    if details.margin_top_mm100.is_some()
        || details.margin_bottom_mm100.is_some()
        || details.margin_left_mm100.is_some()
        || details.margin_right_mm100.is_some()
    {
        let fmt_m = |m: Option<i32>| m.map_or_else(|| "n/a".to_string(), |v| v.to_string());
        println!(
            "    Margins     : top={}, bottom={}, left={}, right={} (1/100 mm)",
            fmt_m(details.margin_top_mm100),
            fmt_m(details.margin_bottom_mm100),
            fmt_m(details.margin_left_mm100),
            fmt_m(details.margin_right_mm100)
        );
    }
    if !details.markers.is_empty() {
        println!("    Markers     :");
        for m in &details.markers {
            let low_tag = if m.is_low() { " [LOW]" } else { "" };
            println!(
                "      - {} ({}, {}): {}%{}",
                m.name, m.marker_type, m.color, m.level, low_tag
            );
        }
    }
}

fn run_cli_test_print(
    target: Option<&str>,
    dry_run: bool,
    save_png: Option<&std::path::Path>,
) -> std::process::ExitCode {
    let dry_run = dry_run || test_page::is_env_dry_run();
    println!("Imprint CLI (libcups {})", cups::cups_version());
    let Some(target) = target else {
        eprintln!("Usage: imprint --test-print <ip-or-uri> [--dry-run] [--save-png <path>]");
        return std::process::ExitCode::FAILURE;
    };

    let (uri, fallback, host) = match cups::normalize_manual_uri(target) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Invalid target '{target}': {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    println!(
        "Preparing test print for {uri}{}...",
        if dry_run { " (dry-run)" } else { "" }
    );

    let details = cups::probe_printer(&uri, fallback.as_deref(), 5000).ok();
    let label = details
        .as_ref()
        .and_then(|d| d.make_and_model.clone().or_else(|| d.name.clone()))
        .unwrap_or(host);

    match test_page::print_test_page(
        &uri,
        fallback.as_deref(),
        details.as_ref(),
        &label,
        dry_run,
        save_png,
    ) {
        Ok(res) => {
            println!("    Active URI  : {}", res.active_uri);
            println!(
                "    Raster      : {} · {} · {}x{} dpi · {} ({}x{} px)",
                res.document_format,
                res.raster_config.raster_type,
                res.raster_config.xdpi,
                res.raster_config.ydpi,
                res.raster_config.media_name,
                res.raster_config.pixel_width,
                res.raster_config.pixel_height
            );
            println!(
                "    Payload     : {} ({} bytes)",
                cups::format_bytes(res.bytes_sent),
                res.bytes_sent
            );
            if let Some(path) = save_png {
                println!("    Saved PNG   : {}", path.display());
            }
            if dry_run {
                println!("    Result      : Dry-run OK (no job submitted)");
            } else {
                println!("    Result      : Submitted job #{}", res.job_id);
            }
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Test print failed: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
        .filter(|s| !s.starts_with('-'))
}

fn arg_value_raw<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn run_cli_print_pdf(args: &[String], pos: usize) -> std::process::ExitCode {
    println!("Imprint CLI (libcups {})", cups::cups_version());
    let target = args.get(pos + 1).map(String::as_str).filter(|s| !s.starts_with('-'));
    let file_arg = args.get(pos + 2).map(String::as_str).filter(|s| !s.starts_with('-'));
    let (Some(target), Some(file_arg)) = (target, file_arg) else {
        eprintln!(
            "Usage: imprint --print-pdf <ip-or-uri> <file.pdf> [--pages <range>] [--copies <n>] \
             [--color <mode>] [--sides <mode>] [--media <keyword>] [--media-type <type>] \
             [--media-source <source>] [--borderless] [--nup <1|2|4>] [--page-set <all|odd|even>] \
             [--reverse] [--quality <draft|normal|high>] [--dpi <n>] \
             [--orientation <auto|portrait|landscape>] [--scaling <fit|none|fill>] \
             [--password <pw>] [--dry-run] [--save-preview-png <path>]"
        );
        return std::process::ExitCode::FAILURE;
    };

    let (uri, fallback, host) = match cups::normalize_manual_uri(target) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Invalid target '{target}': {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    let details = cups::probe_printer(&uri, fallback.as_deref(), 5000).ok();
    let mut opts = details
        .as_ref()
        .map(cups::PrintJobOptions::from_printer_details)
        .unwrap_or_default();

    if let Some(pages) = arg_value(args, "--pages") {
        opts.page_range = pages.to_string();
    }
    if let Some(copies_str) = arg_value(args, "--copies") {
        match copies_str.parse::<i32>() {
            Ok(n) if n >= 1 => opts.copies = n,
            _ => {
                eprintln!("Invalid --copies value '{copies_str}'");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    if let Some(color) = arg_value(args, "--color") {
        opts.color_mode = Some(color.to_string());
    }
    if let Some(sides) = arg_value(args, "--sides") {
        opts.sides = Some(sides.to_string());
    }
    if let Some(media) = arg_value(args, "--media") {
        opts.media = Some(media.to_string());
    }
    if let Some(media_type) = arg_value(args, "--media-type") {
        opts.media_type = Some(media_type.to_string());
    }
    if let Some(media_source) = arg_value(args, "--media-source") {
        opts.media_source = Some(media_source.to_string());
    }
    if args.iter().any(|a| a == "--borderless") {
        opts.borderless = true;
    }
    if let Some(nup) = arg_value(args, "--nup") {
        match cups::PagesPerSheet::from_keyword(nup) {
            Ok(p) => opts.pages_per_sheet = p,
            Err(e) => {
                eprintln!("{e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    if let Some(page_set) = arg_value(args, "--page-set") {
        match cups::PageSubset::from_keyword(page_set) {
            Ok(s) => opts.page_subset = s,
            Err(e) => {
                eprintln!("{e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    if args.iter().any(|a| a == "--reverse") {
        opts.reverse_order = true;
    }
    if let Some(quality) = arg_value(args, "--quality") {
        opts.print_quality = Some(quality.to_string());
    }
    if let Some(dpi_str) = arg_value(args, "--dpi") {
        match dpi_str.parse::<i32>() {
            Ok(d) if d > 0 => opts.resolution_dpi = Some(d),
            _ => {
                eprintln!("Invalid --dpi value '{dpi_str}'");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    if let Some(orient) = arg_value(args, "--orientation") {
        match cups::PageOrientation::from_keyword(orient) {
            Ok(o) => opts.orientation = o,
            Err(e) => {
                eprintln!("{e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    if let Some(scaling) = arg_value(args, "--scaling") {
        match cups::PageScaling::from_keyword(scaling) {
            Ok(s) => opts.scaling = s,
            Err(e) => {
                eprintln!("{e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }

    let dry_run = args.iter().any(|a| a == "--dry-run") || test_page::is_env_dry_run();
    let save_png = arg_value(args, "--save-preview-png").map(std::path::Path::new);
    let password = arg_value_raw(args, "--password")
        .map(str::to_string)
        .or_else(|| {
            std::env::var("IMPRINT_PDF_PASSWORD")
                .ok()
                .filter(|s| !s.is_empty())
        });
    let pdf_path = std::path::Path::new(file_arg);

    let label = details
        .as_ref()
        .and_then(|d| d.make_and_model.clone().or_else(|| d.name.clone()))
        .unwrap_or(host);
    println!(
        "Preparing PDF print for {label} ({uri}){}...",
        if dry_run { " (dry-run)" } else { "" }
    );

    match pdf::print_pdf(
        &uri,
        fallback.as_deref(),
        details.as_ref(),
        pdf_path,
        password.as_deref(),
        &opts,
        dry_run,
        save_png,
        |step, total| {
            println!("    Rendering   : page {step} of {total}");
        },
    ) {
        Ok(summary) => {
            println!("    Active URI  : {}", summary.result.active_uri);
            println!(
                "    Format      : {} · {}x{} dpi · {}",
                summary.result.document_format,
                summary.result.raster_config.xdpi,
                summary.result.raster_config.ydpi,
                summary.result.raster_config.media_name
            );
            println!(
                "    Pages/Sheets: {} selected page(s), {} total sheet(s)",
                summary.pages_printed, summary.total_sheets
            );
            println!(
                "    Payload     : {} ({} bytes)",
                cups::format_bytes(summary.result.bytes_sent),
                summary.result.bytes_sent
            );
            if let Some(png) = save_png {
                println!("    Saved PNG   : {}", png.display());
            }
            if dry_run {
                println!("    Result      : Dry-run OK (no job submitted)");
            } else {
                println!("    Result      : Submitted job #{}", summary.result.job_id);
            }
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("PDF print failed: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run_cli_identify(args: &[String], pos: usize) -> std::process::ExitCode {
    let target = args
        .get(pos + 1)
        .map(String::as_str)
        .filter(|s| !s.starts_with('-'));
    let Some(target) = target else {
        eprintln!(
            "Usage: imprint --identify <ip-or-uri> [--action <action>] [--message <text>] [--dry-run]"
        );
        return std::process::ExitCode::FAILURE;
    };

    let (uri, fallback, _host) = match cups::normalize_manual_uri(target) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Invalid target '{target}': {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    let action = arg_value(args, "--action");
    let message = arg_value_raw(args, "--message");
    let dry_run = args.iter().any(|a| a == "--dry-run") || test_page::is_env_dry_run();

    if dry_run {
        println!(
            "Identify dry-run OK for {uri} (action: {}, message: {}, not sent)",
            action.unwrap_or("default"),
            message.unwrap_or("none")
        );
        return std::process::ExitCode::SUCCESS;
    }

    match cups::identify_printer(&uri, fallback.as_deref(), 5000, action, message) {
        Ok(()) => {
            println!("Identify signal sent to {uri}.");
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Identify-Printer failed: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run_cli_diagnostics(target: Option<&str>) -> std::process::ExitCode {
    let Some(target) = target else {
        eprintln!("Usage: imprint --diagnostics <ip-or-uri>");
        return std::process::ExitCode::FAILURE;
    };

    let (uri, fallback, host) = match cups::normalize_manual_uri(target) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Invalid target '{target}': {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    let details = match cups::probe_printer(&uri, fallback.as_deref(), 5000) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error probing {target}: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    let is_ipps = details.active_uri.starts_with("ipps://");
    let (parsed_host, parsed_port, parsed_resource) =
        cups::parse_ipp_uri_parts(&details.active_uri);
    let resolved_host = if parsed_host.is_empty() {
        host.clone()
    } else {
        parsed_host
    };

    let discovered = cups::DiscoveredPrinter {
        name: details
            .make_and_model
            .clone()
            .or_else(|| details.name.clone())
            .unwrap_or_else(|| resolved_host.clone()),
        uri: details.active_uri.clone(),
        fallback_uri: fallback,
        host: resolved_host,
        port: parsed_port,
        resource: parsed_resource,
        make_and_model: details.make_and_model.clone(),
        uuid: details.uuid.clone(),
        location: details.location.clone(),
        admin_url: details.supply_info_uri.clone(),
        pdl: details.document_formats.clone(),
        supports_color: details
            .color_modes
            .as_deref()
            .is_some_and(|c| c.contains("color")),
        supports_duplex: details
            .sides_supported
            .as_deref()
            .is_some_and(|s| s.contains("two-sided")),
        is_ipps,
        is_manual: true,
    };

    print!(
        "{}",
        diagnostics::format_redacted_report(&discovered, Some(&details))
    );
    std::process::ExitCode::SUCCESS
}

fn ensure_window(
    app: &adw::Application,
    slot: &Rc<RefCell<Option<Rc<window::ImprintWindow>>>>,
) -> Rc<window::ImprintWindow> {
    if let Some(existing) = slot.borrow().as_ref() {
        existing.window.present();
        return Rc::clone(existing);
    }

    let imprint_win = window::ImprintWindow::new(app);
    window::register_app_actions(app, &imprint_win);

    *slot.borrow_mut() = Some(Rc::clone(&imprint_win));
    imprint_win.window.present();
    imprint_win
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return glib::ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("imprint {APP_VERSION}");
        return glib::ExitCode::SUCCESS;
    }
    let json_output = args.iter().any(|a| a == "--json");
    if args.iter().any(|a| a == "--discover-cli") {
        let code = run_cli_discover(None, json_output);
        return if code == std::process::ExitCode::SUCCESS {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }
    if let Some(pos) = args.iter().position(|a| a == "--probe") {
        let target = args.get(pos + 1).map(String::as_str);
        let code = run_cli_discover(target, json_output);
        return if code == std::process::ExitCode::SUCCESS {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }
    if let Some(pos) = args.iter().position(|a| a == "--identify") {
        let code = run_cli_identify(&args, pos);
        return if code == std::process::ExitCode::SUCCESS {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }
    if let Some(pos) = args.iter().position(|a| a == "--test-print") {
        let target = args
            .get(pos + 1)
            .map(String::as_str)
            .filter(|s| !s.starts_with('-'));
        let dry_run = args.iter().any(|a| a == "--dry-run");
        let save_png = arg_value(&args, "--save-png").map(std::path::Path::new);
        let code = run_cli_test_print(target, dry_run, save_png);
        return if code == std::process::ExitCode::SUCCESS {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }
    if let Some(pos) = args.iter().position(|a| a == "--print-pdf") {
        let code = run_cli_print_pdf(&args, pos);
        return if code == std::process::ExitCode::SUCCESS {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }
    if let Some(pos) = args.iter().position(|a| a == "--diagnostics") {
        let target = args
            .get(pos + 1)
            .map(String::as_str)
            .filter(|s| !s.starts_with('-'));
        let code = run_cli_diagnostics(target);
        return if code == std::process::ExitCode::SUCCESS {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }

    i18n::init();

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_startup(|_| {
        window::install_css();
    });

    let win_slot: Rc<RefCell<Option<Rc<window::ImprintWindow>>>> = Rc::new(RefCell::new(None));

    let slot_activate = Rc::clone(&win_slot);
    app.connect_activate(move |app| {
        let _ = ensure_window(app, &slot_activate);
    });

    let slot_open = Rc::clone(&win_slot);
    app.connect_open(move |app, files, _| {
        let imprint_win = ensure_window(app, &slot_open);
        if let Some(path) = files.iter().find_map(gio::File::path) {
            imprint_win.open_pdf_file(path);
        }
    });

    app.run()
}
