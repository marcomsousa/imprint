use std::fmt::Write as _;

use crate::cups::{self, DiscoveredPrinter, PrinterDetails};

/// Builds a sanitized default filename for exporting diagnostics to GitHub issues/PRs.
/// Uses only the printer make/model (never hostname, IP, UUID, or user-configured printer name).
pub fn suggested_filename(
    discovered: &DiscoveredPrinter,
    details: Option<&PrinterDetails>,
) -> String {
    let model = details
        .and_then(|d| d.make_and_model.as_deref())
        .or(discovered.make_and_model.as_deref())
        .unwrap_or("printer");

    let mut slug = String::with_capacity(model.len());
    let mut prev_dash = false;
    for ch in model.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "printer" } else { slug };
    format!("imprint-diagnostics-{slug}.txt")
}

/// Formats a GitHub-ready diagnostic report with sensitive local network and identity fields redacted.
pub fn format_redacted_report(
    discovered: &DiscoveredPrinter,
    details: Option<&PrinterDetails>,
) -> String {
    let mut out = String::with_capacity(2048);

    let _ = writeln!(out, "# Imprint Printer Diagnostics (Redacted)");
    let _ = writeln!(
        out,
        "# Sensitive local details (IPs, hostnames, UUIDs, custom names/locations) are redacted."
    );
    let _ = writeln!(out);

    let _ = writeln!(out, "## Environment");
    let _ = writeln!(out, "imprint_version: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(out, "libcups_version: {}", cups::cups_version());
    let _ = writeln!(out);

    let scheme = if discovered.is_ipps
        || details
            .as_ref()
            .is_some_and(|d| d.active_uri.starts_with("ipps://"))
    {
        "ipps"
    } else {
        "ipp"
    };
    let resource = if discovered.resource.is_empty() {
        "/ipp/print"
    } else {
        discovered.resource.as_str()
    };
    let is_mdns = discovered.host.trim_end_matches('.').ends_with(".local");
    let ip_family = details
        .as_ref()
        .map(|d| classify_ip_family(&d.resolved_ip))
        .unwrap_or("unknown");

    let _ = writeln!(out, "## Connection (Redacted)");
    let _ = writeln!(out, "scheme: {scheme}");
    let _ = writeln!(out, "port: {}", discovered.port);
    let _ = writeln!(out, "resource_path: {resource}");
    let _ = writeln!(
        out,
        "redacted_uri: {scheme}://<REDACTED_HOST>:{}{}",
        discovered.port, resource
    );
    let _ = writeln!(
        out,
        "connection_source: {}",
        if discovered.is_manual {
            "manual"
        } else {
            "dns-sd"
        }
    );
    let _ = writeln!(out, "mdns_local: {is_mdns}");
    let _ = writeln!(out, "ip_family: {ip_family}");
    let _ = writeln!(
        out,
        "resolved_ip: {}",
        details
            .as_ref()
            .map(|d| redact_ip_label(&d.resolved_ip))
            .unwrap_or("<REDACTED>")
    );

    if let Some(d) = details {
        let model = d
            .make_and_model
            .as_deref()
            .or(discovered.make_and_model.as_deref())
            .unwrap_or("unknown");

        let _ = writeln!(out);
        let _ = writeln!(out, "## Device Identity");
        let _ = writeln!(out, "make_and_model: {model}");
        let _ = writeln!(
            out,
            "firmware: {}",
            d.firmware.as_deref().unwrap_or("unknown")
        );
        let _ = writeln!(
            out,
            "uuid: {}",
            if d.uuid.is_some() || discovered.uuid.is_some() {
                "present (<REDACTED_UUID>)"
            } else {
                "none"
            }
        );
        let _ = writeln!(
            out,
            "location: {}",
            if d.location.is_some() || discovered.location.is_some() {
                "present (<REDACTED>)"
            } else {
                "none"
            }
        );
        if let Some(web) = d
            .supply_info_uri
            .as_deref()
            .or(discovered.admin_url.as_deref())
            .or(d.more_info_uri.as_deref())
        {
            let _ = writeln!(out, "web_interface: {}", redact_url(web));
        }

        let _ = writeln!(out);
        let _ = writeln!(out, "## Live Status");
        let _ = writeln!(out, "printer_state: {}", d.state.label());
        let _ = writeln!(
            out,
            "printer_state_reasons: {}",
            d.state_reasons.as_deref().unwrap_or("none")
        );

        let _ = writeln!(out);
        let _ = writeln!(out, "## IPP Capabilities");
        let _ = writeln!(out, "direct_print_path: {}", cups::best_raster_capability(d));
        write_opt_field(&mut out, "document_formats", d.document_formats.as_deref());
        write_opt_field(&mut out, "pwg_resolutions", d.pwg_resolutions.as_deref());
        write_opt_field(&mut out, "printer_resolutions", d.printer_resolutions.as_deref());
        write_opt_field(&mut out, "urf_supported", d.urf_supported.as_deref());
        write_opt_field(&mut out, "pwg_raster_types", d.pwg_raster_types.as_deref());
        write_opt_field(&mut out, "color_modes", d.color_modes.as_deref());
        write_opt_field(&mut out, "color_mode_default", d.color_mode_default.as_deref());
        write_opt_field(&mut out, "sides_supported", d.sides_supported.as_deref());
        write_opt_field(&mut out, "sides_default", d.sides_default.as_deref());
        write_opt_field(&mut out, "print_qualities", d.print_qualities.as_deref());
        write_opt_field(
            &mut out,
            "print_quality_default",
            d.print_quality_default.as_deref(),
        );
        write_opt_field(&mut out, "media_types", d.media_types.as_deref());
        write_opt_field(&mut out, "media_type_default", d.media_type_default.as_deref());
        write_opt_field(&mut out, "media_sources", d.media_sources.as_deref());
        write_opt_field(
            &mut out,
            "media_source_default",
            d.media_source_default.as_deref(),
        );
        write_opt_field(&mut out, "media_default", d.media_default.as_deref());
        write_opt_field(&mut out, "media_ready", d.media_ready.as_deref());
        write_opt_field(&mut out, "media_supported", d.media_supported.as_deref());
        let _ = writeln!(out, "supports_borderless: {}", d.supports_borderless);
        if d.margin_top_mm100.is_some()
            || d.margin_bottom_mm100.is_some()
            || d.margin_left_mm100.is_some()
            || d.margin_right_mm100.is_some()
        {
            let fmt_m = |m: Option<i32>| m.map_or_else(|| "unknown".to_string(), |v| v.to_string());
            let _ = writeln!(
                out,
                "margins_mm100: top={}, bottom={}, left={}, right={}",
                fmt_m(d.margin_top_mm100),
                fmt_m(d.margin_bottom_mm100),
                fmt_m(d.margin_left_mm100),
                fmt_m(d.margin_right_mm100),
            );
        }
        let _ = writeln!(out, "copies_max: {}", d.copies_max);
        let _ = writeln!(out, "supports_create_job: {}", d.supports_create_job);
        let _ = writeln!(
            out,
            "supports_identify_printer: {}",
            d.supports_identify_printer
        );
        write_opt_field(&mut out, "identify_actions", d.identify_actions.as_deref());
        write_opt_field(
            &mut out,
            "operations_supported",
            d.operations_supported.as_deref(),
        );

        let _ = writeln!(out);
        let _ = writeln!(out, "## Markers ({})", d.markers.len());
        if d.markers.is_empty() {
            let _ = writeln!(out, "none");
        } else {
            for m in &d.markers {
                let level = if m.level >= 0 {
                    format!("{}%", m.level)
                } else {
                    "unknown".to_string()
                };
                let _ = writeln!(
                    out,
                    "- {} ({}, {}): {} [low={}, high={}]",
                    m.name,
                    m.marker_type,
                    m.sanitized_hex_color(),
                    level,
                    m.low_level,
                    m.high_level
                );
            }
        }
    } else {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Probe Status");
        let _ = writeln!(
            out,
            "details: unavailable (printer was not probed or probe failed)"
        );
        if let Some(model) = discovered.make_and_model.as_deref() {
            let _ = writeln!(out, "dnssd_make_and_model: {model}");
        }
        write_opt_field(&mut out, "dnssd_pdl", discovered.pdl.as_deref());
        let _ = writeln!(out, "dnssd_supports_color: {}", discovered.supports_color);
        let _ = writeln!(out, "dnssd_supports_duplex: {}", discovered.supports_duplex);
    }

    scrub_sensitive_tokens(out, discovered, details)
}

fn write_opt_field(out: &mut String, key: &str, value: Option<&str>) {
    if let Some(v) = value
        && !v.trim().is_empty()
    {
        let _ = writeln!(out, "{key}: {v}");
    }
}

fn classify_ip_family(ip: &str) -> &'static str {
    let trimmed = ip.trim();
    if trimmed.is_empty() {
        "unknown"
    } else if trimmed.contains(':') {
        "IPv6"
    } else if is_ipv4_literal(trimmed) {
        "IPv4"
    } else {
        "unknown"
    }
}

fn redact_ip_label(ip: &str) -> &'static str {
    match classify_ip_family(ip) {
        "IPv4" => "<REDACTED_IPV4>",
        "IPv6" => "<REDACTED_IPV6>",
        _ => "<REDACTED_IP>",
    }
}

fn redact_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return "<REDACTED_URL>".to_string();
    };
    if !scheme
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return "<REDACTED_URL>".to_string();
    }
    match rest.find('/') {
        Some(idx) => format!("{scheme}://<REDACTED_HOST>{}", &rest[idx..]),
        None => format!("{scheme}://<REDACTED_HOST>"),
    }
}

fn is_ipv4_literal(s: &str) -> bool {
    let mut parts = s.split('.');
    let mut count = 0;
    for part in &mut parts {
        count += 1;
        if count > 4 || part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return false;
        }
        if part.parse::<u8>().is_err() {
            return false;
        }
    }
    count == 4
}

fn push_if_sensitive<'a>(tokens: &mut Vec<&'a str>, model: Option<&str>, val: &'a str) {
    let t = val.trim();
    if t.len() >= 3 && model.is_none_or(|m| !m.eq_ignore_ascii_case(t)) {
        tokens.push(t);
    }
}

fn scrub_sensitive_tokens(
    mut text: String,
    discovered: &DiscoveredPrinter,
    details: Option<&PrinterDetails>,
) -> String {
    let mut tokens: Vec<&str> = Vec::new();
    let model = details
        .and_then(|d| d.make_and_model.as_deref())
        .or(discovered.make_and_model.as_deref());

    push_if_sensitive(&mut tokens, model, &discovered.host);
    push_if_sensitive(&mut tokens, model, discovered.host.trim_end_matches('.'));
    push_if_sensitive(&mut tokens, model, &discovered.uri);
    push_if_sensitive(&mut tokens, model, &discovered.name);
    if let Some(u) = discovered.uuid.as_deref() {
        push_if_sensitive(&mut tokens, model, u);
    }
    if let Some(loc) = discovered.location.as_deref() {
        push_if_sensitive(&mut tokens, model, loc);
    }
    if let Some(d) = details {
        push_if_sensitive(&mut tokens, model, &d.active_uri);
        push_if_sensitive(&mut tokens, model, &d.resolved_ip);
        if let Some(name) = d.name.as_deref() {
            push_if_sensitive(&mut tokens, model, name);
        }
        if let Some(info) = d.info.as_deref() {
            push_if_sensitive(&mut tokens, model, info);
        }
        if let Some(uuid) = d.uuid.as_deref() {
            push_if_sensitive(&mut tokens, model, uuid);
        }
        if let Some(loc) = d.location.as_deref() {
            push_if_sensitive(&mut tokens, model, loc);
        }
    }

    // Replace longer tokens first so URIs are scrubbed before host substrings.
    tokens.sort_by_key(|t| std::cmp::Reverse(t.len()));
    tokens.dedup();
    for token in tokens {
        text = text.replace(token, "<REDACTED>");
    }

    scrub_ipv4_quads(&text)
}

fn scrub_ipv4_quads(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let prev_ok = i == 0 || (!bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'.');
        if prev_ok && bytes[i].is_ascii_digit() {
            let mut end = i;
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
                end += 1;
            }
            let candidate = &input[i..end];
            let next_ok =
                end == bytes.len() || (!bytes[end].is_ascii_alphanumeric() && bytes[end] != b'.');
            if next_ok && is_ipv4_literal(candidate) {
                out.push_str("<REDACTED_IPV4>");
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf-8");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cups::{MarkerInfo, PrinterState};

    fn sample_discovered() -> DiscoveredPrinter {
        DiscoveredPrinter {
            name: "My Secret Desk Printer".to_string(),
            uri: "ipps://EXAMPLE123.local:631/ipp/print".to_string(),
            fallback_uri: Some("ipp://EXAMPLE123.local:631/ipp/print".to_string()),
            host: "EXAMPLE123.local".to_string(),
            port: 631,
            resource: "/ipp/print".to_string(),
            make_and_model: Some("Example Color 3850".to_string()),
            uuid: Some("urn:uuid:11112222-3333-4444-5555-666677778888".to_string()),
            location: Some("Second Floor Study".to_string()),
            admin_url: Some("http://192.168.1.50/PRESENTATION/BONJOUR".to_string()),
            pdl: Some("image/pwg-raster,image/urf".to_string()),
            supports_color: true,
            supports_duplex: true,
            is_ipps: true,
            is_manual: false,
        }
    }

    fn sample_details() -> PrinterDetails {
        PrinterDetails {
            active_uri: "ipps://EXAMPLE123.local:631/ipp/print".to_string(),
            resolved_ip: "192.168.1.50".to_string(),
            name: Some("My Secret Desk Printer".to_string()),
            make_and_model: Some("Example Color 3850".to_string()),
            info: Some("Private Info String".to_string()),
            location: Some("Second Floor Study".to_string()),
            uuid: Some("urn:uuid:11112222-3333-4444-5555-666677778888".to_string()),
            firmware: Some("05.15.XB22Q5".to_string()),
            supply_info_uri: Some("http://192.168.1.50:80/PRESENTATION/HTML/TOP/PRTINFO.HTML".to_string()),
            more_info_uri: None,
            state: PrinterState::Idle,
            state_reasons: Some("none, vendor-ip-10.20.30.40".to_string()),
            color_mode_default: Some("auto".to_string()),
            document_formats: Some("application/octet-stream, image/pwg-raster, image/urf".to_string()),
            pwg_resolutions: Some("300dpi, 600dpi".to_string()),
            printer_resolutions: Some("300dpi, 600dpi".to_string()),
            urf_supported: Some("CP1,RS300-600,W8,SRGB24".to_string()),
            color_modes: Some("color, monochrome, auto".to_string()),
            sides_supported: Some("one-sided, two-sided-long-edge".to_string()),
            sides_default: Some("one-sided".to_string()),
            print_qualities: Some("normal, high".to_string()),
            print_quality_default: Some("normal".to_string()),
            media_types: Some("stationery, photographic-glossy".to_string()),
            media_type_default: Some("stationery".to_string()),
            media_sources: Some("main, photo".to_string()),
            media_source_default: Some("main".to_string()),
            media_supported: Some("iso_a4_210x297mm, na_letter_8.5x11in".to_string()),
            media_ready: Some("iso_a4_210x297mm".to_string()),
            media_default: Some("iso_a4_210x297mm".to_string()),
            margin_top_mm100: Some(423),
            margin_bottom_mm100: Some(423),
            margin_left_mm100: Some(340),
            margin_right_mm100: Some(340),
            supports_borderless: true,
            pwg_raster_types: Some("srgb_8, sgray_8".to_string()),
            copies_max: 99,
            supports_create_job: true,
            operations_supported: Some(
                "Print-Job, Validate-Job, Create-Job, Send-Document, Identify-Printer".to_string(),
            ),
            identify_actions: Some("flash".to_string()),
            supports_identify_printer: true,
            markers: vec![MarkerInfo {
                name: "Black ink".to_string(),
                color: "#000000".to_string(),
                marker_type: "ink".to_string(),
                level: 42,
                low_level: 15,
                high_level: 100,
            }],
        }
    }

    #[test]
    fn test_diagnostics_redacts_sensitive_fields_and_preserves_capabilities() {
        let discovered = sample_discovered();
        let details = sample_details();
        let report = format_redacted_report(&discovered, Some(&details));

        for redacted_token in [
            "192.168.1.50",
            "10.20.30.40",
            "EXAMPLE123.local",
            "11112222-3333-4444-5555-666677778888",
            "Second Floor Study",
            "My Secret Desk Printer",
            "Private Info String",
        ] {
            assert!(
                !report.contains(redacted_token),
                "diagnostic report leaked sensitive token '{redacted_token}':\n{report}"
            );
        }

        assert!(report.contains("make_and_model: Example Color 3850"));
        assert!(report.contains("firmware: 05.15.XB22Q5"));
        assert!(report.contains("redacted_uri: ipps://<REDACTED_HOST>:631/ipp/print"));
        assert!(report.contains("resolved_ip: <REDACTED_IPV4>"));
        assert!(report.contains("web_interface: http://<REDACTED_HOST>/PRESENTATION/HTML/TOP/PRTINFO.HTML"));
        assert!(report.contains("operations_supported: Print-Job, Validate-Job, Create-Job, Send-Document, Identify-Printer"));
        assert!(report.contains("media_sources: main, photo"));
        assert!(report.contains("media_source_default: main"));
        assert!(report.contains("supports_borderless: true"));
        assert!(report.contains("margins_mm100: top=423, bottom=423, left=340, right=340"));
        assert!(report.contains("supports_identify_printer: true"));
        assert!(report.contains("identify_actions: flash"));
        assert!(report.contains("Black ink (ink, #000000): 42%"));
    }

    #[test]
    fn test_diagnostics_handles_ipv6_and_unprobed_printers() {
        let mut discovered = sample_discovered();
        discovered.uri = "ipp://192.0.2.10:631/ipp/print".to_string();
        discovered.host = "192.0.2.10".to_string();
        discovered.is_ipps = false;
        discovered.is_manual = true;

        let report_unprobed = format_redacted_report(&discovered, None);
        assert!(!report_unprobed.contains("192.0.2.10"));
        assert!(report_unprobed.contains("connection_source: manual"));
        assert!(report_unprobed.contains("details: unavailable"));

        let mut details = sample_details();
        details.resolved_ip = "fd00:1234::56".to_string();
        let report_v6 = format_redacted_report(&discovered, Some(&details));
        assert!(!report_v6.contains("fd00:1234::56"));
        assert!(report_v6.contains("ip_family: IPv6"));
        assert!(report_v6.contains("resolved_ip: <REDACTED_IPV6>"));
    }

    #[test]
    fn test_suggested_filename_uses_model_without_secrets() {
        let mut discovered = sample_discovered();
        discovered.host = "192.168.1.50".to_string();
        discovered.name = "192.168.1.50".to_string();
        let details = sample_details();

        assert_eq!(
            suggested_filename(&discovered, Some(&details)),
            "imprint-diagnostics-example-color-3850.txt"
        );

        discovered.make_and_model = None;
        assert_eq!(
            suggested_filename(&discovered, None),
            "imprint-diagnostics-printer.txt"
        );
    }
}
