use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use adw::prelude::*;
use gtk4::{self as gtk, glib};
use libadwaita as adw;

use crate::cups::{
    self, CupsError, DiscoveredPrinter, MediaChoice, PageOrientation, PageScaling,
    PrintJobOptions, PrinterDetails,
};
use crate::pdf::{self, PdfDocument, PdfPrintSummary};

#[derive(Clone)]
pub struct PrintablePrinter {
    pub discovered: DiscoveredPrinter,
    pub details: PrinterDetails,
}

#[derive(Clone, Copy, PartialEq)]
enum ZoomState {
    Fit,
    Scale(f64),
}

struct PrintDialogState {
    pdf_path: PathBuf,
    doc: Arc<Mutex<PdfDocument>>,
    total_pdf_pages: usize,
    printers: Vec<PrintablePrinter>,
    active_printer_idx: RefCell<usize>,
    options: RefCell<PrintJobOptions>,
    selected_pages: RefCell<Vec<usize>>,
    preview_pos: Cell<usize>,
    zoom: Cell<ZoomState>,
    render_gen: Cell<u64>,
    printing: Cell<bool>,
    rebuilding_options: Cell<bool>,

    dialog: adw::Dialog,
    parent_window: adw::ApplicationWindow,
    toast_overlay: adw::ToastOverlay,
    print_btn: gtk::Button,
    cancel_btn: gtk::Button,
    picture: gtk::Picture,
    sheet_frame: gtk::Box,
    preview_spinner: adw::Spinner,
    page_label: gtk::Label,
    prev_btn: gtk::Button,
    next_btn: gtk::Button,
    zoom_fit_btn: gtk::Button,
    zoom_in_btn: gtk::Button,
    zoom_out_btn: gtk::Button,
    summary_label: gtk::Label,
    progress_box: gtk::Box,
    progress_bar: gtk::ProgressBar,
    progress_label: gtk::Label,
    options_container: adw::Bin,

    media_choices: RefCell<Vec<MediaChoice>>,
    dpi_choices: RefCell<Vec<i32>>,
    color_choices: RefCell<Vec<String>>,
    sides_choices: RefCell<Vec<String>>,
    media_type_choices: RefCell<Vec<String>>,
    quality_choices: RefCell<Vec<String>>,
}

pub fn show_print_dialog(
    parent: &adw::ApplicationWindow,
    toast_overlay: &adw::ToastOverlay,
    pdf_path: PathBuf,
    printers: Vec<PrintablePrinter>,
    initial_printer_idx: usize,
) {
    let doc = match PdfDocument::open(&pdf_path) {
        Ok(d) => Arc::new(Mutex::new(d)),
        Err(err) => {
            show_error_dialog(parent, "Could Not Open PDF", &err.message);
            return;
        }
    };

    let (total_pdf_pages, pdf_title) = {
        let guard = doc.lock().unwrap();
        (guard.page_count(), guard.title())
    };
    let file_name = pdf_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Document.pdf")
        .to_string();
    let display_title = pdf_title
        .filter(|t| !t.eq_ignore_ascii_case(&file_name))
        .map_or_else(|| file_name.clone(), |t| format!("{t} ({file_name})"));

    let idx = initial_printer_idx.min(printers.len().saturating_sub(1));
    let initial_opts = PrintJobOptions::from_printer_details(&printers[idx].details);
    let initial_pages: Vec<usize> = (0..total_pdf_pages).collect();

    let dialog = adw::Dialog::builder()
        .title(&display_title)
        .content_width(1020)
        .content_height(680)
        .build();

    let header = adw::HeaderBar::new();
    let title_widget = adw::WindowTitle::builder()
        .title(&display_title)
        .subtitle(format!("{total_pdf_pages} page{}", if total_pdf_pages == 1 { "" } else { "s" }))
        .build();
    header.set_title_widget(Some(&title_widget));

    let cancel_btn = gtk::Button::builder().label("Cancel").build();
    let print_btn = gtk::Button::builder()
        .label(format!("Print ({total_pdf_pages})"))
        .css_classes(["suggested-action"])
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&print_btn);

    // Left Pane: Live Preview
    let sheet_frame = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .css_classes(["preview-sheet"])
        .build();
    let picture = gtk::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Contain)
        .hexpand(true)
        .vexpand(true)
        .build();
    sheet_frame.append(&picture);

    let preview_scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .css_classes(["preview-canvas"])
        .child(&sheet_frame)
        .build();

    let preview_spinner = adw::Spinner::new();
    preview_spinner.set_width_request(32);
    preview_spinner.set_height_request(32);
    preview_spinner.set_halign(gtk::Align::Center);
    preview_spinner.set_valign(gtk::Align::Center);
    preview_spinner.set_visible(false);

    let preview_overlay = gtk::Overlay::new();
    preview_overlay.set_vexpand(true);
    preview_overlay.set_hexpand(true);
    preview_overlay.set_child(Some(&preview_scroll));
    preview_overlay.add_overlay(&preview_spinner);

    let prev_btn = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text("Previous page")
        .build();
    let next_btn = gtk::Button::builder()
        .icon_name("go-next-symbolic")
        .tooltip_text("Next page")
        .build();
    let page_label = gtk::Label::builder()
        .label("Page 1 of 1")
        .width_chars(18)
        .xalign(0.5)
        .build();

    let zoom_out_btn = gtk::Button::builder()
        .icon_name("zoom-out-symbolic")
        .tooltip_text("Zoom out")
        .build();
    let zoom_fit_btn = gtk::Button::builder()
        .icon_name("zoom-fit-best-symbolic")
        .tooltip_text("Fit page to window")
        .build();
    let zoom_in_btn = gtk::Button::builder()
        .icon_name("zoom-in-symbolic")
        .tooltip_text("Zoom in")
        .build();

    let nav_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .css_classes(["linked"])
        .build();
    nav_box.append(&prev_btn);
    nav_box.append(&next_btn);

    let zoom_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .css_classes(["linked"])
        .build();
    zoom_box.append(&zoom_out_btn);
    zoom_box.append(&zoom_fit_btn);
    zoom_box.append(&zoom_in_btn);

    let controls_bar = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(12)
        .build();
    controls_bar.append(&nav_box);
    controls_bar.append(&page_label);

    let spacer = gtk::Box::builder().hexpand(true).build();
    controls_bar.append(&spacer);
    controls_bar.append(&zoom_box);

    let summary_label = gtk::Label::builder()
        .xalign(0.5)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(12)
        .wrap(true)
        .css_classes(["caption", "dim-label"])
        .build();

    let left_pane = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .build();
    left_pane.append(&preview_overlay);
    left_pane.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    left_pane.append(&controls_bar);
    left_pane.append(&summary_label);

    // Right Pane: Dynamic Printer Options
    let options_container = adw::Bin::builder()
        .vexpand(true)
        .hexpand(true)
        .build();
    let right_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .width_request(340)
        .child(&options_container)
        .build();

    let paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .wide_handle(true)
        .start_child(&left_pane)
        .end_child(&right_scroll)
        .resize_start_child(true)
        .shrink_start_child(false)
        .resize_end_child(false)
        .shrink_end_child(false)
        .position(610)
        .vexpand(true)
        .build();

    let progress_bar = gtk::ProgressBar::builder()
        .hexpand(true)
        .build();
    let progress_label = gtk::Label::builder()
        .xalign(0.0)
        .css_classes(["caption", "dim-label"])
        .build();
    let progress_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(14)
        .margin_end(14)
        .visible(false)
        .build();
    progress_box.append(&progress_label);
    progress_box.append(&progress_bar);

    let body_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .vexpand(true)
        .build();
    body_box.append(&paned);
    body_box.append(&progress_box);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&body_box));
    dialog.set_child(Some(&toolbar));

    let state = Rc::new(PrintDialogState {
        pdf_path,
        doc,
        total_pdf_pages,
        printers,
        active_printer_idx: RefCell::new(idx),
        options: RefCell::new(initial_opts),
        selected_pages: RefCell::new(initial_pages),
        preview_pos: Cell::new(0),
        zoom: Cell::new(ZoomState::Fit),
        render_gen: Cell::new(0),
        printing: Cell::new(false),
        rebuilding_options: Cell::new(false),
        dialog: dialog.clone(),
        parent_window: parent.clone(),
        toast_overlay: toast_overlay.clone(),
        print_btn,
        cancel_btn,
        picture,
        sheet_frame,
        preview_spinner,
        page_label,
        prev_btn,
        next_btn,
        zoom_fit_btn,
        zoom_in_btn,
        zoom_out_btn,
        summary_label,
        progress_box,
        progress_bar,
        progress_label,
        options_container,
        media_choices: RefCell::new(Vec::new()),
        dpi_choices: RefCell::new(Vec::new()),
        color_choices: RefCell::new(Vec::new()),
        sides_choices: RefCell::new(Vec::new()),
        media_type_choices: RefCell::new(Vec::new()),
        quality_choices: RefCell::new(Vec::new()),
    });

    wire_dialog_controls(&state);
    rebuild_options_ui(&state);
    update_nav_and_summary(&state);
    schedule_preview_render(&state);

    dialog.present(Some(parent));
}

fn wire_dialog_controls(state: &Rc<PrintDialogState>) {
    let st = Rc::clone(state);
    state.cancel_btn.connect_clicked(move |_| {
        if !st.printing.get() {
            st.dialog.close();
        }
    });

    let st = Rc::clone(state);
    state.prev_btn.connect_clicked(move |_| {
        let pos = st.preview_pos.get();
        if pos > 0 {
            st.preview_pos.set(pos - 1);
            update_nav_and_summary(&st);
            schedule_preview_render(&st);
        }
    });

    let st = Rc::clone(state);
    state.next_btn.connect_clicked(move |_| {
        let len = st.selected_pages.borrow().len();
        let pos = st.preview_pos.get();
        if pos + 1 < len {
            st.preview_pos.set(pos + 1);
            update_nav_and_summary(&st);
            schedule_preview_render(&st);
        }
    });

    let st = Rc::clone(state);
    state.zoom_fit_btn.connect_clicked(move |_| {
        st.zoom.set(ZoomState::Fit);
        apply_zoom(&st);
    });

    let st = Rc::clone(state);
    state.zoom_in_btn.connect_clicked(move |_| {
        let next = match st.zoom.get() {
            ZoomState::Fit => 1.0,
            ZoomState::Scale(z) => (z + 0.25).min(2.5),
        };
        st.zoom.set(ZoomState::Scale(next));
        apply_zoom(&st);
    });

    let st = Rc::clone(state);
    state.zoom_out_btn.connect_clicked(move |_| {
        let next = match st.zoom.get() {
            ZoomState::Fit => 0.75,
            ZoomState::Scale(z) => (z - 0.25).max(0.4),
        };
        st.zoom.set(ZoomState::Scale(next));
        apply_zoom(&st);
    });

    let st = Rc::clone(state);
    state.print_btn.connect_clicked(move |_| {
        start_pdf_print(&st);
    });
}

fn build_combo_row(title: &str, labels: &[String], selected: usize) -> adw::ComboRow {
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let model = gtk::StringList::new(&refs);
    let row = adw::ComboRow::builder()
        .title(title)
        .model(&model)
        .build();
    if !labels.is_empty() {
        row.set_selected(selected.min(labels.len() - 1) as u32);
    }
    row
}

fn rebuild_options_ui(state: &Rc<PrintDialogState>) {
    state.rebuilding_options.set(true);

    let active_idx = *state.active_printer_idx.borrow();
    let printer = state.printers[active_idx].clone();
    let details = &printer.details;
    let opts = state.options.borrow().clone();

    let media_choices = details.supported_media();
    let dpi_choices = details.supported_dpis();
    let color_choices = details.supported_color_modes();
    let sides_choices = details.supported_sides();
    let media_type_choices = details.supported_media_types();
    let quality_choices = details.supported_qualities();

    *state.media_choices.borrow_mut() = media_choices.clone();
    *state.dpi_choices.borrow_mut() = dpi_choices.clone();
    *state.color_choices.borrow_mut() = color_choices.clone();
    *state.sides_choices.borrow_mut() = sides_choices.clone();
    *state.media_type_choices.borrow_mut() = media_type_choices.clone();
    *state.quality_choices.borrow_mut() = quality_choices.clone();

    let prefs = adw::PreferencesPage::new();

    // 1. Destination Printer
    let printer_group = adw::PreferencesGroup::builder()
        .title("Printer")
        .build();
    if state.printers.len() > 1 {
        let printer_labels: Vec<String> = state
            .printers
            .iter()
            .map(|p| {
                p.details
                    .make_and_model
                    .as_deref()
                    .unwrap_or(&p.discovered.name)
                    .to_string()
            })
            .collect();
        let printer_row = build_combo_row("Destination", &printer_labels, active_idx);
        let st = Rc::clone(state);
        printer_row.connect_selected_notify(move |row| {
            if st.rebuilding_options.get() {
                return;
            }
            let new_idx = row.selected() as usize;
            if new_idx < st.printers.len() && new_idx != *st.active_printer_idx.borrow() {
                *st.active_printer_idx.borrow_mut() = new_idx;
                let prev_range = st.options.borrow().page_range.clone();
                let prev_copies = st.options.borrow().copies;
                let prev_orient = st.options.borrow().orientation;
                let prev_scale = st.options.borrow().scaling;
                let mut next_opts = PrintJobOptions::from_printer_details(&st.printers[new_idx].details);
                next_opts.page_range = prev_range;
                next_opts.copies = prev_copies.min(st.printers[new_idx].details.copies_max.max(1));
                next_opts.orientation = prev_orient;
                next_opts.scaling = prev_scale;
                *st.options.borrow_mut() = next_opts;
                rebuild_options_ui(&st);
                update_nav_and_summary(&st);
                schedule_preview_render(&st);
            }
        });
        printer_group.add(&printer_row);
    } else {
        let model_name = details
            .make_and_model
            .as_deref()
            .unwrap_or(&printer.discovered.name);
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(model_name))
            .subtitle(glib::markup_escape_text(&details.active_uri))
            .build();
        printer_group.add(&row);
    }
    prefs.add(&printer_group);

    // 2. Job Settings (Copies & Page Range)
    let job_group = adw::PreferencesGroup::builder().title("Job").build();

    let max_copies = details.copies_max.clamp(1, 999) as f64;
    let adj = gtk::Adjustment::new(opts.copies.max(1) as f64, 1.0, max_copies, 1.0, 5.0, 0.0);
    let copies_row = adw::SpinRow::builder()
        .title("Copies")
        .adjustment(&adj)
        .digits(0)
        .build();
    let st = Rc::clone(state);
    copies_row.connect_value_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        st.options.borrow_mut().copies = row.value().round().max(1.0) as i32;
        update_nav_and_summary(&st);
    });
    job_group.add(&copies_row);

    let is_custom_range = !opts.page_range.trim().is_empty();
    let page_mode_row = build_combo_row(
        "Pages",
        &["All Pages".to_string(), "Custom Range".to_string()],
        if is_custom_range { 1 } else { 0 },
    );
    let range_entry = adw::EntryRow::builder()
        .title("Page Range (e.g. 1-3, 5)")
        .visible(is_custom_range)
        .build();
    range_entry.set_text(&opts.page_range);

    let range_err = gtk::Label::builder()
        .visible(false)
        .wrap(true)
        .xalign(0.0)
        .margin_start(4)
        .css_classes(["error", "caption"])
        .build();

    let st = Rc::clone(state);
    let range_entry_c = range_entry.clone();
    let range_err_c = range_err.clone();
    page_mode_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let custom = row.selected() == 1;
        range_entry_c.set_visible(custom);
        if !custom {
            range_err_c.set_visible(false);
            st.options.borrow_mut().page_range.clear();
            *st.selected_pages.borrow_mut() = (0..st.total_pdf_pages).collect();
            st.preview_pos.set(0);
            update_nav_and_summary(&st);
            schedule_preview_render(&st);
        } else {
            apply_page_range(&st, &range_entry_c.text(), &range_err_c);
        }
    });

    let st = Rc::clone(state);
    let range_err_c = range_err.clone();
    range_entry.connect_changed(move |entry| {
        if st.rebuilding_options.get() {
            return;
        }
        apply_page_range(&st, &entry.text(), &range_err_c);
    });

    job_group.add(&page_mode_row);
    job_group.add(&range_entry);
    job_group.add(&range_err);
    prefs.add(&job_group);

    // 3. Printer IPP Options
    let printer_opts_group = adw::PreferencesGroup::builder()
        .title("Printer Options")
        .description("Live options advertised by the printer over IPP")
        .build();

    let color_labels: Vec<String> = color_choices
        .iter()
        .map(|c| cups::friendly_option_label(c))
        .collect();
    let color_sel = opts
        .color_mode
        .as_deref()
        .and_then(|c| color_choices.iter().position(|x| x.eq_ignore_ascii_case(c)))
        .unwrap_or(0);
    let color_row = build_combo_row("Color Mode", &color_labels, color_sel);
    let st = Rc::clone(state);
    color_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = row.selected() as usize;
        if let Some(val) = st.color_choices.borrow().get(idx).cloned() {
            st.options.borrow_mut().color_mode = Some(val);
            update_nav_and_summary(&st);
            schedule_preview_render(&st);
        }
    });
    printer_opts_group.add(&color_row);

    let sides_labels: Vec<String> = sides_choices
        .iter()
        .map(|s| cups::friendly_option_label(s))
        .collect();
    let sides_sel = opts
        .sides
        .as_deref()
        .and_then(|s| sides_choices.iter().position(|x| x.eq_ignore_ascii_case(s)))
        .unwrap_or(0);
    let sides_row = build_combo_row("Two-Sided", &sides_labels, sides_sel);
    sides_row.set_sensitive(sides_choices.len() > 1);
    let st = Rc::clone(state);
    sides_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = row.selected() as usize;
        if let Some(val) = st.sides_choices.borrow().get(idx).cloned() {
            st.options.borrow_mut().sides = Some(val);
            update_nav_and_summary(&st);
        }
    });
    printer_opts_group.add(&sides_row);

    let media_labels: Vec<String> = media_choices
        .iter()
        .map(|m| {
            if m.is_ready {
                format!("{} (Loaded)", m.label)
            } else {
                m.label.clone()
            }
        })
        .collect();
    let media_sel = opts
        .media
        .as_deref()
        .and_then(|kw| media_choices.iter().position(|m| m.keyword.eq_ignore_ascii_case(kw)))
        .unwrap_or(0);
    let media_row = build_combo_row("Paper Size", &media_labels, media_sel);
    let st = Rc::clone(state);
    media_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = row.selected() as usize;
        if let Some(choice) = st.media_choices.borrow().get(idx).cloned() {
            st.options.borrow_mut().media = Some(choice.keyword);
            update_nav_and_summary(&st);
            schedule_preview_render(&st);
        }
    });
    printer_opts_group.add(&media_row);

    if !media_type_choices.is_empty() {
        let mt_labels: Vec<String> = media_type_choices
            .iter()
            .map(|t| cups::friendly_option_label(t))
            .collect();
        let mt_sel = opts
            .media_type
            .as_deref()
            .and_then(|t| media_type_choices.iter().position(|x| x.eq_ignore_ascii_case(t)))
            .unwrap_or(0);
        let mt_row = build_combo_row("Media Type", &mt_labels, mt_sel);
        let st = Rc::clone(state);
        mt_row.connect_selected_notify(move |row| {
            if st.rebuilding_options.get() {
                return;
            }
            let idx = row.selected() as usize;
            if let Some(val) = st.media_type_choices.borrow().get(idx).cloned() {
                st.options.borrow_mut().media_type = Some(val);
            }
        });
        printer_opts_group.add(&mt_row);
    }

    let qual_labels: Vec<String> = quality_choices
        .iter()
        .map(|q| cups::friendly_option_label(q))
        .collect();
    let qual_sel = opts
        .print_quality
        .as_deref()
        .and_then(|q| quality_choices.iter().position(|x| x.eq_ignore_ascii_case(q)))
        .unwrap_or(0);
    let qual_row = build_combo_row("Print Quality", &qual_labels, qual_sel);
    qual_row.set_sensitive(quality_choices.len() > 1);
    let st = Rc::clone(state);
    qual_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = row.selected() as usize;
        if let Some(val) = st.quality_choices.borrow().get(idx).cloned() {
            st.options.borrow_mut().print_quality = Some(val);
        }
    });
    printer_opts_group.add(&qual_row);

    let dpi_labels: Vec<String> = dpi_choices.iter().map(|d| format!("{d} dpi")).collect();
    let dpi_sel = opts
        .resolution_dpi
        .and_then(|d| dpi_choices.iter().position(|&x| x == d))
        .unwrap_or(0);
    let dpi_row = build_combo_row("Resolution", &dpi_labels, dpi_sel);
    dpi_row.set_sensitive(dpi_choices.len() > 1);
    let st = Rc::clone(state);
    dpi_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = row.selected() as usize;
        if let Some(&dpi) = st.dpi_choices.borrow().get(idx) {
            st.options.borrow_mut().resolution_dpi = Some(dpi);
            update_nav_and_summary(&st);
        }
    });
    printer_opts_group.add(&dpi_row);

    prefs.add(&printer_opts_group);

    // 4. Layout (Orientation & Scaling)
    let layout_group = adw::PreferencesGroup::builder().title("Layout").build();

    let orients = [PageOrientation::Auto, PageOrientation::Portrait, PageOrientation::Landscape];
    let orient_labels: Vec<String> = orients.iter().map(|o| o.label().to_string()).collect();
    let orient_sel = orients.iter().position(|&o| o == opts.orientation).unwrap_or(0);
    let orient_row = build_combo_row("Orientation", &orient_labels, orient_sel);
    let st = Rc::clone(state);
    orient_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = (row.selected() as usize).min(2);
        st.options.borrow_mut().orientation = orients[idx];
        schedule_preview_render(&st);
    });
    layout_group.add(&orient_row);

    let scalings = [PageScaling::FitToPage, PageScaling::ActualSize, PageScaling::FillPage];
    let scale_labels: Vec<String> = scalings.iter().map(|s| s.label().to_string()).collect();
    let scale_sel = scalings.iter().position(|&s| s == opts.scaling).unwrap_or(0);
    let scale_row = build_combo_row("Scaling", &scale_labels, scale_sel);
    let st = Rc::clone(state);
    scale_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = (row.selected() as usize).min(2);
        st.options.borrow_mut().scaling = scalings[idx];
        schedule_preview_render(&st);
    });
    layout_group.add(&scale_row);

    prefs.add(&layout_group);

    state.options_container.set_child(Some(&prefs));
    state.rebuilding_options.set(false);
}

fn apply_page_range(state: &Rc<PrintDialogState>, spec: &str, err_label: &gtk::Label) {
    state.options.borrow_mut().page_range = spec.to_string();
    match pdf::parse_page_range(spec, state.total_pdf_pages) {
        Ok(pages) => {
            err_label.set_visible(false);
            *state.selected_pages.borrow_mut() = pages;
            let len = state.selected_pages.borrow().len();
            if state.preview_pos.get() >= len {
                state.preview_pos.set(len.saturating_sub(1));
            }
            update_nav_and_summary(state);
            schedule_preview_render(state);
        }
        Err(e) => {
            err_label.set_label(&e.message);
            err_label.set_visible(true);
            state.print_btn.set_sensitive(false);
        }
    }
}

fn active_sheet_dimensions(state: &PrintDialogState) -> (i32, i32, String) {
    let media_kw = state.options.borrow().media.clone();
    let choices = state.media_choices.borrow();
    if let Some(kw) = media_kw.as_deref()
        && let Some(m) = choices.iter().find(|c| c.keyword.eq_ignore_ascii_case(kw))
    {
        return (m.width_mm100, m.length_mm100, m.label.clone());
    }
    if let Some(first) = choices.first() {
        return (first.width_mm100, first.length_mm100, first.label.clone());
    }
    (21000, 29700, "A4 (210 × 297 mm)".to_string())
}

fn update_nav_and_summary(state: &Rc<PrintDialogState>) {
    let selected = state.selected_pages.borrow();
    let count = selected.len();
    let pos = state.preview_pos.get().min(count.saturating_sub(1));
    state.preview_pos.set(pos);

    if count == 0 {
        state.page_label.set_label("No pages");
        state.prev_btn.set_sensitive(false);
        state.next_btn.set_sensitive(false);
        state.print_btn.set_sensitive(false);
    } else {
        let pdf_page_1 = selected[pos] + 1;
        let label = if count == state.total_pdf_pages && pdf_page_1 == pos + 1 {
            format!("Page {} of {count}", pos + 1)
        } else {
            format!("Page {} of {count} (PDF p. {pdf_page_1})", pos + 1)
        };
        state.page_label.set_label(&label);
        state.prev_btn.set_sensitive(pos > 0);
        state.next_btn.set_sensitive(pos + 1 < count);
        state.print_btn.set_sensitive(!state.printing.get());
    }

    let opts = state.options.borrow().clone();
    let copies = opts.copies.max(1) as usize;
    let total_sheets = count * copies;
    if !state.printing.get() {
        state.print_btn.set_label(&format!(
            "Print ({total_sheets} page{})",
            if total_sheets == 1 { "" } else { "s" }
        ));
    }

    let idx = *state.active_printer_idx.borrow();
    let details = &state.printers[idx].details;
    let path_label = if details
        .document_formats
        .as_deref()
        .is_some_and(|f| f.to_ascii_lowercase().contains("image/pwg-raster"))
    {
        "PWG Raster"
    } else if details
        .document_formats
        .as_deref()
        .is_some_and(|f| f.to_ascii_lowercase().contains("image/urf"))
    {
        "Apple Raster (URF)"
    } else {
        "Direct PDF"
    };
    let dpi = opts.resolution_dpi.unwrap_or(300);
    let (_, _, media_label) = active_sheet_dimensions(state);
    let color_label = opts
        .color_mode
        .as_deref()
        .map(cups::friendly_option_label)
        .unwrap_or_else(|| "Auto".to_string());

    state.summary_label.set_label(&format!(
        "{path_label} · {dpi} dpi · {media_label} · {color_label}"
    ));
}

fn apply_zoom(state: &Rc<PrintDialogState>) {
    match state.zoom.get() {
        ZoomState::Fit => {
            state.picture.set_content_fit(gtk::ContentFit::Contain);
            state.picture.set_can_shrink(true);
            state.picture.set_size_request(-1, -1);
            state.sheet_frame.set_halign(gtk::Align::Center);
            state.sheet_frame.set_valign(gtk::Align::Center);
            state.sheet_frame.set_hexpand(true);
            state.sheet_frame.set_vexpand(true);
        }
        ZoomState::Scale(factor) => {
            state.picture.set_content_fit(gtk::ContentFit::Fill);
            state.picture.set_can_shrink(false);
            let (base_w, base_h) = state
                .picture
                .paintable()
                .map(|p| (p.intrinsic_width(), p.intrinsic_height()))
                .filter(|&(w, h)| w > 0 && h > 0)
                .unwrap_or((620, 877));
            state.picture.set_size_request(
                ((base_w as f64) * factor * 0.72).round() as i32,
                ((base_h as f64) * factor * 0.72).round() as i32,
            );
            state.sheet_frame.set_hexpand(false);
            state.sheet_frame.set_vexpand(false);
        }
    }
}

fn schedule_preview_render(state: &Rc<PrintDialogState>) {
    let selected = state.selected_pages.borrow();
    if selected.is_empty() {
        return;
    }
    let pos = state.preview_pos.get().min(selected.len() - 1);
    let page_index = selected[pos];
    drop(selected);

    let generation = state.render_gen.get().wrapping_add(1);
    state.render_gen.set(generation);
    state.preview_spinner.set_visible(true);

    let doc = Arc::clone(&state.doc);
    let opts = state.options.borrow().clone();
    let (sheet_w, sheet_h, _) = active_sheet_dimensions(state);

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = {
            let guard = doc.lock().unwrap();
            guard.render_preview_page(page_index, sheet_w, sheet_h, 960, &opts)
        };
        let _ = tx.send(res);
    });

    let st = Rc::clone(state);
    glib::timeout_add_local(Duration::from_millis(20), move || match rx.try_recv() {
        Ok(result) => {
            if st.render_gen.get() != generation {
                return glib::ControlFlow::Break;
            }
            st.preview_spinner.set_visible(false);
            if let Ok(page) = result {
                let texture = page.to_texture();
                st.picture.set_paintable(Some(&texture));
                apply_zoom(&st);
            }
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => {
            if st.render_gen.get() == generation {
                st.preview_spinner.set_visible(false);
            }
            glib::ControlFlow::Break
        }
    });
}

enum PrintMsg {
    Progress(usize, usize),
    Done(Result<PdfPrintSummary, CupsError>),
}

fn start_pdf_print(state: &Rc<PrintDialogState>) {
    if state.printing.get() || state.selected_pages.borrow().is_empty() {
        return;
    }
    state.printing.set(true);
    state.print_btn.set_sensitive(false);
    state.cancel_btn.set_sensitive(false);
    state.options_container.set_sensitive(false);
    state.print_btn.set_label("Printing…");
    state.progress_bar.set_fraction(0.0);
    state.progress_label.set_label("Preparing print job…");
    state.progress_box.set_visible(true);

    let idx = *state.active_printer_idx.borrow();
    let printer = state.printers[idx].clone();
    let printer_name = printer
        .details
        .make_and_model
        .as_deref()
        .unwrap_or(&printer.discovered.name)
        .to_string();
    let uri = printer.details.active_uri.clone();
    let fallback = printer.discovered.fallback_uri.clone();
    let details = printer.details.clone();
    let pdf_path = state.pdf_path.clone();
    let opts = state.options.borrow().clone();
    let dry_run = crate::test_page::is_env_dry_run();
    let file_name = pdf_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("PDF")
        .to_string();

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let tx_prog = tx.clone();
        let res = pdf::print_pdf(
            &uri,
            fallback.as_deref(),
            Some(&details),
            &pdf_path,
            &opts,
            dry_run,
            None,
            move |step, total| {
                let _ = tx_prog.send(PrintMsg::Progress(step, total));
            },
        );
        let _ = tx.send(PrintMsg::Done(res));
    });

    let st = Rc::clone(state);
    glib::timeout_add_local(Duration::from_millis(30), move || {
        loop {
            match rx.try_recv() {
                Ok(PrintMsg::Progress(step, total)) => {
                    let frac = if total > 0 {
                        (step as f64 / total as f64).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    st.progress_bar.set_fraction(frac);
                    st.progress_label.set_label(&format!(
                        "Rendering page {step} of {total}…"
                    ));
                }
                Ok(PrintMsg::Done(result)) => {
                    st.printing.set(false);
                    match result {
                        Ok(summary) => {
                            let msg = if dry_run {
                                format!(
                                    "Dry-run OK for \"{file_name}\" ({} page{} · {} · no job sent)",
                                    summary.total_sheets,
                                    if summary.total_sheets == 1 { "" } else { "s" },
                                    summary.result.document_format
                                )
                            } else {
                                format!(
                                    "Sent \"{file_name}\" to {printer_name} (Job #{} · {} page{} · {} {} dpi)",
                                    summary.result.job_id,
                                    summary.total_sheets,
                                    if summary.total_sheets == 1 { "" } else { "s" },
                                    summary.result.document_format,
                                    summary.result.raster_config.xdpi
                                )
                            };
                            st.dialog.close();
                            let toast = adw::Toast::new(&msg);
                            toast.set_timeout(6);
                            st.toast_overlay.add_toast(toast);
                        }
                        Err(err) => {
                            st.progress_box.set_visible(false);
                            st.cancel_btn.set_sensitive(true);
                            st.options_container.set_sensitive(true);
                            update_nav_and_summary(&st);
                            show_error_dialog(&st.parent_window, "PDF Print Failed", &err.message);
                        }
                    }
                    return glib::ControlFlow::Break;
                }
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    st.printing.set(false);
                    st.progress_box.set_visible(false);
                    st.cancel_btn.set_sensitive(true);
                    st.options_container.set_sensitive(true);
                    update_nav_and_summary(&st);
                    return glib::ControlFlow::Break;
                }
            }
        }
    });
}

fn show_error_dialog(parent: &adw::ApplicationWindow, heading: &str, body: &str) {
    let err_dialog = adw::AlertDialog::builder()
        .heading(heading)
        .body(body)
        .build();
    err_dialog.add_response("close", "OK");
    err_dialog.set_default_response(Some("close"));
    err_dialog.set_close_response("close");
    err_dialog.present(Some(parent));
}
