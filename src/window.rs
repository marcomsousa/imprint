use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk4::{self as gtk, gdk, gio, glib};
use libadwaita as adw;

use crate::bg;
use crate::cups::{
    self, DiscoveredPrinter, PrinterDetails, PrinterState, best_raster_capability_ui,
    normalize_manual_uri,
};
use crate::diagnostics;
use crate::i18n::{tr, tr_fmt};
use crate::print_dialog::{self, PrintablePrinter};
use crate::storage;

const APP_ID: &str = "io.github.marcomsousa.Imprint";

#[derive(Clone)]
struct PrinterEntry {
    discovered: DiscoveredPrinter,
    details: Option<PrinterDetails>,
}

fn same_printer_queue(a: &DiscoveredPrinter, b: &DiscoveredPrinter) -> bool {
    if a.uri == b.uri {
        return true;
    }
    if let (Some(ua), Some(ub)) = (a.uuid.as_deref(), b.uuid.as_deref())
        && !ua.trim().is_empty()
        && ua.eq_ignore_ascii_case(ub)
    {
        return true;
    }
    if a.fallback_uri.as_deref().is_some_and(|fa| fa == b.uri)
        || b.fallback_uri.as_deref().is_some_and(|fb| fb == a.uri)
    {
        return true;
    }
    a.host.eq_ignore_ascii_case(&b.host) && a.port == b.port && a.resource == b.resource
}

fn merge_discovered_printers(
    existing: &[PrinterEntry],
    discovered: Vec<DiscoveredPrinter>,
) -> Vec<PrinterEntry> {
    let mut entries: Vec<PrinterEntry> = discovered
        .into_iter()
        .map(|d| {
            let cached_details = existing
                .iter()
                .find(|prev| same_printer_queue(&prev.discovered, &d))
                .and_then(|prev| prev.details.clone());
            PrinterEntry {
                discovered: d,
                details: cached_details,
            }
        })
        .collect();

    let manual_entries: Vec<PrinterEntry> = existing
        .iter()
        .filter(|entry| {
            entry.discovered.is_manual
                && !entries
                    .iter()
                    .any(|e| same_printer_queue(&e.discovered, &entry.discovered))
        })
        .cloned()
        .collect();

    entries.extend(manual_entries);
    entries
}

pub struct ImprintWindow {
    pub window: adw::ApplicationWindow,
    toast_overlay: adw::ToastOverlay,
    split_view: adw::NavigationSplitView,
    sidebar_stack: gtk::Stack,
    printer_list: gtk::ListBox,
    detail_stack: gtk::Stack,
    detail_page: adw::NavigationPage,
    detail_container: adw::Bin,
    error_page: adw::StatusPage,
    refresh_button: gtk::Button,
    add_button: gtk::Button,
    main_menu: gio::Menu,
    reprobe_button: gtk::Button,
    remove_button: gtk::Button,
    overview_print_pdf_button: RefCell<Option<gtk::Button>>,
    overview_more_button: RefCell<Option<gtk::MenuButton>>,
    last_toast: RefCell<Option<adw::Toast>>,
    action_print_pdf: gio::SimpleAction,
    action_test_print: gio::SimpleAction,
    action_identify: gio::SimpleAction,
    action_export_diag: gio::SimpleAction,
    action_open_web: gio::SimpleAction,
    action_remove: gio::SimpleAction,
    printers: Rc<RefCell<Vec<PrinterEntry>>>,
    selected_index: Rc<RefCell<Option<usize>>>,
    pending_pdf: Rc<RefCell<Option<PathBuf>>>,
    discovering: Rc<RefCell<bool>>,
    printing: Rc<RefCell<bool>>,
    identifying: Rc<RefCell<bool>>,
    probe_generation: Cell<u64>,
    probing_uri: RefCell<Option<String>>,
}

impl ImprintWindow {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        Self::new_with_options(app, true)
    }

    pub fn new_with_options(app: &adw::Application, auto_discover: bool) -> Rc<Self> {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Imprint")
            .default_width(980)
            .default_height(660)
            .width_request(360)
            .height_request(480)
            .build();

        // Sidebar header & controls
        let sidebar_header = adw::HeaderBar::new();
        let refresh_button = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text(tr("Scan network for printers"))
            .build();
        let add_button = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(tr("Add printer by IP address or URI"))
            .build();

        let menu = gio::Menu::new();
        menu.append(Some(&tr("Keyboard Shortcuts")), Some("app.shortcuts"));
        menu.append(Some(&tr("About Imprint")), Some("app.about"));
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&menu)
            .tooltip_text(tr("Main Menu"))
            .build();

        sidebar_header.pack_start(&refresh_button);
        sidebar_header.pack_start(&add_button);
        sidebar_header.pack_end(&menu_button);

        // Sidebar stack: scanning / empty / list
        let sidebar_stack = gtk::Stack::new();
        sidebar_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        sidebar_stack.set_vexpand(true);

        let scanning_spinner = adw::Spinner::new();
        scanning_spinner.set_width_request(32);
        scanning_spinner.set_height_request(32);
        let scanning_page = adw::StatusPage::builder()
            .title(tr("Scanning Network"))
            .description(tr("Looking for IPP and IPPS printers via DNS-SD…"))
            .child(&scanning_spinner)
            .build();

        let empty_actions = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .halign(gtk::Align::Center)
            .build();
        let empty_retry_btn = gtk::Button::builder()
            .label(tr("Scan Again"))
            .css_classes(["suggested-action", "pill"])
            .build();
        let empty_add_btn = gtk::Button::builder()
            .label(tr("Add by IP/URI"))
            .css_classes(["pill"])
            .build();
        empty_actions.append(&empty_retry_btn);
        empty_actions.append(&empty_add_btn);

        let empty_page = adw::StatusPage::builder()
            .icon_name("io.github.marcomsousa.Imprint-symbolic")
            .title(tr("No Printers Found"))
            .description(tr("Ensure your printer is powered on and connected to the same local network, or add it manually by IP."))
            .child(&empty_actions)
            .build();

        let printer_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["navigation-sidebar"])
            .build();
        let list_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&printer_list)
            .build();

        sidebar_stack.add_named(&scanning_page, Some("scanning"));
        sidebar_stack.add_named(&empty_page, Some("empty"));
        sidebar_stack.add_named(&list_scroll, Some("list"));

        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.set_content(Some(&sidebar_stack));

        let sidebar_page = adw::NavigationPage::builder()
            .title(tr("Printers"))
            .child(&sidebar_toolbar)
            .build();

        // Detail header & stack
        let detail_header = adw::HeaderBar::new();
        let reprobe_button = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text(tr("Refresh printer IPP attributes"))
            .visible(false)
            .build();
        let remove_button = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(tr("Remove manually added printer"))
            .visible(false)
            .build();
        detail_header.pack_end(&reprobe_button);
        detail_header.pack_end(&remove_button);

        let detail_stack = gtk::Stack::new();
        detail_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        detail_stack.set_vexpand(true);

        let placeholder_page = adw::StatusPage::builder()
            .icon_name("io.github.marcomsousa.Imprint-symbolic")
            .title(tr("Select a Printer"))
            .description(tr("Choose a discovered printer on the left to inspect its live IPP status, ink levels, and driverless capabilities."))
            .build();

        let loading_spinner = adw::Spinner::new();
        loading_spinner.set_width_request(36);
        loading_spinner.set_height_request(36);
        let loading_page = adw::StatusPage::builder()
            .title(tr("Querying Printer"))
            .description(tr("Fetching live IPP attributes over the network…"))
            .child(&loading_spinner)
            .build();

        let error_retry_btn = gtk::Button::builder()
            .label(tr("Retry"))
            .halign(gtk::Align::Center)
            .css_classes(["suggested-action", "pill"])
            .build();
        let error_page = adw::StatusPage::builder()
            .icon_name("dialog-warning-symbolic")
            .title(tr("Connection Failed"))
            .description(tr("Could not query IPP attributes from this printer."))
            .child(&error_retry_btn)
            .build();

        let detail_container = adw::Bin::builder()
            .vexpand(true)
            .build();

        detail_stack.add_named(&placeholder_page, Some("placeholder"));
        detail_stack.add_named(&loading_page, Some("loading"));
        detail_stack.add_named(&error_page, Some("error"));
        detail_stack.add_named(&detail_container, Some("details"));
        detail_stack.set_visible_child_name("placeholder");

        let detail_toolbar = adw::ToolbarView::new();
        detail_toolbar.add_top_bar(&detail_header);
        detail_toolbar.set_content(Some(&detail_stack));

        let detail_page = adw::NavigationPage::builder()
            .title(tr("Printer Details"))
            .child(&detail_toolbar)
            .build();

        let split_view = adw::NavigationSplitView::new();
        split_view.set_sidebar(Some(&sidebar_page));
        split_view.set_content(Some(&detail_page));
        split_view.set_min_sidebar_width(270.0);
        split_view.set_max_sidebar_width(360.0);

        let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            640.0,
            adw::LengthUnit::Sp,
        ));
        breakpoint.add_setter(&split_view, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(breakpoint);

        let toast_overlay = adw::ToastOverlay::new();
        toast_overlay.set_child(Some(&split_view));
        window.set_content(Some(&toast_overlay));

        let saved_manual: Vec<PrinterEntry> = storage::load_manual_printers()
            .into_iter()
            .map(|d| PrinterEntry {
                discovered: d,
                details: None,
            })
            .collect();
        let has_saved = !saved_manual.is_empty();

        let action_print_pdf = gio::SimpleAction::new("print-pdf", None);
        let action_test_print = gio::SimpleAction::new("test-print", None);
        let action_identify = gio::SimpleAction::new("identify-printer", None);
        let action_export_diag = gio::SimpleAction::new("export-diagnostics", None);
        let action_open_web = gio::SimpleAction::new("open-web-ui", None);
        let action_remove = gio::SimpleAction::new("remove-printer", None);

        for action in [
            &action_print_pdf,
            &action_test_print,
            &action_identify,
            &action_export_diag,
            &action_open_web,
            &action_remove,
        ] {
            action.set_enabled(false);
            window.add_action(action);
        }

        let add_button_for_signals = add_button.clone();
        let state = Rc::new(Self {
            window,
            toast_overlay,
            split_view,
            sidebar_stack,
            printer_list,
            detail_stack,
            detail_page,
            detail_container,
            error_page,
            refresh_button,
            add_button,
            main_menu: menu,
            reprobe_button,
            remove_button,
            overview_print_pdf_button: RefCell::new(None),
            overview_more_button: RefCell::new(None),
            last_toast: RefCell::new(None),
            action_print_pdf,
            action_test_print,
            action_identify,
            action_export_diag,
            action_open_web,
            action_remove,
            printers: Rc::new(RefCell::new(saved_manual)),
            selected_index: Rc::new(RefCell::new(None)),
            pending_pdf: Rc::new(RefCell::new(None)),
            discovering: Rc::new(RefCell::new(false)),
            printing: Rc::new(RefCell::new(false)),
            identifying: Rc::new(RefCell::new(false)),
            probe_generation: Cell::new(0),
            probing_uri: RefCell::new(None),
        });

        state.wire_signals(
            &add_button_for_signals,
            &empty_retry_btn,
            &empty_add_btn,
            &error_retry_btn,
        );
        state.wire_window_actions();
        state.wire_drop_target();
        if has_saved {
            state.rebuild_sidebar(Some(0));
        } else if !auto_discover {
            state.sidebar_stack.set_visible_child_name("empty");
        }
        if auto_discover {
            state.start_discovery();
        }
        state
    }

    fn show_toast(&self, toast: adw::Toast) {
        *self.last_toast.borrow_mut() = Some(toast.clone());
        self.toast_overlay.add_toast(toast);
    }

    #[doc(hidden)]
    pub fn main_menu_model(&self) -> gio::Menu {
        self.main_menu.clone()
    }

    #[doc(hidden)]
    pub fn add_button(&self) -> gtk::Button {
        self.add_button.clone()
    }

    #[doc(hidden)]
    pub fn refresh_button(&self) -> gtk::Button {
        self.refresh_button.clone()
    }

    #[doc(hidden)]
    pub fn reprobe_button(&self) -> gtk::Button {
        self.reprobe_button.clone()
    }

    #[doc(hidden)]
    pub fn remove_button(&self) -> gtk::Button {
        self.remove_button.clone()
    }

    #[doc(hidden)]
    pub fn overview_print_pdf_button(&self) -> Option<gtk::Button> {
        self.overview_print_pdf_button.borrow().clone()
    }

    #[doc(hidden)]
    pub fn overview_more_button(&self) -> Option<gtk::MenuButton> {
        self.overview_more_button.borrow().clone()
    }

    #[doc(hidden)]
    pub fn sidebar_stack(&self) -> gtk::Stack {
        self.sidebar_stack.clone()
    }

    #[doc(hidden)]
    pub fn detail_stack(&self) -> gtk::Stack {
        self.detail_stack.clone()
    }

    #[doc(hidden)]
    pub fn printer_list(&self) -> gtk::ListBox {
        self.printer_list.clone()
    }

    #[doc(hidden)]
    pub fn printer_count(&self) -> usize {
        self.printers.borrow().len()
    }

    #[doc(hidden)]
    pub fn selected_index(&self) -> Option<usize> {
        *self.selected_index.borrow()
    }

    #[doc(hidden)]
    pub fn last_toast(&self) -> Option<adw::Toast> {
        self.last_toast.borrow().clone()
    }

    #[doc(hidden)]
    pub fn is_window_action_enabled(&self, name: &str) -> bool {
        self.window
            .lookup_action(name)
            .is_some_and(|a| a.is_enabled())
    }

    #[doc(hidden)]
    pub fn add_or_select_printer_for_test(
        self: &Rc<Self>,
        discovered: DiscoveredPrinter,
        details: Option<PrinterDetails>,
    ) {
        let existing_idx = {
            let mut list = self.printers.borrow_mut();
            let pos = list.iter().position(|e| {
                e.discovered.uri == discovered.uri
                    || (e.discovered.uuid.is_some() && e.discovered.uuid == discovered.uuid)
            });
            if let Some(i) = pos {
                list[i].discovered = discovered;
                list[i].details = details;
                Some(i)
            } else {
                list.push(PrinterEntry {
                    discovered,
                    details,
                });
                None
            }
        };

        let target_idx = existing_idx.unwrap_or_else(|| self.printers.borrow().len().saturating_sub(1));
        self.persist_manual_printers();
        self.rebuild_sidebar(Some(target_idx));
    }

    #[doc(hidden)]
    pub fn open_sidebar_context_menu_for_row(
        self: &Rc<Self>,
        row_index: i32,
    ) -> Option<gtk::PopoverMenu> {
        let row = self
            .printer_list
            .row_at_index(row_index)?
            .downcast::<adw::ActionRow>()
            .ok()?;
        self.show_sidebar_context_menu(&row, 24.0, 16.0)
    }

    pub fn open_manual_add_dialog(self: &Rc<Self>) {
        self.show_manual_add_dialog();
    }

    pub fn trigger_test_print(self: &Rc<Self>) {
        if *self.printing.borrow() {
            return;
        }
        let Some(idx) = *self.selected_index.borrow() else {
            return;
        };
        self.confirm_test_print(idx);
    }

    fn persist_manual_printers(&self) {
        let manual: Vec<DiscoveredPrinter> = self
            .printers
            .borrow()
            .iter()
            .filter(|entry| entry.discovered.is_manual)
            .map(|entry| entry.discovered.clone())
            .collect();
        if let Err(err) = storage::save_manual_printers(&manual) {
            eprintln!("Warning: could not save manual printers: {err}");
        }
    }

    fn wire_signals(
        self: &Rc<Self>,
        add_button: &gtk::Button,
        empty_retry_btn: &gtk::Button,
        empty_add_btn: &gtk::Button,
        error_retry_btn: &gtk::Button,
    ) {
        let this = Rc::clone(self);
        self.refresh_button.connect_clicked(move |_| {
            this.start_discovery();
        });

        let this = Rc::clone(self);
        empty_retry_btn.connect_clicked(move |_| {
            this.start_discovery();
        });

        let this = Rc::clone(self);
        add_button.connect_clicked(move |_| {
            this.show_manual_add_dialog();
        });

        let this = Rc::clone(self);
        empty_add_btn.connect_clicked(move |_| {
            this.show_manual_add_dialog();
        });

        let this = Rc::clone(self);
        self.reprobe_button.connect_clicked(move |_| {
            if let Some(idx) = *this.selected_index.borrow() {
                this.probe_printer_at(idx, true);
            }
        });

        let this = Rc::clone(self);
        self.remove_button.connect_clicked(move |_| {
            this.remove_selected_manual_printer();
        });

        let this = Rc::clone(self);
        error_retry_btn.connect_clicked(move |_| {
            if let Some(idx) = *this.selected_index.borrow() {
                this.probe_printer_at(idx, true);
            }
        });

        let this = Rc::clone(self);
        self.printer_list.connect_row_selected(move |_, row| {
            let Some(row) = row else {
                return;
            };
            let idx = row.index();
            if idx >= 0 {
                this.on_printer_selected(idx as usize);
            }
        });
    }

    fn wire_window_actions(self: &Rc<Self>) {
        let this = Rc::clone(self);
        self.action_print_pdf.connect_activate(move |_, _| {
            this.choose_and_print_pdf();
        });

        let this = Rc::clone(self);
        self.action_test_print.connect_activate(move |_, _| {
            this.trigger_test_print();
        });

        let this = Rc::clone(self);
        self.action_identify.connect_activate(move |_, _| {
            this.identify_selected_printer();
        });

        let this = Rc::clone(self);
        self.action_export_diag.connect_activate(move |_, _| {
            this.export_selected_diagnostics();
        });

        let this = Rc::clone(self);
        self.action_open_web.connect_activate(move |_, _| {
            this.open_selected_web_interface();
        });

        let this = Rc::clone(self);
        self.action_remove.connect_activate(move |_, _| {
            this.remove_selected_manual_printer();
        });
    }

    fn remove_selected_manual_printer(self: &Rc<Self>) {
        let uri = (*self.selected_index.borrow()).and_then(|idx| {
            let printers = self.printers.borrow();
            let entry = printers.get(idx)?;
            entry
                .discovered
                .is_manual
                .then(|| entry.discovered.uri.clone())
        });
        if let Some(uri) = uri {
            self.remove_manual_printer(&uri);
        }
    }

    fn open_selected_web_interface(&self) {
        let url = (*self.selected_index.borrow()).and_then(|idx| {
            let printers = self.printers.borrow();
            let entry = printers.get(idx)?;
            web_interface_url(&entry.discovered, entry.details.as_ref())
        });
        if let Some(url) = url {
            let launcher = gtk::UriLauncher::new(&url);
            launcher.launch(Some(&self.window), gio::Cancellable::NONE, |_| {});
        }
    }

    fn sync_printer_actions(&self) {
        let printing = *self.printing.borrow();
        let identifying = *self.identifying.borrow();
        let printers = self.printers.borrow();
        let entry = (*self.selected_index.borrow()).and_then(|idx| printers.get(idx));

        let Some(entry) = entry else {
            self.remove_button.set_visible(false);
            self.action_print_pdf.set_enabled(false);
            self.action_test_print.set_enabled(false);
            self.action_identify.set_enabled(false);
            self.action_export_diag.set_enabled(false);
            self.action_open_web.set_enabled(false);
            self.action_remove.set_enabled(false);
            return;
        };

        let details = entry.details.as_ref();
        let can_pdf = !printing && details.is_some_and(PrinterDetails::supports_pdf_printing);
        let can_test = !printing && details.is_some_and(cups::supports_driverless_raster);
        let can_identify = !printing
            && !identifying
            && details.is_some_and(|d| d.supports_identify_printer);
        let has_web = web_interface_url(&entry.discovered, details).is_some();
        let is_manual = entry.discovered.is_manual;

        self.remove_button.set_visible(is_manual);
        self.remove_button.set_sensitive(!printing);
        self.action_print_pdf.set_enabled(can_pdf);
        self.action_test_print.set_enabled(can_test);
        self.action_identify.set_enabled(can_identify);
        self.action_export_diag.set_enabled(true);
        self.action_open_web.set_enabled(has_web);
        self.action_remove.set_enabled(!printing && is_manual);
    }

    pub fn start_discovery(self: &Rc<Self>) {
        if *self.discovering.borrow() {
            return;
        }
        *self.discovering.borrow_mut() = true;
        self.refresh_button.set_sensitive(false);

        if self.printers.borrow().is_empty() {
            self.sidebar_stack.set_visible_child_name("scanning");
        }

        let this = Rc::clone(self);
        bg::spawn_once(
            move || cups::discover_printers(5000),
            move |result| {
                *this.discovering.borrow_mut() = false;
                this.refresh_button.set_sensitive(true);
                this.handle_discovery_result(result);
            },
        );
    }

    fn handle_discovery_result(
        self: &Rc<Self>,
        result: Result<Vec<DiscoveredPrinter>, cups::CupsError>,
    ) {
        match result {
            Ok(discovered) => {
                let prev_selected_uri = (*self.selected_index.borrow())
                    .and_then(|idx| self.printers.borrow().get(idx).map(|e| e.discovered.uri.clone()));

                let entries = merge_discovered_printers(&self.printers.borrow(), discovered);

                let preserved_idx = prev_selected_uri
                    .as_deref()
                    .and_then(|uri| entries.iter().position(|e| e.discovered.uri == uri));

                *self.printers.borrow_mut() = entries;
                self.rebuild_sidebar(preserved_idx);
            }
            Err(err) => {
                if self.printers.borrow().is_empty() {
                    self.sidebar_stack.set_visible_child_name("empty");
                    self.sync_printer_actions();
                    self.error_page.set_title(&tr("Network Discovery Error"));
                    self.error_page.set_description(Some(&err.message));
                    self.detail_stack.set_visible_child_name("error");
                } else {
                    let toast =
                        adw::Toast::new(&tr("Network discovery unavailable — showing saved printers."));
                    toast.set_timeout(4);
                    self.show_toast(toast);
                }
            }
        }
    }

    fn rebuild_sidebar(self: &Rc<Self>, preferred_idx: Option<usize>) {
        while let Some(row) = self.printer_list.row_at_index(0) {
            self.printer_list.remove(&row);
        }

        let printers = self.printers.borrow();
        if printers.is_empty() {
            drop(printers);
            self.cancel_active_probe();
            self.sidebar_stack.set_visible_child_name("empty");
            self.detail_stack.set_visible_child_name("placeholder");
            self.detail_page.set_title(&tr("Printer Details"));
            self.reprobe_button.set_visible(false);
            *self.overview_print_pdf_button.borrow_mut() = None;
            *self.overview_more_button.borrow_mut() = None;
            *self.selected_index.borrow_mut() = None;
            self.sync_printer_actions();
            self.split_view.set_show_content(false);
            return;
        }

        for entry in printers.iter() {
            let p = &entry.discovered;
            let subtitle = p
                .make_and_model
                .as_deref()
                .filter(|s| !s.eq_ignore_ascii_case(&p.name))
                .unwrap_or(&p.host);

            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&p.name))
                .subtitle(glib::markup_escape_text(subtitle))
                .build();

            let icon = gtk::Image::from_icon_name("io.github.marcomsousa.Imprint-symbolic");
            row.add_prefix(&icon);

            let proto_badge = gtk::Label::builder()
                .label(if p.is_ipps { "IPPS" } else { "IPP" })
                .valign(gtk::Align::Center)
                .css_classes(if p.is_ipps {
                    ["badge-pill", "badge-ipps"]
                } else {
                    ["badge-pill", "badge-ipp"]
                })
                .build();
            row.add_suffix(&proto_badge);

            if p.is_manual {
                let row_remove_btn = gtk::Button::builder()
                    .icon_name("user-trash-symbolic")
                    .tooltip_text(tr("Remove printer"))
                    .valign(gtk::Align::Center)
                    .css_classes(["flat"])
                    .build();
                let this = Rc::clone(self);
                let uri_owned = p.uri.clone();
                row_remove_btn.connect_clicked(move |_| {
                    this.remove_manual_printer(&uri_owned);
                });
                row.add_suffix(&row_remove_btn);
            }

            let right_click = gtk::GestureClick::builder()
                .button(gdk::BUTTON_SECONDARY)
                .build();
            let this = Rc::clone(self);
            let row_weak = row.downgrade();
            right_click.connect_pressed(move |_, _, x, y| {
                if let Some(row_widget) = row_weak.upgrade() {
                    let _ = this.show_sidebar_context_menu(&row_widget, x, y);
                }
            });
            row.add_controller(right_click);

            self.printer_list.append(&row);
        }

        let count = printers.len();
        drop(printers);
        self.sidebar_stack.set_visible_child_name("list");

        let target_idx = preferred_idx.map(|i| i.min(count - 1)).unwrap_or(0);
        if let Some(target_row) = self.printer_list.row_at_index(target_idx as i32) {
            self.printer_list.select_row(Some(&target_row));
        }
    }

    fn cancel_active_probe(&self) {
        self.probe_generation
            .set(self.probe_generation.get().wrapping_add(1));
        *self.probing_uri.borrow_mut() = None;
        self.reprobe_button.set_sensitive(true);
    }

    fn on_printer_selected(self: &Rc<Self>, idx: usize) {
        let len = self.printers.borrow().len();
        if idx >= len {
            return;
        }
        *self.selected_index.borrow_mut() = Some(idx);
        self.split_view.set_show_content(true);
        self.reprobe_button.set_visible(true);
        self.sync_printer_actions();

        let (name, cached_entry) = {
            let printers = self.printers.borrow();
            let entry = &printers[idx];
            (
                entry.discovered.name.clone(),
                entry
                    .details
                    .as_ref()
                    .map(|details| (entry.discovered.clone(), details.clone())),
            )
        };
        self.detail_page.set_title(&name);

        if let Some((discovered, details)) = cached_entry {
            self.cancel_active_probe();
            self.render_details(&discovered, &details);
        } else {
            self.probe_printer_at(idx, false);
        }
    }

    fn probe_printer_at(self: &Rc<Self>, idx: usize, force_refresh: bool) {
        let (discovered, cached_details) = {
            let printers = self.printers.borrow();
            let Some(entry) = printers.get(idx) else {
                return;
            };
            let cached = (!force_refresh).then(|| entry.details.clone()).flatten();
            (entry.discovered.clone(), cached)
        };
        if let Some(details) = cached_details {
            self.cancel_active_probe();
            self.render_details(&discovered, &details);
            return;
        }

        if self.probing_uri.borrow().as_deref() == Some(discovered.uri.as_str()) {
            self.detail_stack.set_visible_child_name("loading");
            self.reprobe_button.set_sensitive(false);
            return;
        }

        let generation = self.probe_generation.get().wrapping_add(1);
        self.probe_generation.set(generation);
        *self.probing_uri.borrow_mut() = Some(discovered.uri.clone());

        self.detail_stack.set_visible_child_name("loading");
        self.reprobe_button.set_sensitive(false);
        self.sync_printer_actions();

        let uri = discovered.uri.clone();
        let fallback = discovered.fallback_uri.clone();
        let this = Rc::clone(self);

        bg::spawn_once(
            move || cups::probe_printer(&uri, fallback.as_deref(), 5000),
            move |result| {
                let is_current = this.probe_generation.get() == generation;
                if is_current {
                    *this.probing_uri.borrow_mut() = None;
                    this.reprobe_button.set_sensitive(true);
                }
                let target_idx = this.printers.borrow().iter().position(|e| {
                    e.discovered.uri == discovered.uri
                        && e.discovered.is_manual == discovered.is_manual
                });
                match result {
                    Ok(details) => {
                        if let Some(current_idx) = target_idx {
                            if let Some(entry) = this.printers.borrow_mut().get_mut(current_idx) {
                                entry.details = Some(details.clone());
                            }
                            if is_current && *this.selected_index.borrow() == Some(current_idx) {
                                this.render_details(&discovered, &details);
                            }
                        }
                        if is_current
                            && let Some(pending_path) = this.pending_pdf.borrow_mut().take()
                        {
                            this.open_pdf_file(pending_path);
                        }
                    }
                    Err(err) => {
                        if is_current
                            && let Some(current_idx) = target_idx
                            && *this.selected_index.borrow() == Some(current_idx)
                        {
                            this.sync_printer_actions();
                            this.error_page.set_title(&tr("Could Not Reach Printer"));
                            this.error_page.set_description(Some(&tr_fmt(
                                "Failed querying {uri}:\n{error}",
                                &[("uri", &discovered.uri), ("error", &err.message)],
                            )));
                            this.detail_stack.set_visible_child_name("error");
                        }
                    }
                }
            },
        );
    }

    fn render_details(self: &Rc<Self>, discovered: &DiscoveredPrinter, details: &PrinterDetails) {
        let prefs = adw::PreferencesPage::new();

        // 1. Overview & Connection
        let overview_group = adw::PreferencesGroup::builder()
            .title(glib::markup_escape_text(&tr("Overview & Connection")))
            .build();

        let actions_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();

        let pdf_supported = details.supports_pdf_printing();
        let pdf_tip = if pdf_supported {
            tr("Open a PDF file with Print Preview and printer options")
        } else {
            tr("Printer does not advertise application/pdf, image/pwg-raster, or image/urf")
        };
        let pdf_btn_content = adw::ButtonContent::builder()
            .icon_name("document-print-symbolic")
            .label(tr("Print PDF…"))
            .build();
        let pdf_btn = gtk::Button::builder()
            .child(&pdf_btn_content)
            .action_name("win.print-pdf")
            .css_classes(["suggested-action"])
            .tooltip_text(pdf_tip)
            .build();

        let more_menu = build_printer_menu(false, discovered, Some(details));
        let more_btn = gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .menu_model(&more_menu)
            .tooltip_text(tr("More printer actions"))
            .build();

        actions_box.append(&pdf_btn);
        actions_box.append(&more_btn);
        overview_group.set_header_suffix(Some(&actions_box));
        *self.overview_print_pdf_button.borrow_mut() = Some(pdf_btn);
        *self.overview_more_button.borrow_mut() = Some(more_btn);

        let model = details
            .make_and_model
            .as_deref()
            .or(discovered.make_and_model.as_deref())
            .unwrap_or(&discovered.name);
        overview_group.add(&info_row(&tr("Model"), model, false));

        // Status row with pill badge
        let state_label = details.state.ui_label();
        let state_text = match details.state_reasons.as_deref() {
            Some(r) if r != "none" => format!("{state_label} ({r})"),
            _ => state_label.clone(),
        };
        let status_row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&tr("Status")))
            .subtitle(glib::markup_escape_text(&state_text))
            .subtitle_lines(0)
            .build();
        let state_badge = gtk::Label::builder()
            .label(&state_label)
            .valign(gtk::Align::Center)
            .css_classes(match details.state {
                PrinterState::Idle => ["badge-pill", "badge-idle"],
                PrinterState::Processing => ["badge-pill", "badge-busy"],
                PrinterState::Stopped => ["badge-pill", "badge-stopped"],
                PrinterState::Unknown(_) => ["badge-pill", "badge-ipp"],
            })
            .build();
        status_row.add_suffix(&state_badge);
        overview_group.add(&status_row);

        overview_group.add(&info_row(&tr("Active IPP URI"), &details.active_uri, true));
        overview_group.add(&info_row(&tr("Resolved IP Address"), &details.resolved_ip, true));

        if discovered.is_manual {
            overview_group.add(&info_row(&tr("Connection Source"), &tr("Added manually"), false));
        }

        if let Some(fw) = details.firmware.as_deref() {
            overview_group.add(&info_row(&tr("Firmware"), fw, true));
        }
        if let Some(loc) = details.location.as_deref().or(discovered.location.as_deref()) {
            overview_group.add(&info_row(&tr("Location"), loc, false));
        }

        if let Some(web_url) = details
            .supply_info_uri
            .as_deref()
            .or(discovered.admin_url.as_deref())
            .or(details.more_info_uri.as_deref())
        {
            let web_row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&tr("Printer Web Interface")))
                .subtitle(glib::markup_escape_text(web_url))
                .subtitle_lines(0)
                .activatable(true)
                .build();
            web_row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
            let url_owned = web_url.to_string();
            let win_clone = self.window.clone();
            web_row.connect_activated(move |_| {
                let launcher = gtk::UriLauncher::new(&url_owned);
                launcher.launch(Some(&win_clone), gio::Cancellable::NONE, |_| {});
            });
            overview_group.add(&web_row);
        }

        prefs.add(&overview_group);

        // 2. Ink & Toner Levels
        if !details.markers.is_empty() {
            let markers_group = adw::PreferencesGroup::builder()
                .title(glib::markup_escape_text(&tr("Ink & Toner Levels")))
                .description(glib::markup_escape_text(&tr(
                    "Estimated levels reported by the printer over IPP",
                )))
                .build();

            for marker in &details.markers {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&marker.name))
                    .build();

                let swatch = create_color_swatch(marker.sanitized_hex_color());
                row.add_prefix(&swatch);

                let right_box = gtk::Box::builder()
                    .orientation(gtk::Orientation::Horizontal)
                    .spacing(10)
                    .valign(gtk::Align::Center)
                    .build();

                if marker.level >= 0 {
                    let level_bar = gtk::LevelBar::for_interval(0.0, 1.0);
                    level_bar.set_value(marker.fraction());
                    level_bar.set_width_request(110);
                    level_bar.set_valign(gtk::Align::Center);
                    if marker.is_low() {
                        level_bar.add_css_class("low-ink-bar");
                    }
                    right_box.append(&level_bar);

                    let pct_text = if marker.is_low() {
                        tr_fmt("{level}% (Low)", &[("level", &marker.level.to_string())])
                    } else {
                        format!("{}%", marker.level)
                    };
                    let pct_label = gtk::Label::builder()
                        .label(&pct_text)
                        .width_chars(9)
                        .xalign(1.0)
                        .build();
                    if marker.is_low() {
                        pct_label.add_css_class("warning");
                    } else {
                        pct_label.add_css_class("dim-label");
                    }
                    right_box.append(&pct_label);
                } else {
                    let unknown_label = gtk::Label::builder()
                        .label(tr("Unknown"))
                        .css_classes(["dim-label"])
                        .build();
                    right_box.append(&unknown_label);
                }

                row.add_suffix(&right_box);
                markers_group.add(&row);
            }

            prefs.add(&markers_group);
        }

        // 3. IPP Capabilities
        let caps_group = adw::PreferencesGroup::builder()
            .title(glib::markup_escape_text(&tr("IPP Driverless Capabilities")))
            .description(glib::markup_escape_text(&tr(
                "Attributes exposed natively via Get-Printer-Attributes (no PPD)",
            )))
            .build();

        caps_group.add(&info_row(
            &tr("Direct Print Path"),
            &best_raster_capability_ui(details),
            false,
        ));

        if let Some(formats) = details.document_formats.as_deref() {
            caps_group.add(&info_row(&tr("Document Formats"), formats, true));
        }
        if let Some(pwg_res) = details.pwg_resolutions.as_deref() {
            caps_group.add(&info_row(&tr("PWG Raster Resolutions"), pwg_res, true));
        }
        if let Some(res) = details.printer_resolutions.as_deref() {
            caps_group.add(&info_row(&tr("Engine Resolutions"), res, true));
        }
        if let Some(urf) = details.urf_supported.as_deref() {
            caps_group.add(&info_row(&tr("URF (Apple Raster) Flags"), urf, true));
        }
        if let Some(colors) = details.color_modes.as_deref() {
            let color_text = match details.color_mode_default.as_deref() {
                Some(def) => tr_fmt("{modes} (default: {default})", &[("modes", colors), ("default", def)]),
                None => colors.to_string(),
            };
            caps_group.add(&info_row(&tr("Color Modes"), &color_text, false));
        }
        if let Some(sides) = details.sides_supported.as_deref() {
            caps_group.add(&info_row(&tr("Two-Sided / Duplex"), sides, false));
        }
        if let Some(qualities) = details.print_qualities.as_deref() {
            caps_group.add(&info_row(&tr("Print Qualities"), qualities, false));
        }
        if let Some(media) = details.media_types.as_deref() {
            caps_group.add(&info_row(&tr("Media Types"), media, false));
        }
        let media_sources = details.supported_media_sources();
        if !media_sources.is_empty() {
            let tray_labels: Vec<String> = media_sources
                .iter()
                .map(|s| cups::friendly_media_source_ui_label(s))
                .collect();
            caps_group.add(&info_row(&tr("Paper Trays"), &tray_labels.join(", "), false));
        }
        if details.supports_borderless {
            caps_group.add(&info_row(&tr("Borderless"), &tr("Supported"), false));
        }

        prefs.add(&caps_group);

        self.detail_container.set_child(Some(&prefs));
        self.detail_stack.set_visible_child_name("details");
        self.sync_printer_actions();
    }

    pub fn choose_and_print_pdf(self: &Rc<Self>) {
        let pdf_filter = gtk::FileFilter::new();
        pdf_filter.set_name(Some(&tr("PDF Documents")));
        pdf_filter.add_mime_type("application/pdf");
        pdf_filter.add_pattern("*.pdf");

        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&pdf_filter);

        let dialog = gtk::FileDialog::builder()
            .title(tr("Print PDF Document"))
            .accept_label(tr("Preview & Print"))
            .modal(true)
            .filters(&filters)
            .default_filter(&pdf_filter)
            .build();

        let this = Rc::clone(self);
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(path) = file.path()
            {
                this.open_pdf_file(path);
            }
        });
    }

    pub fn open_pdf_file(self: &Rc<Self>, path: PathBuf) {
        let selected = *self.selected_index.borrow();
        let printers_guard = self.printers.borrow();

        let mut printable = Vec::new();
        let mut initial_pos = 0usize;
        for (idx, entry) in printers_guard.iter().enumerate() {
            if let Some(details) = &entry.details
                && details.supports_pdf_printing()
            {
                if Some(idx) == selected {
                    initial_pos = printable.len();
                }
                printable.push(PrintablePrinter {
                    discovered: entry.discovered.clone(),
                    details: details.clone(),
                });
            }
        }
        let has_any_discovered = !printers_guard.is_empty();
        drop(printers_guard);

        if printable.is_empty() {
            if *self.discovering.borrow() || has_any_discovered {
                *self.pending_pdf.borrow_mut() = Some(path);
                let toast = adw::Toast::new(&tr("Waiting for printer capabilities before opening PDF…"));
                toast.set_timeout(3);
                self.show_toast(toast);
            } else {
                let toast = adw::Toast::new(&tr("Discover or add a PDF-capable IPP printer first."));
                toast.set_timeout(4);
                self.show_toast(toast);
            }
            return;
        }

        print_dialog::show_print_dialog(
            &self.window,
            &self.toast_overlay,
            path,
            printable,
            initial_pos,
        );
    }

    fn wire_drop_target(self: &Rc<Self>) {
        let target = gtk::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
        let this = Rc::clone(self);
        target.connect_drop(move |_, value, _, _| {
            let Ok(file) = value.get::<gio::File>() else {
                return false;
            };
            let Some(path) = file.path() else {
                return false;
            };
            let is_pdf = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            if !is_pdf {
                let toast = adw::Toast::new(&tr("Drop a .pdf file to preview and print."));
                toast.set_timeout(3);
                this.show_toast(toast);
                return false;
            }
            this.open_pdf_file(path);
            true
        });
        self.toast_overlay.add_controller(target);
    }

    fn confirm_test_print(self: &Rc<Self>, idx: usize) {
        if *self.printing.borrow() {
            return;
        }
        let (printer_name, active_uri) = {
            let printers = self.printers.borrow();
            let Some(entry) = printers.get(idx) else {
                return;
            };
            let Some(details) = &entry.details else {
                return;
            };
            if !cups::supports_driverless_raster(details) {
                return;
            }
            let name = details
                .make_and_model
                .as_deref()
                .unwrap_or(&entry.discovered.name)
                .to_string();
            (name, details.active_uri.clone())
        };

        let dialog = adw::AlertDialog::builder()
            .heading(tr("Print Test Page?"))
            .body(tr_fmt(
                "Send a single-page driverless IPP diagnostic sheet to {printer} ({uri})?",
                &[("printer", &printer_name), ("uri", &active_uri)],
            ))
            .build();
        dialog.add_response("cancel", &tr("Cancel"));
        dialog.add_response("print", &tr("Print Test Page"));
        dialog.set_response_appearance("print", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("print"));
        dialog.set_close_response("cancel");

        let this = Rc::clone(self);
        dialog.choose(Some(&self.window), gio::Cancellable::NONE, move |resp| {
            if resp == "print" {
                this.start_test_print(idx);
            }
        });
    }

    fn start_test_print(self: &Rc<Self>, idx: usize) {
        if *self.printing.borrow() {
            return;
        }
        let (printer_name, active_uri, fallback_uri, details) = {
            let printers = self.printers.borrow();
            let Some(entry) = printers.get(idx) else {
                return;
            };
            let Some(details) = entry.details.clone() else {
                return;
            };
            let name = details
                .make_and_model
                .as_deref()
                .unwrap_or(&entry.discovered.name)
                .to_string();
            (
                name,
                details.active_uri.clone(),
                entry.discovered.fallback_uri.clone(),
                details,
            )
        };

        *self.printing.borrow_mut() = true;
        self.sync_printer_actions();

        let sending_toast = adw::Toast::new(&tr_fmt(
            "Sending test page to {printer}…",
            &[("printer", &printer_name)],
        ));
        sending_toast.set_timeout(3);
        self.show_toast(sending_toast);

        let dry_run = crate::test_page::is_env_dry_run();
        let this = Rc::clone(self);
        bg::spawn_once(
            move || {
                crate::test_page::print_test_page(
                    &active_uri,
                    fallback_uri.as_deref(),
                    Some(&details),
                    &printer_name,
                    dry_run,
                    None,
                )
            },
            move |result| {
                this.finish_test_print();
                match result {
                    Ok(res) => {
                        let dpi_str = res.raster_config.xdpi.to_string();
                        let msg = if dry_run {
                            tr_fmt(
                                "Test page dry-run OK ({format} {dpi} dpi · no job sent)",
                                &[("format", &res.document_format), ("dpi", &dpi_str)],
                            )
                        } else {
                            let job_str = res.job_id.to_string();
                            tr_fmt(
                                "Test page sent (Job #{job} · {format} {dpi} dpi)",
                                &[
                                    ("job", &job_str),
                                    ("format", &res.document_format),
                                    ("dpi", &dpi_str),
                                ],
                            )
                        };
                        let toast = adw::Toast::new(&msg);
                        toast.set_timeout(6);
                        this.show_toast(toast);
                    }
                    Err(err) => {
                        let err_dialog = adw::AlertDialog::builder()
                            .heading(tr("Test Print Failed"))
                            .body(&err.message)
                            .build();
                        err_dialog.add_response("close", &tr("OK"));
                        err_dialog.set_default_response(Some("close"));
                        err_dialog.set_close_response("close");
                        err_dialog.present(Some(&this.window));
                    }
                }
            },
        );
    }

    fn finish_test_print(&self) {
        *self.printing.borrow_mut() = false;
        self.sync_printer_actions();
    }

    fn show_sidebar_context_menu(
        self: &Rc<Self>,
        row: &adw::ActionRow,
        x: f64,
        y: f64,
    ) -> Option<gtk::PopoverMenu> {
        self.printer_list.select_row(Some(row));
        let idx = row.index();
        if idx < 0 {
            return None;
        }
        let menu = {
            let printers = self.printers.borrow();
            let entry = printers.get(idx as usize)?;
            build_printer_menu(true, &entry.discovered, entry.details.as_ref())
        };

        let (px, py) = row
            .compute_point(
                &self.sidebar_stack,
                &gtk::graphene::Point::new(x as f32, y as f32),
            )
            .map_or((x as i32, y as i32), |pt| (pt.x() as i32, pt.y() as i32));

        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.set_has_arrow(false);
        popover.set_halign(gtk::Align::Start);
        popover.set_parent(&self.sidebar_stack);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(px, py, 1, 1)));
        let popover_weak = popover.downgrade();
        popover.connect_closed(move |_| {
            let pop_w = popover_weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(p) = pop_w.upgrade() {
                    p.unparent();
                }
            });
        });
        popover.popup();
        Some(popover)
    }

    fn identify_selected_printer(self: &Rc<Self>) {
        if *self.printing.borrow() || *self.identifying.borrow() {
            return;
        }
        let Some(idx) = *self.selected_index.borrow() else {
            return;
        };
        let (printer_name, active_uri, fallback_uri, action) = {
            let printers = self.printers.borrow();
            let Some(entry) = printers.get(idx) else {
                return;
            };
            let Some(details) = entry.details.as_ref() else {
                return;
            };
            if !details.supports_identify_printer {
                return;
            }
            let name = details
                .make_and_model
                .as_deref()
                .unwrap_or(&entry.discovered.name)
                .to_string();
            (
                name,
                details.active_uri.clone(),
                entry.discovered.fallback_uri.clone(),
                details.preferred_identify_action(),
            )
        };

        if crate::test_page::is_env_dry_run() {
            let toast = adw::Toast::new(&tr_fmt(
                "Identify signal dry-run OK ({printer} · not sent)",
                &[("printer", &printer_name)],
            ));
            toast.set_timeout(4);
            self.show_toast(toast);
            return;
        }

        *self.identifying.borrow_mut() = true;
        self.sync_printer_actions();

        let this = Rc::clone(self);
        bg::spawn_once(
            move || {
                cups::identify_printer(
                    &active_uri,
                    fallback_uri.as_deref(),
                    5000,
                    action.as_deref(),
                    Some("Imprint"),
                )
            },
            move |result| {
                *this.identifying.borrow_mut() = false;
                this.sync_printer_actions();
                match result {
                    Ok(()) => {
                        let toast = adw::Toast::new(&tr_fmt(
                            "Identify signal sent to {printer}.",
                            &[("printer", &printer_name)],
                        ));
                        toast.set_timeout(4);
                        this.show_toast(toast);
                    }
                    Err(err) => {
                        let err_dialog = adw::AlertDialog::builder()
                            .heading(tr("Could Not Identify Printer"))
                            .body(&err.message)
                            .build();
                        err_dialog.add_response("close", &tr("OK"));
                        err_dialog.set_default_response(Some("close"));
                        err_dialog.set_close_response("close");
                        err_dialog.present(Some(&this.window));
                    }
                }
            },
        );
    }

    fn export_selected_diagnostics(self: &Rc<Self>) {
        let Some(idx) = *self.selected_index.borrow() else {
            return;
        };
        let (report, filename) = {
            let printers = self.printers.borrow();
            let Some(entry) = printers.get(idx) else {
                return;
            };
            let details = entry.details.as_ref();
            (
                diagnostics::format_redacted_report(&entry.discovered, details),
                diagnostics::suggested_filename(&entry.discovered, details),
            )
        };

        let txt_filter = gtk::FileFilter::new();
        txt_filter.set_name(Some(&tr("Text Documents")));
        txt_filter.add_mime_type("text/plain");
        txt_filter.add_pattern("*.txt");

        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&txt_filter);

        let dialog = gtk::FileDialog::builder()
            .title(tr("Export Printer Diagnostics"))
            .initial_name(&filename)
            .modal(true)
            .filters(&filters)
            .default_filter(&txt_filter)
            .build();

        let this = Rc::clone(self);
        dialog.save(Some(&self.window), gio::Cancellable::NONE, move |result| {
            let Ok(file) = result else {
                return;
            };
            match file.replace_contents(
                report.as_bytes(),
                None,
                false,
                gio::FileCreateFlags::REPLACE_DESTINATION,
                gio::Cancellable::NONE,
            ) {
                Ok(_) => {
                    let toast =
                        adw::Toast::new(&tr("Diagnostics saved (sensitive details redacted)."));
                    toast.set_timeout(4);
                    this.show_toast(toast);
                }
                Err(err) => {
                    let err_dialog = adw::AlertDialog::builder()
                        .heading(tr("Could Not Export Diagnostics"))
                        .body(err.message())
                        .build();
                    err_dialog.add_response("close", &tr("OK"));
                    err_dialog.set_default_response(Some("close"));
                    err_dialog.set_close_response("close");
                    err_dialog.present(Some(&this.window));
                }
            }
        });
    }

    fn show_manual_add_dialog(self: &Rc<Self>) {
        let dialog = adw::Dialog::builder()
            .title(tr("Add Printer by IP or URI"))
            .content_width(420)
            .build();

        let header = adw::HeaderBar::new();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(20)
            .margin_start(20)
            .margin_end(20)
            .build();

        let desc = gtk::Label::builder()
            .label(tr("Enter a printer IP address, hostname, or full ipp:// / ipps:// URI (e.g. 192.168.1.50 or ipps://printer.local:631/ipp/print)."))
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build();

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();

        let entry = adw::EntryRow::builder()
            .title(tr("IP Address or URI"))
            .activates_default(true)
            .build();
        list.append(&entry);

        let err_label = gtk::Label::builder()
            .visible(false)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["error"])
            .build();

        let spinner = adw::Spinner::new();
        spinner.set_visible(false);

        let connect_btn = gtk::Button::builder()
            .label(tr("Connect & Inspect"))
            .css_classes(["suggested-action", "pill"])
            .halign(gtk::Align::End)
            .build();

        let footer_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .halign(gtk::Align::End)
            .build();
        footer_box.append(&spinner);
        footer_box.append(&connect_btn);

        content.append(&desc);
        content.append(&list);
        content.append(&err_label);
        content.append(&footer_box);

        toolbar.set_content(Some(&content));
        dialog.set_child(Some(&toolbar));

        let this = Rc::clone(self);
        let dialog_weak = dialog.downgrade();
        let entry_clone = entry.clone();
        let err_clone = err_label.clone();
        let spinner_clone = spinner.clone();
        let btn_clone = connect_btn.clone();

        let trigger_connect = Rc::new(move || {
            let raw_input = entry_clone.text().to_string();
            let (uri, fallback, host) = match normalize_manual_uri(&raw_input) {
                Ok(v) => v,
                Err(e) => {
                    err_clone.set_label(&e.message);
                    err_clone.set_visible(true);
                    return;
                }
            };

            err_clone.set_visible(false);
            btn_clone.set_sensitive(false);
            entry_clone.set_sensitive(false);
            spinner_clone.set_visible(true);

            let uri_bg = uri.clone();
            let fallback_bg = fallback.clone();
            let this_inner = Rc::clone(&this);
            let dialog_w = dialog_weak.clone();
            let err_c = err_clone.clone();
            let spin_c = spinner_clone.clone();
            let btn_c = btn_clone.clone();
            let entry_c = entry_clone.clone();
            let host_c = host.clone();

            bg::spawn_once(
                move || cups::probe_printer(&uri_bg, fallback_bg.as_deref(), 5000),
                move |result| match result {
                    Ok(details) => {
                        let display_name = details
                            .make_and_model
                            .clone()
                            .or_else(|| details.name.clone())
                            .unwrap_or_else(|| host_c.clone());
                        let is_ipps = details.active_uri.starts_with("ipps://");
                        let (parsed_host, parsed_port, parsed_resource) =
                            cups::parse_ipp_uri_parts(&details.active_uri);
                        let host = if parsed_host.is_empty() {
                            host_c.clone()
                        } else {
                            parsed_host
                        };
                        let discovered = DiscoveredPrinter {
                            name: display_name,
                            uri: details.active_uri.clone(),
                            fallback_uri: fallback.clone(),
                            host,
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

                        this_inner.add_or_select_manual_printer(discovered, details);
                        if let Some(d) = dialog_w.upgrade() {
                            d.close();
                        }
                    }
                    Err(e) => {
                        spin_c.set_visible(false);
                        btn_c.set_sensitive(true);
                        entry_c.set_sensitive(true);
                        err_c.set_label(&e.message);
                        err_c.set_visible(true);
                    }
                },
            );
        });

        let trigger_btn = Rc::clone(&trigger_connect);
        connect_btn.connect_clicked(move |_| {
            trigger_btn();
        });
        entry.connect_entry_activated(move |_| {
            trigger_connect();
        });

        dialog.present(Some(&self.window));
    }

    fn add_or_select_manual_printer(
        self: &Rc<Self>,
        discovered: DiscoveredPrinter,
        details: PrinterDetails,
    ) {
        let existing_idx = {
            let mut list = self.printers.borrow_mut();
            let pos = list.iter().position(|e| {
                e.discovered.uri == discovered.uri
                    || (e.discovered.uuid.is_some() && e.discovered.uuid == discovered.uuid)
            });
            if let Some(i) = pos {
                list[i].details = Some(details);
                Some(i)
            } else {
                list.push(PrinterEntry {
                    discovered,
                    details: Some(details),
                });
                None
            }
        };

        let target_idx = existing_idx.unwrap_or_else(|| self.printers.borrow().len().saturating_sub(1));
        self.persist_manual_printers();
        self.rebuild_sidebar(Some(target_idx));
    }

    fn remove_manual_printer(self: &Rc<Self>, uri: &str) {
        if *self.printing.borrow() {
            let is_selected_target = (*self.selected_index.borrow())
                .and_then(|idx| self.printers.borrow().get(idx).map(|e| e.discovered.uri == uri))
                .unwrap_or(false);
            if is_selected_target {
                let toast = adw::Toast::new(&tr(
                    "Wait for the current print job to finish before removing this printer.",
                ));
                toast.set_timeout(3);
                self.show_toast(toast);
                return;
            }
        }

        let removed = remove_manual_entry(&mut self.printers.borrow_mut(), uri);
        let Some((removed_idx, removed_entry)) = removed else {
            return;
        };

        self.persist_manual_printers();
        let prev_selected = *self.selected_index.borrow();
        let new_len = self.printers.borrow().len();
        let next_sel = next_selection_after_removal(prev_selected, removed_idx, new_len);
        self.rebuild_sidebar(next_sel);

        let toast = adw::Toast::builder()
            .title(tr_fmt(
                "Removed {printer}",
                &[("printer", &removed_entry.discovered.name)],
            ))
            .timeout(5)
            .button_label(tr("Undo"))
            .build();

        let undo_state = Rc::new(RefCell::new(Some((removed_idx, removed_entry))));
        let this = Rc::clone(self);
        toast.connect_button_clicked(move |_| {
            let Some((orig_idx, entry)) = undo_state.borrow_mut().take() else {
                return;
            };
            let restored_idx =
                restore_manual_entry(&mut this.printers.borrow_mut(), orig_idx, entry);
            this.persist_manual_printers();
            this.rebuild_sidebar(Some(restored_idx));
        });

        self.show_toast(toast);
    }
}

pub fn register_app_actions(app: &adw::Application, imprint_win: &Rc<ImprintWindow>) {
    let win_ref = imprint_win.window.clone();
    let about_action = gio::SimpleAction::new("about", None);
    about_action.connect_activate(move |_, _| {
        show_about_dialog(&win_ref);
    });
    app.add_action(&about_action);

    let win_for_refresh = Rc::clone(imprint_win);
    let refresh_action = gio::SimpleAction::new("refresh", None);
    refresh_action.connect_activate(move |_, _| {
        win_for_refresh.start_discovery();
    });
    app.add_action(&refresh_action);
    app.set_accels_for_action("app.refresh", &["<Primary>r", "F5"]);

    let win_for_pdf = Rc::clone(imprint_win);
    let open_pdf_action = gio::SimpleAction::new("open-pdf", None);
    open_pdf_action.connect_activate(move |_, _| {
        win_for_pdf.choose_and_print_pdf();
    });
    app.add_action(&open_pdf_action);
    app.set_accels_for_action("app.open-pdf", &["<Primary>o", "<Primary>p"]);

    let win_for_add = Rc::clone(imprint_win);
    let add_printer_action = gio::SimpleAction::new("add-printer", None);
    add_printer_action.connect_activate(move |_, _| {
        win_for_add.open_manual_add_dialog();
    });
    app.add_action(&add_printer_action);
    app.set_accels_for_action("app.add-printer", &["<Primary>n"]);

    let win_for_test = Rc::clone(imprint_win);
    let test_print_action = gio::SimpleAction::new("test-print", None);
    test_print_action.connect_activate(move |_, _| {
        win_for_test.trigger_test_print();
    });
    app.add_action(&test_print_action);
    app.set_accels_for_action("app.test-print", &["<Primary>t"]);

    let win_for_shortcuts = imprint_win.window.clone();
    let shortcuts_action = gio::SimpleAction::new("shortcuts", None);
    shortcuts_action.connect_activate(move |_, _| {
        show_shortcuts_dialog(&win_for_shortcuts);
    });
    app.add_action(&shortcuts_action);
    app.set_accels_for_action("app.shortcuts", &["<Primary>question"]);

    let app_for_quit = app.clone();
    let quit_action = gio::SimpleAction::new("quit", None);
    quit_action.connect_activate(move |_, _| {
        app_for_quit.quit();
    });
    app.add_action(&quit_action);
    app.set_accels_for_action("app.quit", &["<Primary>q"]);
}

#[doc(hidden)]
pub fn menu_actions(menu: &gio::Menu) -> Vec<String> {
    let mut actions = Vec::new();
    for i in 0..menu.n_items() {
        if let Some(val) = menu.item_attribute_value(i, "action", None)
            && let Some(act) = val.str()
        {
            actions.push(act.to_string());
        }
        if let Some(link) = menu.item_link(i, gio::MENU_LINK_SECTION)
            && let Ok(sub) = link.downcast::<gio::Menu>()
        {
            actions.extend(menu_actions(&sub));
        }
    }
    actions
}

fn web_interface_url(
    discovered: &DiscoveredPrinter,
    details: Option<&PrinterDetails>,
) -> Option<String> {
    details
        .and_then(|d| d.supply_info_uri.as_deref())
        .or(discovered.admin_url.as_deref())
        .or_else(|| details.and_then(|d| d.more_info_uri.as_deref()))
        .map(str::to_string)
}

fn build_printer_menu(
    include_print_pdf: bool,
    discovered: &DiscoveredPrinter,
    details: Option<&PrinterDetails>,
) -> gio::Menu {
    let menu = gio::Menu::new();

    let primary = gio::Menu::new();
    if include_print_pdf {
        primary.append(Some(&tr("Print PDF…")), Some("win.print-pdf"));
    }
    primary.append(Some(&tr("Test Print")), Some("win.test-print"));
    if details.is_some_and(|d| d.supports_identify_printer) {
        primary.append(Some(&tr("Identify Printer")), Some("win.identify-printer"));
    }
    primary.append(
        Some(&tr("Export Diagnostics…")),
        Some("win.export-diagnostics"),
    );
    menu.append_section(None, &primary);

    let secondary = gio::Menu::new();
    if web_interface_url(discovered, details).is_some() {
        secondary.append(Some(&tr("Open Web Interface")), Some("win.open-web-ui"));
    }
    if discovered.is_manual {
        secondary.append(Some(&tr("Remove Printer")), Some("win.remove-printer"));
    }
    if secondary.n_items() > 0 {
        menu.append_section(None, &secondary);
    }

    menu
}

fn remove_manual_entry(printers: &mut Vec<PrinterEntry>, uri: &str) -> Option<(usize, PrinterEntry)> {
    let pos = printers
        .iter()
        .position(|entry| entry.discovered.is_manual && entry.discovered.uri == uri)?;
    Some((pos, printers.remove(pos)))
}

fn restore_manual_entry(
    printers: &mut Vec<PrinterEntry>,
    index: usize,
    entry: PrinterEntry,
) -> usize {
    if let Some(existing) = printers.iter().position(|e| {
        e.discovered.uri == entry.discovered.uri
            || (e.discovered.uuid.is_some() && e.discovered.uuid == entry.discovered.uuid)
    }) {
        return existing;
    }
    let insert_at = index.min(printers.len());
    printers.insert(insert_at, entry);
    insert_at
}

fn next_selection_after_removal(
    selected: Option<usize>,
    removed_idx: usize,
    new_len: usize,
) -> Option<usize> {
    if new_len == 0 {
        return None;
    }
    match selected {
        Some(sel) if sel == removed_idx => Some(removed_idx.min(new_len - 1)),
        Some(sel) if sel > removed_idx => Some(sel - 1),
        Some(sel) => Some(sel),
        None => None,
    }
}

fn info_row(title: &str, value: &str, monospace: bool) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(title))
        .subtitle(glib::markup_escape_text(value))
        .title_lines(0)
        .subtitle_lines(0)
        .subtitle_selectable(true)
        .build();
    row.add_css_class("property");
    if monospace {
        row.add_css_class("property-mono");
    }
    row
}

fn create_color_swatch(hex_color: &str) -> gtk::DrawingArea {
    let rgba = gdk::RGBA::parse(hex_color).unwrap_or_else(|_| gdk::RGBA::new(0.47, 0.46, 0.48, 1.0));
    let area = gtk::DrawingArea::builder()
        .content_width(14)
        .content_height(14)
        .valign(gtk::Align::Center)
        .build();

    area.set_draw_func(move |_, cr, width, height| {
        let cx = width as f64 / 2.0;
        let cy = height as f64 / 2.0;
        let r = (width.min(height) as f64 / 2.0) - 1.0;

        cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(
            rgba.red() as f64,
            rgba.green() as f64,
            rgba.blue() as f64,
            rgba.alpha() as f64,
        );
        let _ = cr.fill_preserve();

        cr.set_line_width(1.0);
        cr.set_source_rgba(0.5, 0.5, 0.5, 0.45);
        let _ = cr.stroke();
    });

    area
}

pub fn show_shortcuts_dialog(parent: &adw::ApplicationWindow) {
    let dialog = adw::ShortcutsDialog::new();

    let general = adw::ShortcutsSection::new(Some(&tr("General")));
    general.add(adw::ShortcutsItem::from_action(
        &tr("Scan network for printers"),
        "app.refresh",
    ));
    general.add(adw::ShortcutsItem::from_action(
        &tr("Open & print PDF"),
        "app.open-pdf",
    ));
    general.add(adw::ShortcutsItem::from_action(
        &tr("Add printer by IP or URI"),
        "app.add-printer",
    ));
    general.add(adw::ShortcutsItem::from_action(
        &tr("Print test page"),
        "app.test-print",
    ));
    general.add(adw::ShortcutsItem::from_action(
        &tr("Keyboard shortcuts"),
        "app.shortcuts",
    ));
    general.add(adw::ShortcutsItem::from_action(&tr("Quit"), "app.quit"));
    dialog.add(general);

    let preview = adw::ShortcutsSection::new(Some(&tr("Print Preview")));
    preview.add(adw::ShortcutsItem::new(&tr("Previous page"), "Page_Up Left"));
    preview.add(adw::ShortcutsItem::new(&tr("Next page"), "Page_Down Right"));
    preview.add(adw::ShortcutsItem::new(
        &tr("Zoom in"),
        "<Control>plus <Control>equal",
    ));
    preview.add(adw::ShortcutsItem::new(&tr("Zoom out"), "<Control>minus"));
    preview.add(adw::ShortcutsItem::new(
        &tr("Fit page to window"),
        "<Control>0",
    ));
    preview.add(adw::ShortcutsItem::new(
        &tr("Print document"),
        "<Control>Return",
    ));
    preview.add(adw::ShortcutsItem::new(&tr("Close preview"), "Escape"));
    dialog.add(preview);

    dialog.present(Some(parent));
}

pub fn show_about_dialog(parent: &adw::ApplicationWindow) {
    let ver = cups::cups_version();
    let about = adw::AboutDialog::builder()
        .application_name("Imprint")
        .application_icon(APP_ID)
        .developer_name("Marco Sousa")
        .version(env!("CARGO_PKG_VERSION"))
        .website("https://github.com/marcomsousa/imprint")
        .issue_url("https://github.com/marcomsousa/imprint/issues")
        .license_type(gtk::License::Gpl30)
        .comments(tr_fmt(
            "Direct IPP network printer discovery and printing powered by libcups {version}.",
            &[("version", &ver)],
        ))
        .build();
    about.present(Some(parent));
}

pub fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(
        "
        .badge-pill {
            font-size: 0.78em;
            font-weight: 700;
            padding: 2px 8px;
            border-radius: 999px;
        }
        .badge-ipps {
            background-color: alpha(@accent_bg_color, 0.18);
            color: @accent_color;
        }
        .badge-ipp {
            background-color: alpha(@window_fg_color, 0.10);
            color: @window_fg_color;
        }
        .badge-idle {
            background-color: alpha(@success_color, 0.18);
            color: @success_color;
        }
        .badge-busy {
            background-color: alpha(@accent_bg_color, 0.18);
            color: @accent_color;
        }
        .badge-stopped {
            background-color: alpha(@error_color, 0.18);
            color: @error_color;
        }
        .low-ink-bar trough block.filled {
            background-color: @warning_color;
        }
        .property-mono label.subtitle {
            font-family: monospace;
            font-size: 0.92em;
        }
        .preview-canvas {
            background-color: alpha(@window_fg_color, 0.05);
        }
        .preview-sheet {
            background-color: #ffffff;
            border-radius: 4px;
            border: 1px solid alpha(@window_fg_color, 0.16);
            box-shadow: 0 4px 16px rgba(0, 0, 0, 0.16);
        }
        ",
    );

    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_entry(name: &str, uri: &str, is_manual: bool, uuid: Option<&str>) -> PrinterEntry {
        PrinterEntry {
            discovered: DiscoveredPrinter {
                name: name.to_string(),
                uri: uri.to_string(),
                fallback_uri: None,
                host: "192.168.1.10".to_string(),
                port: 631,
                resource: "/ipp/print".to_string(),
                make_and_model: Some(name.to_string()),
                uuid: uuid.map(str::to_string),
                location: None,
                admin_url: None,
                pdl: None,
                supports_color: true,
                supports_duplex: true,
                is_ipps: uri.starts_with("ipps://"),
                is_manual,
            },
            details: None,
        }
    }

    #[test]
    fn test_remove_manual_entry_only_removes_manual() {
        let mut list = vec![
            mock_entry("Discovered", "ipps://192.168.1.10:631/ipp/print", false, Some("u1")),
            mock_entry("Manual A", "ipps://192.168.1.20:631/ipp/print", true, Some("u2")),
            mock_entry("Manual B", "ipp://192.168.1.30:631/ipp/print", true, None),
        ];

        assert!(remove_manual_entry(&mut list, "ipps://192.168.1.10:631/ipp/print").is_none());
        assert_eq!(list.len(), 3);

        let removed = remove_manual_entry(&mut list, "ipps://192.168.1.20:631/ipp/print")
            .expect("manual printer should be removed");
        assert_eq!(removed.0, 1);
        assert_eq!(removed.1.discovered.name, "Manual A");
        assert_eq!(list.len(), 2);

        assert!(remove_manual_entry(&mut list, "ipps://192.168.1.20:631/ipp/print").is_none());
    }

    #[test]
    fn test_restore_manual_entry_restores_index_and_deduplicates() {
        let mut list = vec![
            mock_entry("Discovered", "ipps://192.168.1.10:631/ipp/print", false, Some("u1")),
            mock_entry("Manual B", "ipp://192.168.1.30:631/ipp/print", true, Some("u3")),
        ];
        let manual_a = mock_entry("Manual A", "ipps://192.168.1.20:631/ipp/print", true, Some("u2"));

        let restored_idx = restore_manual_entry(&mut list, 1, manual_a.clone());
        assert_eq!(restored_idx, 1);
        assert_eq!(list.len(), 3);
        assert_eq!(list[1].discovered.name, "Manual A");

        // Duplicate by URI returns existing index without inserting
        let dup_uri_idx = restore_manual_entry(&mut list, 0, manual_a);
        assert_eq!(dup_uri_idx, 1);
        assert_eq!(list.len(), 3);

        // Duplicate by UUID returns existing index without inserting
        let dup_uuid = mock_entry("Other", "ipp://192.168.1.99:631/ipp/print", true, Some("u3"));
        assert_eq!(restore_manual_entry(&mut list, 0, dup_uuid), 2);
        assert_eq!(list.len(), 3);

        // Out-of-bounds index clamps cleanly to list.len()
        let manual_c = mock_entry("Manual C", "ipp://192.168.1.40:631/ipp/print", true, None);
        assert_eq!(restore_manual_entry(&mut list, 99, manual_c), 3);
        assert_eq!(list.len(), 4);
    }

    #[test]
    fn test_next_selection_after_removal_handles_all_positions() {
        assert_eq!(next_selection_after_removal(Some(0), 0, 0), None);
        assert_eq!(next_selection_after_removal(Some(1), 1, 2), Some(1));
        assert_eq!(next_selection_after_removal(Some(2), 2, 2), Some(1));
        assert_eq!(next_selection_after_removal(Some(2), 0, 2), Some(1));
        assert_eq!(next_selection_after_removal(Some(0), 2, 2), Some(0));
        assert_eq!(next_selection_after_removal(None, 0, 2), None);
    }

    fn mock_details(supports_identify: bool, web_url: Option<&str>) -> PrinterDetails {
        PrinterDetails {
            active_uri: "ipps://192.168.1.50:631/ipp/print".to_string(),
            resolved_ip: "192.168.1.50".to_string(),
            name: Some("Example Printer".to_string()),
            make_and_model: Some("Example Printer".to_string()),
            info: None,
            location: None,
            uuid: None,
            firmware: None,
            supply_info_uri: web_url.map(str::to_string),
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
            media_supported: None,
            media_ready: None,
            media_default: None,
            media_sources: None,
            media_source_default: None,
            margin_top_mm100: None,
            margin_bottom_mm100: None,
            margin_left_mm100: None,
            margin_right_mm100: None,
            supports_borderless: false,
            pwg_raster_types: None,
            copies_max: 99,
            supports_create_job: true,
            operations_supported: None,
            identify_actions: supports_identify.then(|| "flash".to_string()),
            supports_identify_printer: supports_identify,
            markers: Vec::new(),
        }
    }

    #[test]
    fn test_build_printer_menu_all_capabilities() {
        let entry = mock_entry("Manual", "ipps://192.168.1.50:631/ipp/print", true, Some("u1"));
        let details = mock_details(true, Some("http://192.168.1.50/"));

        let ctx_menu = build_printer_menu(true, &entry.discovered, Some(&details));
        assert_eq!(
            menu_actions(&ctx_menu),
            vec![
                "win.print-pdf",
                "win.test-print",
                "win.identify-printer",
                "win.export-diagnostics",
                "win.open-web-ui",
                "win.remove-printer",
            ]
        );

        let more_menu = build_printer_menu(false, &entry.discovered, Some(&details));
        assert_eq!(
            menu_actions(&more_menu),
            vec![
                "win.test-print",
                "win.identify-printer",
                "win.export-diagnostics",
                "win.open-web-ui",
                "win.remove-printer",
            ]
        );
    }

    #[test]
    fn test_build_printer_menu_hides_optional_actions_when_unsupported() {
        let entry = mock_entry("Discovered", "ipps://192.168.1.51:631/ipp/print", false, Some("u2"));
        let details = mock_details(false, None);

        let ctx_menu = build_printer_menu(true, &entry.discovered, Some(&details));
        assert_eq!(
            menu_actions(&ctx_menu),
            vec![
                "win.print-pdf",
                "win.test-print",
                "win.export-diagnostics",
            ]
        );

        let more_menu = build_printer_menu(false, &entry.discovered, Some(&details));
        assert_eq!(
            menu_actions(&more_menu),
            vec!["win.test-print", "win.export-diagnostics"]
        );
    }

    #[test]
    fn test_merge_discovered_preserves_cache_and_multi_queue_same_host() {
        let mut q1 = mock_entry("Queue 1", "ipp://192.168.1.50:631/ipp/q1", false, None);
        q1.discovered.host = "192.168.1.50".to_string();
        q1.discovered.port = 631;
        q1.discovered.resource = "/ipp/q1".to_string();
        q1.details = Some(mock_details(true, Some("flash")));

        let mut manual_q2 = mock_entry("Queue 2", "ipp://192.168.1.50:631/ipp/q2", true, None);
        manual_q2.discovered.host = "192.168.1.50".to_string();
        manual_q2.discovered.port = 631;
        manual_q2.discovered.resource = "/ipp/q2".to_string();

        let mut manual_port = mock_entry("Port 8631", "ipp://192.168.1.50:8631/ipp/q1", true, None);
        manual_port.discovered.host = "192.168.1.50".to_string();
        manual_port.discovered.port = 8631;
        manual_port.discovered.resource = "/ipp/q1".to_string();

        let mut refreshed_q1 = q1.discovered.clone();
        refreshed_q1.name = "Queue 1 Refreshed".to_string();

        let merged = merge_discovered_printers(&[q1, manual_q2, manual_port], vec![refreshed_q1]);
        assert_eq!(merged.len(), 3, "distinct queues/ports on same host must be kept");
        assert!(merged[0].details.is_some(), "cached PrinterDetails must be preserved");
        assert_eq!(merged[1].discovered.resource, "/ipp/q2");
        assert_eq!(merged[2].discovered.port, 8631);
    }
}
