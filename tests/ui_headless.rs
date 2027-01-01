//! Headless GTK4/Libadwaita UI integration tests running under `gtk4-broadwayd`.
//!
//! Covers all menus, buttons, dialogs, action gating, sidebar right-click context
//! menu lifecycle (deferred `unparent()` and `sidebar_stack` parenting), undoable
//! removals, and GTK/Adwaita warning checks — with zero Chrome, zero pixel coords,
//! and zero network print side effects (`IMPRINT_DRY_RUN=1`).

use std::fs;
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk4::{self as gtk, gio, glib};
use libadwaita as adw;

use imprint::cups::{DiscoveredPrinter, PrinterDetails, PrinterState};
use imprint::storage;
use imprint::window::{self, ImprintWindow};

type WarningLog = Arc<Mutex<Vec<(String, glib::LogLevel, String)>>>;

const FORBIDDEN_WARNINGS: &[&str] = &[
    "Tried to remove non-child",
    "still has children left",
    "AdwToastOverlay",
    "exceeds AdwApplicationWindow",
    "already has a parent",
    "GtkPopoverMenu",
];

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("imprint-{prefix}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create isolated temp dir");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
            .expect("chmod 0700 isolated temp dir");
        Self { path }
    }

    fn subdir(&self, name: &str) -> PathBuf {
        let sub = self.path.join(name);
        fs::create_dir_all(&sub).expect("create temp subdir");
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o700)).expect("chmod 0700 subdir");
        sub
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct ChildGuard {
    child: Child,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .expect("bind ephemeral port")
        .local_addr()
        .expect("local addr")
        .port()
}

fn start_broadway(runtime_dir: &std::path::Path) -> Option<(ChildGuard, String)> {
    let probe = Command::new("gtk4-broadwayd")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if probe.is_err() {
        assert!(
            std::env::var_os("CI").is_none(),
            "gtk4-broadwayd is required in CI"
        );
        eprintln!("SKIP: gtk4-broadwayd not found in PATH");
        return None;
    }

    let port = free_port();
    let display_num = 100 + (std::process::id() % 800);
    let display = format!(":{display_num}");

    let mut child = Command::new("gtk4-broadwayd")
        .args(["-p", &port.to_string(), &display])
        .env("XDG_RUNTIME_DIR", runtime_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn gtk4-broadwayd");

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            panic!("gtk4-broadwayd exited early with {status}");
        }
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some((ChildGuard { child }, display));
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let _ = child.kill();
    let _ = child.wait();
    panic!("timed out waiting for gtk4-broadwayd on port {port}");
}

fn pump_events(ms: u64) {
    let ctx = glib::MainContext::default();
    let deadline = Instant::now() + Duration::from_millis(ms);
    loop {
        while ctx.iteration(false) {}
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    while ctx.iteration(false) {}
}

fn pump_until(timeout_ms: u64, mut pred: impl FnMut() -> bool) -> bool {
    let ctx = glib::MainContext::default();
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        while ctx.iteration(false) {}
        if pred() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn toast_title(t: &adw::Toast) -> String {
    t.title().map(|s| s.to_string()).unwrap_or_default()
}

fn widget_text_matches(widget: &gtk::Widget, target: &str) -> bool {
    if let Some(btn) = widget.downcast_ref::<gtk::Button>()
        && let Some(label) = btn.label()
        && label.replace('_', "") == target
    {
        return true;
    }
    if let Some(label) = widget.downcast_ref::<gtk::Label>()
        && label.text().replace('_', "") == target
    {
        return true;
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if widget_text_matches(&c, target) {
            return true;
        }
        child = c.next_sibling();
    }
    false
}

fn find_button_by_label(root: &gtk::Widget, label: &str) -> Option<gtk::Button> {
    if let Some(btn) = root.downcast_ref::<gtk::Button>()
        && widget_text_matches(root, label)
    {
        return Some(btn.clone());
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_button_by_label(&c, label) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn find_widget<T: IsA<gtk::Widget>>(root: &gtk::Widget) -> Option<T> {
    if let Ok(found) = root.clone().downcast::<T>() {
        return Some(found);
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_widget::<T>(&c) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn find_button_by_icon(root: &gtk::Widget, icon_name: &str) -> Option<gtk::Button> {
    if let Some(btn) = root.downcast_ref::<gtk::Button>()
        && btn.icon_name().as_deref() == Some(icon_name)
    {
        return Some(btn.clone());
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_button_by_icon(&c, icon_name) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn has_visible_label_containing(root: &gtk::Widget, needle: &str) -> bool {
    if !root.is_visible() {
        return false;
    }
    if let Some(label) = root.downcast_ref::<gtk::Label>()
        && label.text().contains(needle)
    {
        return true;
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if has_visible_label_containing(&c, needle) {
            return true;
        }
        child = c.next_sibling();
    }
    false
}

fn find_visible_row_by_title<T: IsA<adw::PreferencesRow> + IsA<gtk::Widget>>(
    root: &gtk::Widget,
    title: &str,
) -> Option<T> {
    if !root.is_visible() {
        return None;
    }
    if let Ok(row) = root.clone().downcast::<T>()
        && row.title() == title
    {
        return Some(row);
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_visible_row_by_title::<T>(&c, title) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn fixture(name: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

struct DryRunRestoreGuard;

impl Drop for DryRunRestoreGuard {
    fn drop(&mut self) {
        unsafe {
            std::env::set_var("IMPRINT_DRY_RUN", "1");
        }
    }
}

fn make_printer(
    name: &str,
    uri: &str,
    is_manual: bool,
    supports_identify: bool,
    web_url: Option<&str>,
    formats: &str,
) -> (DiscoveredPrinter, PrinterDetails) {
    let is_ipps = uri.starts_with("ipps://");
    let host = uri
        .split("://")
        .nth(1)
        .unwrap_or("192.168.1.50")
        .split(':')
        .next()
        .unwrap_or("192.168.1.50")
        .to_string();

    let discovered = DiscoveredPrinter {
        name: name.to_string(),
        uri: uri.to_string(),
        fallback_uri: None,
        host: host.clone(),
        port: 631,
        resource: "/ipp/print".to_string(),
        make_and_model: Some(name.to_string()),
        uuid: Some(format!("urn:uuid:imprint-ui-test-{host}")),
        location: Some("Test Lab".to_string()),
        admin_url: web_url.map(str::to_string),
        pdl: Some(formats.to_string()),
        supports_color: true,
        supports_duplex: true,
        is_ipps,
        is_manual,
    };

    let details = PrinterDetails {
        active_uri: uri.to_string(),
        resolved_ip: host,
        name: Some(name.to_string()),
        make_and_model: Some(name.to_string()),
        info: Some(name.to_string()),
        location: Some("Test Lab".to_string()),
        uuid: discovered.uuid.clone(),
        firmware: Some("1.0.0".to_string()),
        supply_info_uri: web_url.map(str::to_string),
        more_info_uri: None,
        state: PrinterState::Idle,
        state_reasons: Some("none".to_string()),
        color_mode_default: Some("auto".to_string()),
        document_formats: Some(formats.to_string()),
        pwg_resolutions: Some("300dpi, 600dpi".to_string()),
        printer_resolutions: Some("300dpi, 600dpi".to_string()),
        urf_supported: formats.contains("image/urf").then(|| "CP1,W8,RS300-600".to_string()),
        color_modes: Some("auto, monochrome".to_string()),
        sides_supported: Some("one-sided, two-sided-long-edge".to_string()),
        sides_default: Some("one-sided".to_string()),
        print_qualities: Some("draft, normal, high".to_string()),
        print_quality_default: Some("normal".to_string()),
        media_types: Some("stationery".to_string()),
        media_type_default: Some("stationery".to_string()),
        media_supported: Some("iso_a4_210x297mm".to_string()),
        media_ready: Some("iso_a4_210x297mm".to_string()),
        media_default: Some("iso_a4_210x297mm".to_string()),
        media_sources: None,
        media_source_default: None,
        margin_top_mm100: Some(423),
        margin_bottom_mm100: Some(423),
        margin_left_mm100: Some(423),
        margin_right_mm100: Some(423),
        supports_borderless: false,
        pwg_raster_types: Some("srgb_8".to_string()),
        copies_max: 99,
        supports_create_job: true,
        operations_supported: Some(if supports_identify {
            "Print-Job, Identify-Printer".to_string()
        } else {
            "Print-Job".to_string()
        }),
        identify_actions: supports_identify.then(|| "flash, display".to_string()),
        supports_identify_printer: supports_identify,
        markers: Vec::new(),
    };

    (discovered, details)
}

fn run_ui_scenarios(
    app: &adw::Application,
    win: &std::rc::Rc<ImprintWindow>,
    warnings: &WarningLog,
    spool_root: &std::path::Path,
) {
    pump_events(120);

    // Scenario 1: Top main menu & app-level dialogs
    assert_eq!(
        window::menu_actions(&win.main_menu_model()),
        vec!["app.shortcuts", "app.about"],
        "Top main menu should not include app.open-pdf"
    );

    gio::prelude::ActionGroupExt::activate_action(app, "shortcuts", None);
    assert!(pump_until(1000, || win.window.visible_dialog().is_some()));
    let shortcuts_dlg = win.window.visible_dialog().expect("shortcuts dialog");
    assert!(
        shortcuts_dlg.clone().downcast::<adw::ShortcutsDialog>().is_ok(),
        "Expected AdwShortcutsDialog"
    );
    shortcuts_dlg.close();
    assert!(pump_until(1000, || win.window.visible_dialog().is_none()));

    gio::prelude::ActionGroupExt::activate_action(app, "about", None);
    assert!(pump_until(1000, || win.window.visible_dialog().is_some()));
    let about_dlg = win.window.visible_dialog().expect("about dialog");
    assert!(
        about_dlg.clone().downcast::<adw::AboutDialog>().is_ok(),
        "Expected AdwAboutDialog"
    );
    about_dlg.close();
    assert!(pump_until(1000, || win.window.visible_dialog().is_none()));

    win.add_button().emit_clicked();
    assert!(pump_until(1000, || win.window.visible_dialog().is_some()));
    let add_dlg = win.window.visible_dialog().expect("add printer dialog");
    assert_eq!(add_dlg.title(), "Add Printer by IP or URI");
    add_dlg.close();
    assert!(pump_until(1000, || win.window.visible_dialog().is_none()));

    gio::prelude::ActionGroupExt::activate_action(app, "add-printer", None);
    assert!(pump_until(1000, || win.window.visible_dialog().is_some()));
    win.window.visible_dialog().expect("add dialog via action").close();
    assert!(pump_until(1000, || win.window.visible_dialog().is_none()));
    println!("[PASS] Scenario 1: Top main menu & app dialogs");

    // Scenario 2: Empty state action gating
    assert_eq!(win.printer_count(), 0);
    assert_eq!(
        win.sidebar_stack().visible_child_name().as_deref(),
        Some("empty")
    );
    assert_eq!(
        win.detail_stack().visible_child_name().as_deref(),
        Some("placeholder")
    );
    for act in [
        "print-pdf",
        "test-print",
        "identify-printer",
        "export-diagnostics",
        "open-web-ui",
        "remove-printer",
    ] {
        assert!(
            !win.is_window_action_enabled(act),
            "Action win.{act} should be disabled in empty state"
        );
    }
    println!("[PASS] Scenario 2: Empty state action gating");

    // Scenario 3: Manual full-capability printer & Overview & Connection controls
    let (manual_disc, manual_det) = make_printer(
        "Example Office MFP",
        "ipps://192.168.1.50:631/ipp/print",
        true,
        true,
        Some("http://192.168.1.50/"),
        "image/pwg-raster, image/urf, application/pdf",
    );
    win.add_or_select_printer_for_test(manual_disc, Some(manual_det));
    pump_events(80);

    assert_eq!(win.printer_count(), 1);
    assert_eq!(win.selected_index(), Some(0));
    assert_eq!(
        win.detail_stack().visible_child_name().as_deref(),
        Some("details")
    );
    for act in [
        "print-pdf",
        "test-print",
        "identify-printer",
        "export-diagnostics",
        "open-web-ui",
        "remove-printer",
    ] {
        assert!(
            win.is_window_action_enabled(act),
            "Action win.{act} should be enabled for full-capability manual printer"
        );
    }
    assert!(win.reprobe_button().is_visible());
    assert!(win.remove_button().is_visible());

    let print_pdf_btn = win
        .overview_print_pdf_button()
        .expect("overview Print PDF button");
    assert_eq!(print_pdf_btn.action_name().as_deref(), Some("win.print-pdf"));
    assert!(print_pdf_btn.is_sensitive());

    let more_btn = win.overview_more_button().expect("overview more button");
    assert_eq!(more_btn.icon_name().as_deref(), Some("view-more-symbolic"));
    let more_model = more_btn
        .menu_model()
        .and_then(|m| m.downcast::<gio::Menu>().ok())
        .expect("more gio::Menu");
    assert_eq!(
        window::menu_actions(&more_model),
        vec![
            "win.test-print",
            "win.identify-printer",
            "win.export-diagnostics",
            "win.open-web-ui",
            "win.remove-printer",
        ]
    );
    println!("[PASS] Scenario 3: Manual full printer & Overview header actions");

    // Scenario 4: Discovered minimal printer hides/disables unsupported actions
    let (disc_min, det_min) = make_printer(
        "Example Mono Printer",
        "ipp://192.168.1.51:631/ipp/print",
        false,
        false,
        None,
        "image/pwg-raster",
    );
    win.add_or_select_printer_for_test(disc_min, Some(det_min));
    pump_events(80);

    assert_eq!(win.printer_count(), 2);
    assert_eq!(win.selected_index(), Some(1));
    assert!(!win.remove_button().is_visible());
    assert!(win.is_window_action_enabled("print-pdf"));
    assert!(win.is_window_action_enabled("test-print"));
    assert!(win.is_window_action_enabled("export-diagnostics"));
    assert!(!win.is_window_action_enabled("identify-printer"));
    assert!(!win.is_window_action_enabled("open-web-ui"));
    assert!(!win.is_window_action_enabled("remove-printer"));

    let min_more = win.overview_more_button().expect("min more button");
    let min_more_model = min_more
        .menu_model()
        .and_then(|m| m.downcast::<gio::Menu>().ok())
        .expect("min more gio::Menu");
    assert_eq!(
        window::menu_actions(&min_more_model),
        vec!["win.test-print", "win.export-diagnostics"]
    );
    println!("[PASS] Scenario 4: Discovered minimal printer capability gating");

    // Scenario 5: Direct window actions (Identify dry-run, Test Print cancel & dry-run confirm)
    let row0 = win.printer_list().row_at_index(0).expect("row 0");
    win.printer_list().select_row(Some(&row0));
    pump_events(60);
    assert_eq!(win.selected_index(), Some(0));

    gio::prelude::ActionGroupExt::activate_action(&win.window, "identify-printer", None);
    pump_events(60);
    let identify_toast = win.last_toast().expect("identify dry-run toast");
    assert!(
        toast_title(&identify_toast).contains("Identify signal dry-run OK"),
        "Unexpected identify toast: {}",
        toast_title(&identify_toast)
    );

    gio::prelude::ActionGroupExt::activate_action(&win.window, "test-print", None);
    assert!(pump_until(1000, || win.window.visible_dialog().is_some()));
    let alert_dlg = win
        .window
        .visible_dialog()
        .expect("test print confirmation dialog")
        .downcast::<adw::AlertDialog>()
        .expect("Expected AdwAlertDialog");
    assert_eq!(alert_dlg.heading().as_deref(), Some("Print Test Page?"));
    alert_dlg.close();
    assert!(pump_until(1000, || win.window.visible_dialog().is_none()));

    gio::prelude::ActionGroupExt::activate_action(&win.window, "test-print", None);
    assert!(pump_until(1000, || win.window.visible_dialog().is_some()));
    let confirm_dlg = win.window.visible_dialog().expect("test print confirm dialog");
    let print_btn = find_button_by_label(confirm_dlg.upcast_ref::<gtk::Widget>(), "Print Test Page")
        .expect("find 'Print Test Page' button inside AdwAlertDialog");
    print_btn.emit_clicked();
    // The confirm response must start the (dry-run) job: "Sending test page…" toast
    // and Test Print gated off while the background worker runs.
    assert!(
        pump_until(2000, || {
            win.last_toast()
                .is_some_and(|t| toast_title(&t).starts_with("Sending test page to"))
        }),
        "Expected 'Sending test page to …' toast, got {:?}",
        win.last_toast().map(|t| toast_title(&t))
    );
    // 192.168.1.50 is a documentation-only example host, so the raster query fails
    // (bounded by the IPP timeout). Wait for the worker to finish and accept either a
    // dry-run OK toast or the "Test Print Failed" alert; the real dry-run success path
    // is asserted against a live ippeveprinter in Scenario 8.
    assert!(
        pump_until(30_000, || win.is_window_action_enabled("test-print")),
        "Test print worker did not finish"
    );
    pump_events(60);
    if let Some(dlg) = win.window.visible_dialog() {
        let alert = dlg
            .clone()
            .downcast::<adw::AlertDialog>()
            .expect("only an AdwAlertDialog may follow a test print");
        assert_eq!(alert.heading().as_deref(), Some("Test Print Failed"));
        dlg.close();
        assert!(pump_until(1000, || win.window.visible_dialog().is_none()));
    } else {
        assert!(
            win.last_toast()
                .is_some_and(|t| toast_title(&t).contains("Test page dry-run OK"))
        );
    }
    println!("[PASS] Scenario 5: Window identify & test-print dry-run dialogs");

    // Scenario 6: Sidebar right-click PopoverMenu full regression suite
    let popover = win
        .open_sidebar_context_menu_for_row(0)
        .expect("open right-click popover for row 0");
    assert_eq!(
        popover.parent().as_ref(),
        Some(win.sidebar_stack().upcast_ref::<gtk::Widget>()),
        "PopoverMenu must be parented to sidebar_stack, not printer_list"
    );
    let pop_model = popover
        .menu_model()
        .and_then(|m| m.downcast::<gio::Menu>().ok())
        .expect("popover gio::Menu");
    assert_eq!(
        window::menu_actions(&pop_model),
        vec![
            "win.print-pdf",
            "win.test-print",
            "win.identify-printer",
            "win.export-diagnostics",
            "win.open-web-ui",
            "win.remove-printer",
        ]
    );

    // Deferred unparent() check: popdown() keeps parent alive during dispatch, then unparents on idle
    popover.popdown();
    assert!(
        popover.parent().is_some(),
        "PopoverMenu must remain parented immediately after popdown() so actions dispatch"
    );
    popover
        .activate_action("win.identify-printer", None)
        .expect("dispatch win.identify-printer from PopoverMenu");
    pump_events(80);
    assert!(
        win.last_toast()
            .is_some_and(|t| toast_title(&t).contains("Identify signal dry-run OK"))
    );
    assert!(
        popover.parent().is_none(),
        "PopoverMenu should unparent after idle dispatch"
    );

    // Right-click Test Print
    let popover2 = win
        .open_sidebar_context_menu_for_row(0)
        .expect("open right-click popover #2");
    popover2.popdown();
    popover2
        .activate_action("win.test-print", None)
        .expect("dispatch win.test-print from PopoverMenu");
    assert!(pump_until(1000, || win.window.visible_dialog().is_some()));
    win.window
        .visible_dialog()
        .expect("test print dialog from right-click")
        .close();
    assert!(pump_until(1000, || win.window.visible_dialog().is_none()));
    assert!(popover2.parent().is_none());

    // Right-click Remove Printer + Undo (regression for Tried to remove non-child infinite loop)
    let popover3 = win
        .open_sidebar_context_menu_for_row(0)
        .expect("open right-click popover #3");
    popover3.popdown();
    popover3
        .activate_action("win.remove-printer", None)
        .expect("dispatch win.remove-printer from PopoverMenu");
    pump_events(80);
    assert_eq!(win.printer_count(), 1);
    assert!(popover3.parent().is_none());
    let rm_toast = win.last_toast().expect("removed toast");
    assert!(
        toast_title(&rm_toast).starts_with("Removed "),
        "Unexpected removed toast title: {}",
        toast_title(&rm_toast)
    );
    assert_eq!(rm_toast.button_label().as_deref(), Some("Undo"));
    rm_toast.emit_by_name::<()>("button-clicked", &[]);
    pump_events(80);
    assert_eq!(win.printer_count(), 2, "Undo should restore removed printer");
    println!("[PASS] Scenario 6: Sidebar right-click PopoverMenu regressions");

    // Scenario 7: Detail HeaderBar remove_button + Undo + persistent storage check
    assert_eq!(storage::load_manual_printers().len(), 1);
    let row0 = win.printer_list().row_at_index(0).expect("row 0 restored");
    win.printer_list().select_row(Some(&row0));
    pump_events(60);
    assert!(win.remove_button().is_visible());
    win.remove_button().emit_clicked();
    pump_events(80);
    assert_eq!(win.printer_count(), 1);
    assert!(
        storage::load_manual_printers().is_empty(),
        "Manual printer storage should be empty after removal"
    );
    let header_rm_toast = win.last_toast().expect("header remove toast");
    header_rm_toast.emit_by_name::<()>("button-clicked", &[]);
    pump_events(80);
    assert_eq!(win.printer_count(), 2);
    assert_eq!(storage::load_manual_printers().len(), 1);
    println!("[PASS] Scenario 7: Header remove button, Undo toast, and storage persistence");

    // Scenario 8: Live ephemeral ippeveprinter reprobe (when ippeveprinter is available)
    if Command::new("ippeveprinter")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
    {
        let spool = spool_root.join("spool");
        fs::create_dir_all(&spool).expect("create spool dir");
        fs::set_permissions(&spool, fs::Permissions::from_mode(0o700))
            .expect("chmod 0700 spool dir");
        let log_path = spool_root.join("ippeveprinter.log");
        let log_file = fs::File::create(&log_path).expect("create ippeveprinter log");
        let port = free_port();
        let name = format!("ImprintUILive-{}", std::process::id());
        let child = Command::new("ippeveprinter")
            .args(["-n", "localhost", "-p", &port.to_string(), "-d"])
            .arg(&spool)
            .args(["-k", "-M", "Imprint", "-m", "ImprintUITest", "-f", "image/pwg-raster"])
            .arg(&name)
            .stdout(log_file.try_clone().expect("clone ippeveprinter log"))
            .stderr(log_file)
            .spawn()
            .expect("spawn ippeveprinter");
        let _guard = ChildGuard { child };

        // Wait until the mock actually answers Get-Printer-Attributes (not just TCP).
        let live_uri = format!("ipp://127.0.0.1:{port}/ipp/print");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ready = false;
        while Instant::now() < deadline {
            if imprint::cups::probe_printer(&live_uri, None, 2000).is_ok() {
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(
            ready,
            "ephemeral ippeveprinter did not become ready on port {port}; log:\n{}",
            fs::read_to_string(&log_path).unwrap_or_default()
        );
        let (live_disc, _) = make_printer(
            "ImprintUITest",
            &live_uri,
            true,
            false,
            None,
            "image/pwg-raster",
        );
        win.add_or_select_printer_for_test(live_disc, None);
        assert!(
            pump_until(15_000, || {
                win.detail_stack().visible_child_name().as_deref() == Some("details")
                    && win.reprobe_button().is_sensitive()
                    && win.is_window_action_enabled("test-print")
            }),
            "Initial live ippeveprinter auto-probe should populate details and enable test-print (stack={:?}, reprobe_sensitive={}); ippeveprinter log:\n{}",
            win.detail_stack().visible_child_name(),
            win.reprobe_button().is_sensitive(),
            fs::read_to_string(&log_path).unwrap_or_default()
        );

        // Trigger an explicit reprobe, and verify a duplicate in-flight click is deduplicated.
        win.reprobe_button().emit_clicked();
        assert_eq!(
            win.detail_stack().visible_child_name().as_deref(),
            Some("loading")
        );
        assert!(!win.reprobe_button().is_sensitive());
        win.reprobe_button().emit_clicked();
        assert!(
            pump_until(15_000, || {
                win.detail_stack().visible_child_name().as_deref() == Some("details")
                    && win.reprobe_button().is_sensitive()
                    && win.is_window_action_enabled("test-print")
            }),
            "Live ippeveprinter reprobe should populate details and enable test-print (stack={:?}, reprobe_sensitive={}); ippeveprinter log:\n{}",
            win.detail_stack().visible_child_name(),
            win.reprobe_button().is_sensitive(),
            fs::read_to_string(&log_path).unwrap_or_default()
        );

        // Full Test Print dry-run against the live mock (no job is ever submitted).
        gio::prelude::ActionGroupExt::activate_action(&win.window, "test-print", None);
        assert!(pump_until(1000, || win.window.visible_dialog().is_some()));
        let live_dlg = win.window.visible_dialog().expect("live test print dialog");
        find_button_by_label(live_dlg.upcast_ref::<gtk::Widget>(), "Print Test Page")
            .expect("find 'Print Test Page' button (live)")
            .emit_clicked();
        assert!(
            pump_until(15_000, || {
                win.last_toast()
                    .is_some_and(|t| toast_title(&t).contains("Test page dry-run OK"))
            }),
            "Expected live 'Test page dry-run OK' toast, got {:?}",
            win.last_toast().map(|t| toast_title(&t))
        );
        let spooled = fs::read_dir(&spool)
            .map(|d| d.filter_map(Result::ok).any(|e| e.path().is_file()))
            .unwrap_or(false);
        assert!(!spooled, "Dry-run must not spool any job to ippeveprinter");
        println!("[PASS] Scenario 8: Live ephemeral ippeveprinter reprobe");

        // Scenario 8b: GUI Print Preview & encrypted PDF unlock against live ippeveprinter
        win.open_pdf_file(fixture("encrypted.pdf"));
        assert!(
            pump_until(2000, || {
                win.window
                    .visible_dialog()
                    .is_some_and(|d| d.title() == "Unlock PDF")
            }),
            "Expected 'Unlock PDF' dialog for encrypted.pdf"
        );
        let unlock_dlg = win.window.visible_dialog().expect("unlock dialog");
        let pw_entry = find_widget::<adw::PasswordEntryRow>(unlock_dlg.upcast_ref::<gtk::Widget>())
            .expect("find AdwPasswordEntryRow");
        let unlock_btn = find_button_by_label(unlock_dlg.upcast_ref::<gtk::Widget>(), "Unlock")
            .expect("find 'Unlock' button");

        pw_entry.set_text("wrong-pw");
        unlock_btn.emit_clicked();
        pump_events(80);
        assert!(
            has_visible_label_containing(unlock_dlg.upcast_ref::<gtk::Widget>(), "Incorrect password"),
            "Expected inline 'Incorrect password' error message"
        );

        pw_entry.set_text("imprint-secret");
        unlock_btn.emit_clicked();
        assert!(
            pump_until(3000, || {
                win.window
                    .visible_dialog()
                    .is_some_and(|d| d.title().contains("encrypted.pdf") && d.title() != "Unlock PDF")
            }),
            "Expected Print Preview dialog after unlocking encrypted.pdf"
        );
        let enc_preview_dlg = win.window.visible_dialog().expect("encrypted preview dialog");
        assert!(
            pump_until(5000, || {
                find_widget::<gtk::Picture>(enc_preview_dlg.upcast_ref::<gtk::Widget>())
                    .is_some_and(|pic| pic.paintable().is_some())
            }),
            "Expected rendered paintable inside encrypted PDF Print Preview"
        );
        enc_preview_dlg.close();
        assert!(pump_until(1000, || win.window.visible_dialog().is_none()));

        // Multi-page Print Preview navigation, zoom, dry-run print, and live print
        win.open_pdf_file(fixture("sample-3p.pdf"));
        assert!(
            pump_until(3000, || {
                win.window
                    .visible_dialog()
                    .is_some_and(|d| d.title().contains("sample-3p.pdf"))
            }),
            "Expected Print Preview dialog for sample-3p.pdf"
        );
        let preview_dlg = win.window.visible_dialog().expect("sample-3p preview dialog");
        assert!(
            pump_until(5000, || {
                find_widget::<gtk::Picture>(preview_dlg.upcast_ref::<gtk::Widget>())
                    .is_some_and(|pic| pic.paintable().is_some())
            }),
            "Expected rendered paintable inside sample-3p.pdf Print Preview"
        );
        assert!(has_visible_label_containing(
            preview_dlg.upcast_ref::<gtk::Widget>(),
            "Page 1 of 3"
        ));

        let next_btn = find_button_by_icon(preview_dlg.upcast_ref::<gtk::Widget>(), "go-next-symbolic")
            .expect("find next page button");
        next_btn.emit_clicked();
        assert!(
            pump_until(2000, || {
                has_visible_label_containing(preview_dlg.upcast_ref::<gtk::Widget>(), "Page 2 of 3")
            }),
            "Expected navigation to 'Page 2 of 3'"
        );

        let zoom_in_btn =
            find_button_by_icon(preview_dlg.upcast_ref::<gtk::Widget>(), "zoom-in-symbolic")
                .expect("find zoom-in button");
        zoom_in_btn.emit_clicked();
        pump_events(60);
        let zoom_125_btn = find_button_by_label(preview_dlg.upcast_ref::<gtk::Widget>(), "125%")
            .expect("find '125%' zoom reset button");
        zoom_125_btn.emit_clicked();
        pump_events(60);
        assert!(
            find_button_by_label(preview_dlg.upcast_ref::<gtk::Widget>(), "Fit").is_some(),
            "Expected zoom reset button to return to 'Fit'"
        );

        let dry_print_btn =
            find_button_by_label(preview_dlg.upcast_ref::<gtk::Widget>(), "Print (3 pages)")
                .expect("find 'Print (3 pages)' button for dry-run");
        dry_print_btn.emit_clicked();
        assert!(
            pump_until(15_000, || win.window.visible_dialog().is_none()),
            "Dry-run Print Preview should close cleanly"
        );
        pump_events(120);
        assert!(
            win.window.visible_dialog().is_none(),
            "Unexpected error dialog after dry-run PDF print"
        );
        let spooled_after_dry = fs::read_dir(&spool)
            .map(|d| d.filter_map(Result::ok).any(|e| e.path().is_file()))
            .unwrap_or(false);
        assert!(
            !spooled_after_dry,
            "Dry-run PDF print must not spool any job to ippeveprinter"
        );

        {
            let _restore = DryRunRestoreGuard;
            unsafe {
                std::env::remove_var("IMPRINT_DRY_RUN");
            }
            win.open_pdf_file(fixture("sample-3p.pdf"));
            assert!(
                pump_until(3000, || {
                    win.window
                        .visible_dialog()
                        .is_some_and(|d| d.title().contains("sample-3p.pdf"))
                }),
                "Expected Print Preview dialog for live print"
            );
            let live_preview_dlg = win.window.visible_dialog().expect("live preview dialog");
            assert!(
                pump_until(5000, || {
                    find_widget::<gtk::Picture>(live_preview_dlg.upcast_ref::<gtk::Widget>())
                        .is_some_and(|pic| pic.paintable().is_some())
                }),
                "Expected rendered paintable inside live Print Preview"
            );
            let live_print_btn = find_button_by_label(
                live_preview_dlg.upcast_ref::<gtk::Widget>(),
                "Print (3 pages)",
            )
            .expect("find 'Print (3 pages)' button for live print");
            live_print_btn.emit_clicked();
            assert!(
                pump_until(20_000, || win.window.visible_dialog().is_none()),
                "Live Print Preview should close cleanly after submitting job"
            );
            pump_events(120);
            assert!(
                win.window.visible_dialog().is_none(),
                "Unexpected error dialog after live PDF print"
            );
            let spooled_files: Vec<PathBuf> = fs::read_dir(&spool)
                .map(|d| {
                    d.filter_map(Result::ok)
                        .map(|e| e.path())
                        .filter(|p| p.is_file())
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                !spooled_files.is_empty(),
                "Expected at least 1 spooled job file after live PDF print"
            );
            let data = fs::read(&spooled_files[0]).expect("read spooled PWG raster");
            assert!(
                data.starts_with(b"RaS2"),
                "Expected RaS2 PWG raster spool file from GUI Print Preview"
            );
        }
        println!("[PASS] Scenario 8b: GUI Print Preview, encrypted unlock, and live print");
    } else {
        println!("[SKIP] Scenario 8: ippeveprinter not in PATH");
    }

    // Scenario 8c: Issue #36 Print Preview tray/borderless visibility and layout controls
    {
        let (full_disc, mut full_det) = make_printer(
            "Example Borderless MFP",
            "ipp://192.168.1.52:631/ipp/print",
            true,
            false,
            None,
            "image/pwg-raster",
        );
        full_det.media_sources = Some("main, photo, rear".to_string());
        full_det.media_source_default = Some("main".to_string());
        full_det.supports_borderless = true;
        win.add_or_select_printer_for_test(full_disc, Some(full_det));
        pump_events(60);

        win.open_pdf_file(fixture("sample-3p.pdf"));
        assert!(
            pump_until(3000, || {
                win.window
                    .visible_dialog()
                    .is_some_and(|d| d.title().contains("sample-3p.pdf"))
            }),
            "Expected Print Preview dialog for Issue #36 full printer"
        );
        let dlg = win.window.visible_dialog().expect("issue 36 full preview dialog");
        let root = dlg.upcast_ref::<gtk::Widget>();
        assert!(
            pump_until(5000, || {
                find_widget::<gtk::Picture>(root).is_some_and(|pic| pic.paintable().is_some())
            }),
            "Expected initial paintable for Issue #36 full printer"
        );

        let tray_row = find_visible_row_by_title::<adw::ComboRow>(root, "Paper Tray")
            .expect("Paper Tray row must be visible when media sources are advertised");
        assert!(tray_row.is_sensitive(), "Paper Tray row should be sensitive for multiple sources");
        let borderless_row = find_visible_row_by_title::<adw::SwitchRow>(root, "Borderless")
            .expect("Borderless row must be visible when supports_borderless is true");
        let nup_row = find_visible_row_by_title::<adw::ComboRow>(root, "Pages per Sheet")
            .expect("Pages per Sheet row must be visible");
        let page_set_row = find_visible_row_by_title::<adw::ComboRow>(root, "Page Set")
            .expect("Page Set row must be visible");
        let reverse_row = find_visible_row_by_title::<adw::SwitchRow>(root, "Reverse Order")
            .expect("Reverse Order row must be visible");
        let orient_row = find_visible_row_by_title::<adw::ComboRow>(root, "Orientation")
            .expect("Orientation row must be visible");

        // Switching Orientation to Landscape orients the preview sheet horizontally (width > height);
        // switching back to Portrait restores vertical orientation (width < height).
        orient_row.set_selected(2); // Landscape
        assert!(
            pump_until(5000, || {
                find_widget::<gtk::Picture>(root)
                    .and_then(|pic| pic.paintable())
                    .is_some_and(|p| p.intrinsic_width() > p.intrinsic_height())
            }),
            "Expected landscape preview paintable (width > height)"
        );
        orient_row.set_selected(1); // Portrait
        assert!(
            pump_until(5000, || {
                find_widget::<gtk::Picture>(root)
                    .and_then(|pic| pic.paintable())
                    .is_some_and(|p| p.intrinsic_width() < p.intrinsic_height())
            }),
            "Expected portrait preview paintable (width < height)"
        );
        orient_row.set_selected(0); // Auto
        pump_events(60);

        borderless_row.set_active(true);
        pump_events(80);
        assert!(
            has_visible_label_containing(root, " · Borderless"),
            "Summary should mention ' · Borderless' when enabled"
        );

        // 2-up: 3 pages => 2 sheets ("Sheet 1 of 2 (PDF p. 1, 2)", "Print (2 sheets)")
        nup_row.set_selected(1);
        pump_events(120);
        assert!(
            has_visible_label_containing(root, "Sheet 1 of 2"),
            "Expected 'Sheet 1 of 2' header for 3 pages at 2-up"
        );
        assert!(
            find_button_by_label(root, "Print (2 sheets)").is_some(),
            "Expected 'Print (2 sheets)' button for 3 pages at 2-up"
        );

        // 4-up: 3 pages => 1 sheet ("Sheet 1 of 1", "Print (1 sheet)")
        nup_row.set_selected(2);
        pump_events(120);
        assert!(
            has_visible_label_containing(root, "Sheet 1 of 1"),
            "Expected 'Sheet 1 of 1' header for 3 pages at 4-up"
        );
        assert!(
            find_button_by_label(root, "Print (1 sheet)").is_some(),
            "Expected 'Print (1 sheet)' button for 3 pages at 4-up"
        );

        // Back to 1-up, then Odd (2 pages) and Even (1 page)
        nup_row.set_selected(0);
        pump_events(80);
        page_set_row.set_selected(1);
        pump_events(120);
        assert!(
            has_visible_label_containing(root, "Page 1 of 2"),
            "Expected 'Page 1 of 2' for Odd pages of 3-page PDF"
        );
        assert!(
            find_button_by_label(root, "Print (2 pages)").is_some(),
            "Expected 'Print (2 pages)' for Odd pages of 3-page PDF"
        );

        page_set_row.set_selected(2);
        pump_events(120);
        assert!(
            has_visible_label_containing(root, "Page 1 of 1"),
            "Expected 'Page 1 of 1' for Even pages of 3-page PDF"
        );
        assert!(
            find_button_by_label(root, "Print (1 page)").is_some(),
            "Expected 'Print (1 page)' for Even pages of 3-page PDF"
        );

        page_set_row.set_selected(0);
        reverse_row.set_active(true);
        pump_events(120);
        assert!(
            has_visible_label_containing(root, "Page 1 of 3"),
            "Expected 'Page 1 of 3' with Reverse Order enabled"
        );

        dlg.close();
        assert!(pump_until(1000, || win.window.visible_dialog().is_none()));

        // Minimal printer: no media sources and supports_borderless == false hides both rows
        let (min_disc, min_det) = make_printer(
            "Example Margined Printer",
            "ipp://192.168.1.53:631/ipp/print",
            true,
            false,
            None,
            "image/pwg-raster",
        );
        win.add_or_select_printer_for_test(min_disc, Some(min_det));
        pump_events(60);

        win.open_pdf_file(fixture("sample-3p.pdf"));
        assert!(
            pump_until(3000, || {
                win.window
                    .visible_dialog()
                    .is_some_and(|d| d.title().contains("sample-3p.pdf"))
            }),
            "Expected Print Preview dialog for Issue #36 minimal printer"
        );
        let min_dlg = win.window.visible_dialog().expect("issue 36 minimal preview dialog");
        let min_root = min_dlg.upcast_ref::<gtk::Widget>();
        assert!(
            pump_until(5000, || {
                find_widget::<gtk::Picture>(min_root).is_some_and(|pic| pic.paintable().is_some())
            }),
            "Expected initial paintable for Issue #36 minimal printer"
        );
        assert!(
            find_visible_row_by_title::<adw::ComboRow>(min_root, "Paper Tray").is_none(),
            "Paper Tray row must be hidden when printer advertises no media sources"
        );
        assert!(
            find_visible_row_by_title::<adw::SwitchRow>(min_root, "Borderless").is_none(),
            "Borderless row must be hidden when printer does not support borderless"
        );
        assert!(find_visible_row_by_title::<adw::ComboRow>(min_root, "Pages per Sheet").is_some());
        assert!(find_visible_row_by_title::<adw::ComboRow>(min_root, "Page Set").is_some());
        assert!(find_visible_row_by_title::<adw::SwitchRow>(min_root, "Reverse Order").is_some());

        min_dlg.close();
        assert!(pump_until(1000, || win.window.visible_dialog().is_none()));
        println!("[PASS] Scenario 8c: Issue #36 tray/borderless visibility & layout controls");
    }

    // Scenario 9: Strict GTK / Adwaita warning & critical gate
    // Benign compositor/frame-clock noise (e.g. Gdk "gdk_frame_timings_*") is ignored;
    // only CRITICAL/ERROR or known Imprint regression patterns fail the test.
    let captured = warnings.lock().expect("warnings lock");
    let bad: Vec<String> = captured
        .iter()
        .filter(|(_domain, level, msg)| {
            matches!(level, glib::LogLevel::Critical | glib::LogLevel::Error)
                || FORBIDDEN_WARNINGS.iter().any(|pat| msg.contains(pat))
        })
        .map(|(domain, level, msg)| format!("[{domain} {level:?}] {msg}"))
        .collect();
    assert!(
        bad.is_empty(),
        "Unexpected GTK/Adwaita warnings emitted during UI test:\n{}",
        bad.join("\n")
    );
    println!("[PASS] Scenario 9: Zero unexpected GTK/Adwaita warnings");
}

fn main() -> ExitCode {
    let temp_root = TempDirGuard::new("ui-headless");
    let runtime_dir = temp_root.subdir("runtime");
    let config_dir = temp_root.subdir("config");

    let Some((_broadway_guard, display)) = start_broadway(&runtime_dir) else {
        return ExitCode::SUCCESS;
    };

    // Single-threaded setup before GTK/Adwaita initializes.
    unsafe {
        std::env::set_var("XDG_RUNTIME_DIR", &runtime_dir);
        std::env::set_var("XDG_CONFIG_HOME", &config_dir);
        std::env::set_var("GDK_BACKEND", "broadway");
        std::env::set_var("BROADWAY_DISPLAY", &display);
        std::env::set_var("GSETTINGS_BACKEND", "memory");
        std::env::set_var("GTK_A11Y", "none");
        std::env::set_var("IMPRINT_DRY_RUN", "1");
    }

    let warnings: WarningLog = Arc::new(Mutex::new(Vec::new()));
    for domain in ["Gtk", "Gdk", "Adwaita", "GLib-GObject"] {
        let log_buf = Arc::clone(&warnings);
        let domain_name = domain.to_string();
        glib::log_set_handler(
            Some(domain),
            glib::LogLevels::LEVEL_WARNING
                | glib::LogLevels::LEVEL_CRITICAL
                | glib::LogLevels::LEVEL_ERROR,
            false,
            false,
            move |_dom, level, msg| {
                eprintln!("[captured {domain_name} {level:?}] {msg}");
                if let Ok(mut buf) = log_buf.lock() {
                    buf.push((domain_name.clone(), level, msg.to_string()));
                }
            },
        );
    }

    let app = adw::Application::builder()
        .application_id("io.github.marcomsousa.Imprint.HeadlessUiTest")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_startup(|_| {
        window::install_css();
    });

    let failed = Arc::new(Mutex::new(Option::<String>::None));
    let failed_clone = Arc::clone(&failed);
    let warnings_clone = Arc::clone(&warnings);
    let temp_path = temp_root.path.clone();

    app.connect_activate(move |app| {
        let win = ImprintWindow::new_with_options(app, false);
        window::register_app_actions(app, &win);
        win.window.present();

        let spool_root = temp_root_for_spool(&temp_path);
        let res = std::panic::catch_unwind(AssertUnwindSafe(|| {
            run_ui_scenarios(app, &win, &warnings_clone, &spool_root);
        }));
        if let Err(err) = res {
            let msg = if let Some(s) = err.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = err.downcast_ref::<String>() {
                s.clone()
            } else {
                "unknown panic".to_string()
            };
            *failed_clone.lock().expect("failed lock") = Some(msg);
        }
        win.window.close();
        app.quit();
    });

    let exit = app.run_with_args(&[] as &[&str]);
    if let Some(msg) = failed.lock().expect("failed lock").as_ref() {
        eprintln!("UI headless test panicked: {msg}");
        return ExitCode::FAILURE;
    }
    if exit != glib::ExitCode::SUCCESS {
        eprintln!("Application exited with status {:?}", exit);
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn temp_root_for_spool(base: &std::path::Path) -> PathBuf {
    let p = base.join("live-ipp");
    fs::create_dir_all(&p).expect("create live-ipp temp dir");
    fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).expect("chmod 0700 live-ipp dir");
    p
}
