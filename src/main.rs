mod cups;
mod test_page;
mod window;

use adw::prelude::*;
use gtk4::{gio, glib};
use libadwaita as adw;

const APP_ID: &str = "io.github.marcomsousa.Imprint";

fn run_cli_discover(probe_target: Option<&str>) -> std::process::ExitCode {
    println!("Imprint CLI (libcups {})", cups::cups_version());

    if let Some(target) = probe_target {
        match cups::normalize_manual_uri(target) {
            Ok((uri, fallback, _host)) => {
                println!("Probing {uri}...");
                match cups::probe_printer(&uri, fallback.as_deref(), 5000) {
                    Ok(details) => {
                        print_printer_details(&details);
                        match cups::query_raster_config(&details.active_uri, fallback.as_deref(), 5000) {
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

    println!("Scanning local network for IPP/IPPS printers...");
    let printers = match cups::discover_printers(5000) {
        Ok(list) => list,
        Err(e) => {
            eprintln!("Discovery failed: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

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

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--discover-cli") {
        let code = run_cli_discover(None);
        return if code == std::process::ExitCode::SUCCESS {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }
    if let Some(pos) = args.iter().position(|a| a == "--probe") {
        let target = args.get(pos + 1).map(String::as_str);
        let code = run_cli_discover(target);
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
        let save_png = args
            .iter()
            .position(|a| a == "--save-png")
            .and_then(|i| args.get(i + 1))
            .map(std::path::Path::new);
        let code = run_cli_test_print(target, dry_run, save_png);
        return if code == std::process::ExitCode::SUCCESS {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
    }

    let app = adw::Application::builder().application_id(APP_ID).build();

    app.connect_startup(|_| {
        window::install_css();
    });

    app.connect_activate(|app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }

        let imprint_win = window::ImprintWindow::new(app);
        let win_ref = imprint_win.window.clone();

        let about_action = gio::SimpleAction::new("about", None);
        about_action.connect_activate(move |_, _| {
            window::show_about_dialog(&win_ref);
        });
        app.add_action(&about_action);

        let win_for_accels = imprint_win.clone();
        let refresh_action = gio::SimpleAction::new("refresh", None);
        refresh_action.connect_activate(move |_, _| {
            win_for_accels.start_discovery();
        });
        app.add_action(&refresh_action);
        app.set_accels_for_action("app.refresh", &["<Primary>r", "F5"]);

        imprint_win.window.present();
    });

    app.run()
}
