use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use adw::prelude::*;
use gtk4::{self as gtk, gdk, glib};
use libadwaita as adw;

use crate::bg;
use crate::cups::{
    self, DiscoveredPrinter, MediaChoice, PageOrientation, PageScaling, PageSubset,
    PagesPerSheet, PrintJobOptions, PrinterDetails,
};
use crate::i18n::{ntr_fmt, tr, tr_fmt};
use crate::pdf::{self, PdfDocument, PdfOpenError, PdfPrintError};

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
    is_encrypted: bool,
    doc: Arc<Mutex<PdfDocument>>,
    total_pdf_pages: usize,
    printers: Vec<PrintablePrinter>,
    active_printer_idx: RefCell<usize>,
    options: RefCell<PrintJobOptions>,
    sheets: RefCell<Vec<Vec<usize>>>,
    range_invalid: Cell<bool>,
    preview_pos: Cell<usize>,
    zoom: Cell<ZoomState>,
    render_gen: Cell<u64>,
    rendered_key: RefCell<(Vec<usize>, i32)>,
    zoom_debounce_id: RefCell<Option<glib::SourceId>>,
    printing: Cell<bool>,
    cancel_flag: RefCell<Option<Arc<AtomicBool>>>,
    rebuilding_options: Cell<bool>,
    drag_start_h: Cell<f64>,
    drag_start_v: Cell<f64>,
    dragging: Cell<bool>,

    dialog: adw::Dialog,
    parent_window: adw::ApplicationWindow,
    toast_overlay: adw::ToastOverlay,
    print_btn: gtk::Button,
    cancel_btn: gtk::Button,
    preview_scroll: gtk::ScrolledWindow,
    preview_viewport: gtk::Viewport,
    canvas_box: gtk::Box,
    aspect_frame: gtk::AspectFrame,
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
    media_source_choices: RefCell<Vec<String>>,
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
    match PdfDocument::open(&pdf_path) {
        Ok(doc) => present_print_dialog(
            parent,
            toast_overlay,
            pdf_path,
            false,
            doc,
            printers,
            initial_printer_idx,
        ),
        Err(PdfOpenError::PasswordRequired(_)) => show_password_dialog(
            parent,
            toast_overlay,
            pdf_path,
            printers,
            initial_printer_idx,
        ),
        Err(PdfOpenError::Other(err)) => {
            show_error_dialog(parent, &tr("Could Not Open PDF"), &err.message);
        }
    }
}

fn show_password_dialog(
    parent: &adw::ApplicationWindow,
    toast_overlay: &adw::ToastOverlay,
    pdf_path: PathBuf,
    printers: Vec<PrintablePrinter>,
    initial_printer_idx: usize,
) {
    let file_name = pdf_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Document.pdf")
        .to_string();

    let dialog = adw::Dialog::builder()
        .title(tr("Unlock PDF"))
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
        .label(tr_fmt(
            "\"{file}\" is password-protected. Enter the password to preview and print it.",
            &[("file", &file_name)],
        ))
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build();

    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();

    let password_entry = adw::PasswordEntryRow::builder()
        .title(tr("Password"))
        .activates_default(true)
        .build();
    list.append(&password_entry);

    let err_label = gtk::Label::builder()
        .visible(false)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["error"])
        .build();

    let cancel_btn = gtk::Button::builder()
        .label(tr("Cancel"))
        .css_classes(["pill"])
        .build();
    let unlock_btn = gtk::Button::builder()
        .label(tr("Unlock"))
        .css_classes(["suggested-action", "pill"])
        .build();

    let footer_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(10)
        .halign(gtk::Align::End)
        .build();
    footer_box.append(&cancel_btn);
    footer_box.append(&unlock_btn);

    content.append(&desc);
    content.append(&list);
    content.append(&err_label);
    content.append(&footer_box);

    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let dialog_weak = dialog.downgrade();
    cancel_btn.connect_clicked(move |_| {
        if let Some(d) = dialog_weak.upgrade() {
            d.close();
        }
    });

    let err_clear = err_label.clone();
    password_entry.connect_changed(move |_| {
        err_clear.set_visible(false);
    });

    let parent_c = parent.clone();
    let toast_c = toast_overlay.clone();
    let dialog_w = dialog.downgrade();
    let entry_c = password_entry.clone();
    let err_c = err_label.clone();
    let try_unlock = Rc::new(move || {
        let pw = entry_c.text().to_string();
        if pw.is_empty() {
            err_c.set_label(&tr("Please enter the document password."));
            err_c.set_visible(true);
            entry_c.grab_focus();
            return;
        }

        match PdfDocument::open_with_password(&pdf_path, Some(&pw)) {
            Ok(doc) => {
                drop(pw);
                if let Some(d) = dialog_w.upgrade() {
                    d.close();
                }
                present_print_dialog(
                    &parent_c,
                    &toast_c,
                    pdf_path.clone(),
                    true,
                    doc,
                    printers.clone(),
                    initial_printer_idx,
                );
            }
            Err(PdfOpenError::PasswordRequired(_)) => {
                err_c.set_label(&tr("Incorrect password. Please try again."));
                err_c.set_visible(true);
                entry_c.grab_focus();
            }
            Err(PdfOpenError::Other(err)) => {
                if let Some(d) = dialog_w.upgrade() {
                    d.close();
                }
                show_error_dialog(&parent_c, &tr("Could Not Open PDF"), &err.message);
            }
        }
    });

    let unlock_action = Rc::clone(&try_unlock);
    unlock_btn.connect_clicked(move |_| {
        unlock_action();
    });
    password_entry.connect_entry_activated(move |_| {
        try_unlock();
    });

    dialog.present(Some(parent));
    password_entry.grab_focus();
}

fn present_print_dialog(
    parent: &adw::ApplicationWindow,
    toast_overlay: &adw::ToastOverlay,
    pdf_path: PathBuf,
    is_encrypted: bool,
    doc: PdfDocument,
    printers: Vec<PrintablePrinter>,
    initial_printer_idx: usize,
) {
    let doc = Arc::new(Mutex::new(doc));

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
    let initial_sheets = pdf::build_print_sheets(total_pdf_pages, &initial_opts)
        .unwrap_or_else(|_| (0..total_pdf_pages).map(|i| vec![i]).collect());

    let dialog = adw::Dialog::builder()
        .title(&display_title)
        .width_request(360)
        .height_request(294)
        .content_width(1020)
        .content_height(680)
        .build();

    let total_pdf_pages_str = total_pdf_pages.to_string();
    let header = adw::HeaderBar::new();
    header.set_show_end_title_buttons(false);
    let title_widget = adw::WindowTitle::builder()
        .title(&display_title)
        .subtitle(ntr_fmt(
            "{count} page",
            "{count} pages",
            total_pdf_pages as u64,
            &[("count", &total_pdf_pages_str)],
        ))
        .build();
    header.set_title_widget(Some(&title_widget));

    let cancel_btn = gtk::Button::builder().label(tr("Cancel")).build();
    let print_btn = gtk::Button::builder()
        .label(ntr_fmt(
            "Print ({count} page)",
            "Print ({count} pages)",
            total_pdf_pages as u64,
            &[("count", &total_pdf_pages_str)],
        ))
        .css_classes(["suggested-action"])
        .build();
    let sidebar_toggle = gtk::ToggleButton::builder()
        .icon_name("sidebar-show-right-symbolic")
        .tooltip_text(tr("Toggle print options"))
        .visible(false)
        .active(true)
        .build();
    header.pack_start(&cancel_btn);
    header.pack_end(&print_btn);
    header.pack_end(&sidebar_toggle);

    // Left Pane: Live Preview
    let picture = gtk::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Fill)
        .hexpand(true)
        .vexpand(true)
        .build();
    let sheet_frame = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["preview-sheet"])
        .build();
    sheet_frame.append(&picture);

    let aspect_frame = gtk::AspectFrame::builder()
        .xalign(0.5)
        .yalign(0.5)
        .ratio(210.0 / 297.0)
        .obey_child(false)
        .hexpand(true)
        .vexpand(true)
        .child(&sheet_frame)
        .build();

    let canvas_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .halign(gtk::Align::Fill)
        .valign(gtk::Align::Fill)
        .hexpand(true)
        .vexpand(true)
        .margin_top(20)
        .margin_bottom(20)
        .margin_start(20)
        .margin_end(20)
        .build();
    canvas_box.append(&aspect_frame);

    let preview_viewport = gtk::Viewport::builder()
        .scroll_to_focus(false)
        .child(&canvas_box)
        .build();

    let preview_scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .css_classes(["preview-canvas"])
        .child(&preview_viewport)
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
        .tooltip_text(tr("Previous page"))
        .build();
    let next_btn = gtk::Button::builder()
        .icon_name("go-next-symbolic")
        .tooltip_text(tr("Next page"))
        .build();
    let page_label = gtk::Label::builder()
        .label(tr_fmt(
            "Page {pos} of {total}",
            &[("pos", "1"), ("total", "1")],
        ))
        .width_chars(18)
        .xalign(0.5)
        .build();

    let zoom_out_btn = gtk::Button::builder()
        .icon_name("zoom-out-symbolic")
        .tooltip_text(tr("Zoom out"))
        .build();
    let zoom_fit_btn = gtk::Button::builder()
        .label(tr("Fit"))
        .tooltip_text(tr("Reset zoom (Fit to page)"))
        .width_request(56)
        .css_classes(["numeric"])
        .build();
    let zoom_in_btn = gtk::Button::builder()
        .icon_name("zoom-in-symbolic")
        .tooltip_text(tr("Zoom in"))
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
        .child(&options_container)
        .build();

    let split_view = adw::OverlaySplitView::builder()
        .sidebar_position(gtk::PackType::End)
        .min_sidebar_width(300.0)
        .max_sidebar_width(360.0)
        .show_sidebar(true)
        .content(&left_pane)
        .sidebar(&right_scroll)
        .vexpand(true)
        .build();
    sidebar_toggle
        .bind_property("active", &split_view, "show-sidebar")
        .bidirectional()
        .sync_create()
        .build();

    let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        720.0,
        adw::LengthUnit::Sp,
    ));
    breakpoint.add_setter(&split_view, "collapsed", Some(&true.to_value()));
    breakpoint.add_setter(&sidebar_toggle, "visible", Some(&true.to_value()));
    dialog.add_breakpoint(breakpoint);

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
    body_box.append(&split_view);
    body_box.append(&progress_box);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&body_box));
    dialog.set_child(Some(&toolbar));

    let state = Rc::new(PrintDialogState {
        pdf_path,
        is_encrypted,
        doc,
        total_pdf_pages,
        printers,
        active_printer_idx: RefCell::new(idx),
        options: RefCell::new(initial_opts),
        sheets: RefCell::new(initial_sheets),
        range_invalid: Cell::new(false),
        preview_pos: Cell::new(0),
        zoom: Cell::new(ZoomState::Fit),
        render_gen: Cell::new(0),
        rendered_key: RefCell::new((Vec::new(), 0)),
        zoom_debounce_id: RefCell::new(None),
        printing: Cell::new(false),
        cancel_flag: RefCell::new(None),
        rebuilding_options: Cell::new(false),
        drag_start_h: Cell::new(0.0),
        drag_start_v: Cell::new(0.0),
        dragging: Cell::new(false),
        dialog: dialog.clone(),
        parent_window: parent.clone(),
        toast_overlay: toast_overlay.clone(),
        print_btn,
        cancel_btn,
        preview_scroll,
        preview_viewport,
        canvas_box,
        aspect_frame,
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
        media_source_choices: RefCell::new(Vec::new()),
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
        request_cancel_or_close(&st);
    });

    let st = Rc::clone(state);
    state.dialog.connect_closed(move |_| {
        if let Some(src) = st.zoom_debounce_id.borrow_mut().take() {
            src.remove();
        }
        if let Some(flag) = st.cancel_flag.borrow().as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    });

    let st = Rc::clone(state);
    state.prev_btn.connect_clicked(move |_| {
        go_prev_page(&st);
    });

    let st = Rc::clone(state);
    state.next_btn.connect_clicked(move |_| {
        go_next_page(&st);
    });

    let st = Rc::clone(state);
    state.zoom_fit_btn.connect_clicked(move |_| {
        zoom_reset(&st);
    });

    let st = Rc::clone(state);
    state.zoom_in_btn.connect_clicked(move |_| {
        zoom_in(&st);
    });

    let st = Rc::clone(state);
    state.zoom_out_btn.connect_clicked(move |_| {
        zoom_out(&st);
    });

    let key_ctrl = gtk::EventControllerKey::new();
    let st = Rc::clone(state);
    key_ctrl.connect_key_pressed(move |_, key, _, mods| {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        if key == gdk::Key::Escape {
            request_cancel_or_close(&st);
            return glib::Propagation::Stop;
        }
        if ctrl && matches!(key, gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add) {
            zoom_in(&st);
            return glib::Propagation::Stop;
        }
        if ctrl && matches!(key, gdk::Key::minus | gdk::Key::KP_Subtract) {
            zoom_out(&st);
            return glib::Propagation::Stop;
        }
        if ctrl && matches!(key, gdk::Key::_0 | gdk::Key::KP_0) {
            zoom_reset(&st);
            return glib::Propagation::Stop;
        }
        if ctrl && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
            if st.print_btn.is_sensitive() {
                start_pdf_print(&st);
            }
            return glib::Propagation::Stop;
        }

        let in_text_entry = st
            .dialog
            .root()
            .and_then(|root| root.focus())
            .is_some_and(|w| w.is::<gtk::Editable>() || w.is::<gtk::Text>());

        if matches!(key, gdk::Key::Page_Up) || (!in_text_entry && key == gdk::Key::Left) {
            go_prev_page(&st);
            return glib::Propagation::Stop;
        }
        if matches!(key, gdk::Key::Page_Down) || (!in_text_entry && key == gdk::Key::Right) {
            go_next_page(&st);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    state.dialog.add_controller(key_ctrl);

    let scroll_ctrl = gtk::EventControllerScroll::builder()
        .flags(gtk::EventControllerScrollFlags::VERTICAL)
        .propagation_phase(gtk::PropagationPhase::Capture)
        .build();
    let st = Rc::clone(state);
    scroll_ctrl.connect_scroll(move |ctrl, _dx, dy| {
        let mods = ctrl.current_event_state();
        if mods.contains(gdk::ModifierType::CONTROL_MASK) {
            if dy < 0.0 {
                zoom_in(&st);
            } else if dy > 0.0 {
                zoom_out(&st);
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    state.preview_viewport.add_controller(scroll_ctrl);

    let drag = gtk::GestureDrag::builder().button(1).build();
    let st = Rc::clone(state);
    drag.connect_drag_begin(move |_, _, _| {
        let hadj = st.preview_scroll.hadjustment();
        let vadj = st.preview_scroll.vadjustment();
        let can_pan = hadj.upper() > hadj.page_size() + 1.0 || vadj.upper() > vadj.page_size() + 1.0;
        if can_pan {
            st.drag_start_h.set(hadj.value());
            st.drag_start_v.set(vadj.value());
            st.dragging.set(true);
            st.preview_viewport.set_cursor_from_name(Some("grabbing"));
        } else {
            st.dragging.set(false);
        }
    });

    let st = Rc::clone(state);
    drag.connect_drag_update(move |_, offset_x, offset_y| {
        if !st.dragging.get() {
            return;
        }
        let hadj = st.preview_scroll.hadjustment();
        let vadj = st.preview_scroll.vadjustment();
        let new_h = clamp_pan_offset(
            st.drag_start_h.get(),
            offset_x,
            hadj.lower(),
            hadj.upper(),
            hadj.page_size(),
        );
        let new_v = clamp_pan_offset(
            st.drag_start_v.get(),
            offset_y,
            vadj.lower(),
            vadj.upper(),
            vadj.page_size(),
        );
        hadj.set_value(new_h);
        vadj.set_value(new_v);
    });

    let st = Rc::clone(state);
    drag.connect_drag_end(move |_, _, _| {
        st.dragging.set(false);
        let cursor = match st.zoom.get() {
            ZoomState::Scale(_) => Some("grab"),
            ZoomState::Fit => None,
        };
        st.preview_viewport.set_cursor_from_name(cursor);
    });
    state.preview_viewport.add_controller(drag);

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
    let media_source_choices = details.supported_media_sources();
    let dpi_choices = details.supported_dpis();
    let color_choices = details.supported_color_modes();
    let sides_choices = details.supported_sides();
    let media_type_choices = details.supported_media_types();
    let quality_choices = details.supported_qualities();

    *state.media_choices.borrow_mut() = media_choices.clone();
    *state.media_source_choices.borrow_mut() = media_source_choices.clone();
    *state.dpi_choices.borrow_mut() = dpi_choices.clone();
    *state.color_choices.borrow_mut() = color_choices.clone();
    *state.sides_choices.borrow_mut() = sides_choices.clone();
    *state.media_type_choices.borrow_mut() = media_type_choices.clone();
    *state.quality_choices.borrow_mut() = quality_choices.clone();

    let prefs = adw::PreferencesPage::new();

    // 1. Destination Printer
    let printer_group = adw::PreferencesGroup::builder()
        .title(tr("Printer"))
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
        let printer_row = build_combo_row(&tr("Destination"), &printer_labels, active_idx);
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
                let prev_subset = st.options.borrow().page_subset;
                let prev_reverse = st.options.borrow().reverse_order;
                let prev_nup = st.options.borrow().pages_per_sheet;
                let mut next_opts = PrintJobOptions::from_printer_details(&st.printers[new_idx].details);
                next_opts.page_range = prev_range;
                next_opts.copies = prev_copies.min(effective_max_copies(&st.printers[new_idx].details));
                next_opts.orientation = prev_orient;
                next_opts.scaling = prev_scale;
                next_opts.page_subset = prev_subset;
                next_opts.reverse_order = prev_reverse;
                next_opts.pages_per_sheet = prev_nup;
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
    let job_group = adw::PreferencesGroup::builder().title(tr("Job")).build();

    let max_copies = effective_max_copies(details) as f64;
    let adj = gtk::Adjustment::new(opts.copies.clamp(1, max_copies as i32) as f64, 1.0, max_copies, 1.0, 5.0, 0.0);
    let copies_row = adw::SpinRow::builder()
        .title(tr("Copies"))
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
        &tr("Pages"),
        &[tr("All Pages"), tr("Custom Range")],
        if is_custom_range { 1 } else { 0 },
    );
    let range_entry = adw::EntryRow::builder()
        .title(tr("Page Range (e.g. 1-3, 5)"))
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
            st.options.borrow_mut().page_range.clear();
            recompute_sheets(&st, &range_err_c);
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

    let subsets = [PageSubset::All, PageSubset::Odd, PageSubset::Even];
    let subset_labels: Vec<String> = subsets.iter().map(|s| s.ui_label()).collect();
    let subset_sel = subsets.iter().position(|&s| s == opts.page_subset).unwrap_or(0);
    let page_set_row = build_combo_row(&tr("Page Set"), &subset_labels, subset_sel);
    let st = Rc::clone(state);
    let range_err_c = range_err.clone();
    page_set_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = (row.selected() as usize).min(2);
        st.options.borrow_mut().page_subset = subsets[idx];
        recompute_sheets(&st, &range_err_c);
    });
    job_group.add(&page_set_row);

    let reverse_row = adw::SwitchRow::builder()
        .title(tr("Reverse Order"))
        .subtitle(tr("Print pages from last to first"))
        .active(opts.reverse_order)
        .build();
    let st = Rc::clone(state);
    let range_err_c = range_err.clone();
    reverse_row.connect_active_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        st.options.borrow_mut().reverse_order = row.is_active();
        recompute_sheets(&st, &range_err_c);
    });
    job_group.add(&reverse_row);

    prefs.add(&job_group);

    // 3. Printer IPP Options
    let printer_opts_group = adw::PreferencesGroup::builder()
        .title(tr("Printer Options"))
        .description(tr("Live options advertised by the printer over IPP"))
        .build();

    let color_labels: Vec<String> = color_choices
        .iter()
        .map(|c| cups::friendly_option_ui_label(c))
        .collect();
    let color_sel = opts
        .color_mode
        .as_deref()
        .and_then(|c| color_choices.iter().position(|x| x.eq_ignore_ascii_case(c)))
        .unwrap_or(0);
    let color_row = build_combo_row(&tr("Color Mode"), &color_labels, color_sel);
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
        .map(|s| cups::friendly_option_ui_label(s))
        .collect();
    let sides_sel = opts
        .sides
        .as_deref()
        .and_then(|s| sides_choices.iter().position(|x| x.eq_ignore_ascii_case(s)))
        .unwrap_or(0);
    let sides_row = build_combo_row(&tr("Two-Sided"), &sides_labels, sides_sel);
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
            let media_ui = cups::friendly_media_ui_label(&m.keyword);
            if m.is_ready {
                tr_fmt("{media} (Loaded)", &[("media", &media_ui)])
            } else {
                media_ui
            }
        })
        .collect();
    let media_sel = opts
        .media
        .as_deref()
        .and_then(|kw| media_choices.iter().position(|m| m.keyword.eq_ignore_ascii_case(kw)))
        .unwrap_or(0);
    let media_row = build_combo_row(&tr("Paper Size"), &media_labels, media_sel);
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

    if !media_source_choices.is_empty() {
        let tray_labels: Vec<String> = media_source_choices
            .iter()
            .map(|s| cups::friendly_media_source_ui_label(s))
            .collect();
        let tray_sel = opts
            .media_source
            .as_deref()
            .and_then(|s| media_source_choices.iter().position(|x| x.eq_ignore_ascii_case(s)))
            .unwrap_or(0);
        let tray_row = build_combo_row(&tr("Paper Tray"), &tray_labels, tray_sel);
        tray_row.set_sensitive(media_source_choices.len() > 1);
        let st = Rc::clone(state);
        tray_row.connect_selected_notify(move |row| {
            if st.rebuilding_options.get() {
                return;
            }
            let idx = row.selected() as usize;
            if let Some(val) = st.media_source_choices.borrow().get(idx).cloned() {
                st.options.borrow_mut().media_source = Some(val);
            }
        });
        printer_opts_group.add(&tray_row);
    }

    if !media_type_choices.is_empty() {
        let mt_labels: Vec<String> = media_type_choices
            .iter()
            .map(|t| cups::friendly_option_ui_label(t))
            .collect();
        let mt_sel = opts
            .media_type
            .as_deref()
            .and_then(|t| media_type_choices.iter().position(|x| x.eq_ignore_ascii_case(t)))
            .unwrap_or(0);
        let mt_row = build_combo_row(&tr("Media Type"), &mt_labels, mt_sel);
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

    if details.supports_borderless {
        let borderless_row = adw::SwitchRow::builder()
            .title(tr("Borderless"))
            .subtitle(tr("Print to the edge of the paper"))
            .active(opts.borderless)
            .build();
        let st = Rc::clone(state);
        borderless_row.connect_active_notify(move |row| {
            if st.rebuilding_options.get() {
                return;
            }
            st.options.borrow_mut().borderless = row.is_active();
            update_nav_and_summary(&st);
            schedule_preview_render(&st);
        });
        printer_opts_group.add(&borderless_row);
    }

    let qual_labels: Vec<String> = quality_choices
        .iter()
        .map(|q| cups::friendly_option_ui_label(q))
        .collect();
    let qual_sel = opts
        .print_quality
        .as_deref()
        .and_then(|q| quality_choices.iter().position(|x| x.eq_ignore_ascii_case(q)))
        .unwrap_or(0);
    let qual_row = build_combo_row(&tr("Print Quality"), &qual_labels, qual_sel);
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

    let dpi_labels: Vec<String> = dpi_choices
        .iter()
        .map(|d| tr_fmt("{dpi} dpi", &[("dpi", &d.to_string())]))
        .collect();
    let dpi_sel = opts
        .resolution_dpi
        .and_then(|d| dpi_choices.iter().position(|&x| x == d))
        .unwrap_or(0);
    let dpi_row = build_combo_row(&tr("Resolution"), &dpi_labels, dpi_sel);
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

    // 4. Layout (Pages per Sheet, Orientation & Scaling)
    let layout_group = adw::PreferencesGroup::builder().title(tr("Layout")).build();

    let nups = [PagesPerSheet::One, PagesPerSheet::Two, PagesPerSheet::Four];
    let nup_labels: Vec<String> = nups.iter().map(|n| n.ui_label()).collect();
    let nup_sel = nups.iter().position(|&n| n == opts.pages_per_sheet).unwrap_or(0);
    let nup_row = build_combo_row(&tr("Pages per Sheet"), &nup_labels, nup_sel);
    let st = Rc::clone(state);
    let range_err_c = range_err.clone();
    nup_row.connect_selected_notify(move |row| {
        if st.rebuilding_options.get() {
            return;
        }
        let idx = (row.selected() as usize).min(2);
        st.options.borrow_mut().pages_per_sheet = nups[idx];
        recompute_sheets(&st, &range_err_c);
    });
    layout_group.add(&nup_row);

    let orients = [PageOrientation::Auto, PageOrientation::Portrait, PageOrientation::Landscape];
    let orient_labels: Vec<String> = orients.iter().map(|o| o.ui_label().to_string()).collect();
    let orient_sel = orients.iter().position(|&o| o == opts.orientation).unwrap_or(0);
    let orient_row = build_combo_row(&tr("Orientation"), &orient_labels, orient_sel);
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
    let scale_labels: Vec<String> = scalings.iter().map(|s| s.ui_label().to_string()).collect();
    let scale_sel = scalings.iter().position(|&s| s == opts.scaling).unwrap_or(0);
    let scale_row = build_combo_row(&tr("Scaling"), &scale_labels, scale_sel);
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

    if let Err(e) = pdf::build_print_sheets(state.total_pdf_pages, &opts) {
        let msg = if e.message == "No pages match the selected filter." {
            tr("No pages match the selected filter.")
        } else {
            e.message
        };
        range_err.set_label(&msg);
        range_err.set_visible(true);
        state.range_invalid.set(true);
    } else {
        state.range_invalid.set(false);
    }

    state.options_container.set_child(Some(&prefs));
    state.rebuilding_options.set(false);
}

fn recompute_sheets(state: &Rc<PrintDialogState>, err_label: &gtk::Label) {
    let opts = state.options.borrow().clone();
    match pdf::build_print_sheets(state.total_pdf_pages, &opts) {
        Ok(sheets) => {
            state.range_invalid.set(false);
            err_label.set_visible(false);
            let len = sheets.len();
            *state.sheets.borrow_mut() = sheets;
            if state.preview_pos.get() >= len {
                state.preview_pos.set(len.saturating_sub(1));
            }
            update_nav_and_summary(state);
            schedule_preview_render(state);
        }
        Err(e) => {
            state.range_invalid.set(true);
            if e.message == "No pages match the selected filter." {
                state.sheets.borrow_mut().clear();
                state.preview_pos.set(0);
                update_nav_and_summary(state);
                err_label.set_label(&tr("No pages match the selected filter."));
            } else {
                err_label.set_label(&e.message);
            }
            err_label.set_visible(true);
            state.print_btn.set_sensitive(false);
        }
    }
}

fn apply_page_range(state: &Rc<PrintDialogState>, spec: &str, err_label: &gtk::Label) {
    state.options.borrow_mut().page_range = spec.to_string();
    recompute_sheets(state, err_label);
}

fn format_sheet_pages(pages: &[usize]) -> String {
    match pages {
        [] => String::new(),
        [only] => (only + 1).to_string(),
        [a, b] => format!("{}, {}", a + 1, b + 1),
        many if many.windows(2).all(|w| w[1] == w[0] + 1) => {
            format!("{}–{}", many[0] + 1, many[many.len() - 1] + 1)
        }
        many => many
            .iter()
            .map(|p| (p + 1).to_string())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn active_sheet_dimensions(state: &PrintDialogState) -> (i32, i32, String) {
    let media_kw = state.options.borrow().media.clone();
    let choices = state.media_choices.borrow();
    if let Some(kw) = media_kw.as_deref()
        && let Some(m) = choices.iter().find(|c| c.keyword.eq_ignore_ascii_case(kw))
    {
        return (
            m.width_mm100,
            m.length_mm100,
            cups::friendly_media_ui_label(&m.keyword),
        );
    }
    if let Some(first) = choices.first() {
        return (
            first.width_mm100,
            first.length_mm100,
            cups::friendly_media_ui_label(&first.keyword),
        );
    }
    (
        21000,
        29700,
        cups::friendly_media_ui_label("iso_a4_210x297mm"),
    )
}

fn update_nav_and_summary(state: &Rc<PrintDialogState>) {
    let sheets = state.sheets.borrow();
    let count = sheets.len();
    let pos = state.preview_pos.get().min(count.saturating_sub(1));
    state.preview_pos.set(pos);

    let opts = state.options.borrow().clone();
    if count == 0 {
        state.page_label.set_label(&tr("No pages"));
        state.prev_btn.set_sensitive(false);
        state.next_btn.set_sensitive(false);
        state.print_btn.set_sensitive(false);
    } else {
        let pos_str = (pos + 1).to_string();
        let count_str = count.to_string();
        let label = if opts.pages_per_sheet == PagesPerSheet::One {
            let pdf_page_1 = sheets[pos][0] + 1;
            let pdf_page_str = pdf_page_1.to_string();
            if count == state.total_pdf_pages && pdf_page_1 == pos + 1 {
                tr_fmt(
                    "Page {pos} of {total}",
                    &[("pos", &pos_str), ("total", &count_str)],
                )
            } else {
                tr_fmt(
                    "Page {pos} of {total} (PDF p. {pdf_page})",
                    &[
                        ("pos", &pos_str),
                        ("total", &count_str),
                        ("pdf_page", &pdf_page_str),
                    ],
                )
            }
        } else {
            let pages_str = format_sheet_pages(&sheets[pos]);
            tr_fmt(
                "Sheet {pos} of {total} (PDF p. {pages})",
                &[
                    ("pos", &pos_str),
                    ("total", &count_str),
                    ("pages", &pages_str),
                ],
            )
        };
        state.page_label.set_label(&label);
        state.prev_btn.set_sensitive(pos > 0);
        state.next_btn.set_sensitive(pos + 1 < count);
        state
            .print_btn
            .set_sensitive(!state.printing.get() && !state.range_invalid.get());
    }

    if !state.printing.get() {
        let btn_label = if opts.pages_per_sheet == PagesPerSheet::One {
            let total_pages = count * opts.copies.max(1) as usize;
            let total_str = total_pages.to_string();
            ntr_fmt(
                "Print ({count} page)",
                "Print ({count} pages)",
                total_pages as u64,
                &[("count", &total_str)],
            )
        } else {
            let total_sheets = opts.sheet_count(count);
            let total_str = total_sheets.to_string();
            ntr_fmt(
                "Print ({count} sheet)",
                "Print ({count} sheets)",
                total_sheets as u64,
                &[("count", &total_str)],
            )
        };
        state.print_btn.set_label(&btn_label);
    }

    let idx = *state.active_printer_idx.borrow();
    let details = &state.printers[idx].details;
    let path_label = if details
        .document_formats
        .as_deref()
        .is_some_and(|f| f.to_ascii_lowercase().contains("image/pwg-raster"))
    {
        "PWG Raster".to_string()
    } else if details
        .document_formats
        .as_deref()
        .is_some_and(|f| f.to_ascii_lowercase().contains("image/urf"))
    {
        "Apple Raster (URF)".to_string()
    } else {
        tr("Direct PDF")
    };
    let dpi = opts.resolution_dpi.unwrap_or(300);
    let dpi_str = dpi.to_string();
    let (_, _, media_label) = active_sheet_dimensions(state);
    let color_label = opts
        .color_mode
        .as_deref()
        .map(cups::friendly_option_ui_label)
        .unwrap_or_else(|| cups::friendly_option_ui_label("auto"));

    let mut summary_parts = vec![tr_fmt(
        "{path} · {dpi} dpi · {media} · {color}",
        &[
            ("path", &path_label),
            ("dpi", &dpi_str),
            ("media", &media_label),
            ("color", &color_label),
        ],
    )];
    if opts.borderless && details.supports_borderless {
        summary_parts.push(tr("Borderless"));
    }
    if opts.pages_per_sheet != PagesPerSheet::One {
        summary_parts.push(opts.pages_per_sheet.ui_label());
    }
    if (opts.is_duplex() || opts.pages_per_sheet != PagesPerSheet::One) && count > 0 {
        let physical_sheets = opts.sheet_count(count);
        let sheets_str = physical_sheets.to_string();
        summary_parts.push(ntr_fmt(
            "{count} sheet",
            "{count} sheets",
            physical_sheets as u64,
            &[("count", &sheets_str)],
        ));
    }
    state.summary_label.set_label(&summary_parts.join(" · "));
}

fn apply_zoom(state: &Rc<PrintDialogState>) {
    let (base_w, base_h) = state
        .picture
        .paintable()
        .map(|p| (p.intrinsic_width(), p.intrinsic_height()))
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((905, 1280));
    let ratio = (base_w as f32 / base_h as f32).clamp(0.2, 5.0);
    state.aspect_frame.set_ratio(ratio);

    match state.zoom.get() {
        ZoomState::Fit => {
            state
                .preview_scroll
                .set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
            state.canvas_box.set_halign(gtk::Align::Fill);
            state.canvas_box.set_valign(gtk::Align::Fill);
            state.aspect_frame.set_obey_child(false);
            state.aspect_frame.set_hexpand(true);
            state.aspect_frame.set_vexpand(true);
            state.sheet_frame.set_hexpand(true);
            state.sheet_frame.set_vexpand(true);
            state.picture.set_content_fit(gtk::ContentFit::Fill);
            state.picture.set_can_shrink(true);
            state.picture.set_size_request(-1, -1);
            state.zoom_fit_btn.set_label(&tr("Fit"));
            state.preview_viewport.set_cursor_from_name(None);
        }
        ZoomState::Scale(factor) => {
            state
                .preview_scroll
                .set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
            state.canvas_box.set_halign(gtk::Align::Center);
            state.canvas_box.set_valign(gtk::Align::Center);
            state.aspect_frame.set_obey_child(true);
            state.aspect_frame.set_hexpand(false);
            state.aspect_frame.set_vexpand(false);
            state.sheet_frame.set_hexpand(false);
            state.sheet_frame.set_vexpand(false);
            state.picture.set_content_fit(gtk::ContentFit::Fill);
            state.picture.set_can_shrink(false);
            let scaled_w = ((base_w as f64) * factor * 0.6).round().max(100.0) as i32;
            let scaled_h = ((base_h as f64) * factor * 0.6).round().max(100.0) as i32;
            state.picture.set_size_request(scaled_w, scaled_h);
            state
                .zoom_fit_btn
                .set_label(&format!("{}%", (factor * 100.0).round() as i32));
            state.preview_viewport.set_cursor_from_name(Some("grab"));
        }
    }
}

fn target_preview_dim_px(state: &PrintDialogState) -> i32 {
    let scale = state.picture.scale_factor().max(1) as f64;
    let zoom_factor = match state.zoom.get() {
        ZoomState::Fit => 1.0,
        ZoomState::Scale(f) => f,
    };
    ((1280.0 * scale * zoom_factor).round() as i32).clamp(1280, 2560)
}

fn schedule_zoom_rerender(state: &Rc<PrintDialogState>) {
    if let Some(prev) = state.zoom_debounce_id.borrow_mut().take() {
        prev.remove();
    }
    let sheets = state.sheets.borrow();
    if sheets.is_empty() {
        return;
    }
    let pos = state.preview_pos.get().min(sheets.len() - 1);
    let sheet_pages = sheets[pos].clone();
    drop(sheets);

    let desired_dim = target_preview_dim_px(state);
    if *state.rendered_key.borrow() == (sheet_pages, desired_dim) {
        return;
    }

    let st = Rc::clone(state);
    let src_id = glib::timeout_add_local_once(Duration::from_millis(120), move || {
        *st.zoom_debounce_id.borrow_mut() = None;
        schedule_preview_render(&st);
    });
    *state.zoom_debounce_id.borrow_mut() = Some(src_id);
}

fn schedule_preview_render(state: &Rc<PrintDialogState>) {
    let sheets = state.sheets.borrow();
    if sheets.is_empty() {
        return;
    }
    let pos = state.preview_pos.get().min(sheets.len() - 1);
    let sheet_pages = sheets[pos].clone();
    drop(sheets);

    let max_dim_px = target_preview_dim_px(state);
    let generation = state.render_gen.get().wrapping_add(1);
    state.render_gen.set(generation);
    state.preview_spinner.set_visible(true);

    let doc = Arc::clone(&state.doc);
    let opts = state.options.borrow().clone();
    let idx = *state.active_printer_idx.borrow();
    let margins = state.printers[idx]
        .details
        .effective_margins_mm100(opts.borderless);
    let (sheet_w, sheet_h, _) = active_sheet_dimensions(state);
    let rendered_sheet_pages = sheet_pages.clone();
    let st = Rc::clone(state);

    bg::spawn_once(
        move || {
            let guard = doc.lock().unwrap();
            guard.render_preview_sheet(
                &sheet_pages,
                sheet_w,
                sheet_h,
                margins,
                max_dim_px as u32,
                &opts,
            )
        },
        move |result| {
            if st.render_gen.get() != generation {
                return;
            }
            st.preview_spinner.set_visible(false);
            if let Ok(page) = result {
                *st.rendered_key.borrow_mut() = (rendered_sheet_pages, max_dim_px);
                let texture = page.to_texture();
                st.picture.set_paintable(Some(&texture));
                apply_zoom(&st);
            }
        },
    );
}

fn request_cancel_or_close(state: &Rc<PrintDialogState>) {
    if !state.printing.get() {
        state.dialog.close();
        return;
    }
    if let Some(flag) = state.cancel_flag.borrow().as_ref() {
        flag.store(true, Ordering::Relaxed);
        state.cancel_btn.set_sensitive(false);
        state.progress_label.set_label(&tr("Canceling print job…"));
    }
}

fn start_pdf_print(state: &Rc<PrintDialogState>) {
    if state.printing.get() || state.sheets.borrow().is_empty() {
        return;
    }
    let cancel_flag = Arc::new(AtomicBool::new(false));
    *state.cancel_flag.borrow_mut() = Some(Arc::clone(&cancel_flag));
    state.printing.set(true);
    state.print_btn.set_sensitive(false);
    state.cancel_btn.set_sensitive(true);
    state.options_container.set_sensitive(false);
    state.print_btn.set_label(&tr("Printing…"));
    state.progress_bar.set_fraction(0.0);
    state.progress_label.set_label(&tr("Preparing print job…"));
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
    let doc = Arc::clone(&state.doc);
    let pdf_path = state.pdf_path.clone();
    let is_encrypted = state.is_encrypted;
    let opts = state.options.borrow().clone();
    let dry_run = crate::test_page::is_env_dry_run();
    let file_name = pdf_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("PDF")
        .to_string();
    let job_name = file_name.clone();

    let st_prog = Rc::clone(state);
    let st_done = Rc::clone(state);
    bg::spawn_stream(
        move |sender| {
            pdf::print_pdf_document(
                &uri,
                fallback.as_deref(),
                Some(&details),
                &doc,
                Some(&pdf_path),
                &job_name,
                is_encrypted,
                &opts,
                dry_run,
                None,
                &cancel_flag,
                &mut |step, total| {
                    sender.send((step, total));
                },
            )
        },
        move |(step, total)| {
            if st_prog
                .cancel_flag
                .borrow()
                .as_ref()
                .is_some_and(|f| f.load(Ordering::Relaxed))
            {
                return;
            }
            let frac = if total > 0 {
                (step as f64 / total as f64).clamp(0.0, 1.0)
            } else {
                0.0
            };
            st_prog.progress_bar.set_fraction(frac);
            st_prog.progress_label.set_label(&tr_fmt(
                "Rendering page {step} of {total}…",
                &[("step", &step.to_string()), ("total", &total.to_string())],
            ));
        },
        move |result| {
            st_done.printing.set(false);
            *st_done.cancel_flag.borrow_mut() = None;
            match result {
                Ok(summary) => {
                    let sheets_str = summary.total_sheets.to_string();
                    let msg = if dry_run {
                        ntr_fmt(
                            "Dry-run OK for \"{file}\" ({count} page · {format} · no job sent)",
                            "Dry-run OK for \"{file}\" ({count} pages · {format} · no job sent)",
                            summary.total_sheets as u64,
                            &[
                                ("file", &file_name),
                                ("count", &sheets_str),
                                ("format", &summary.result.document_format),
                            ],
                        )
                    } else {
                        let job_str = summary.result.job_id.to_string();
                        let dpi_str = summary.result.raster_config.xdpi.to_string();
                        ntr_fmt(
                            "Sent \"{file}\" to {printer} (Job #{job} · {count} page · {format} {dpi} dpi)",
                            "Sent \"{file}\" to {printer} (Job #{job} · {count} pages · {format} {dpi} dpi)",
                            summary.total_sheets as u64,
                            &[
                                ("file", &file_name),
                                ("printer", &printer_name),
                                ("job", &job_str),
                                ("count", &sheets_str),
                                ("format", &summary.result.document_format),
                                ("dpi", &dpi_str),
                            ],
                        )
                    };
                    st_done.dialog.close();
                    let toast = adw::Toast::new(&msg);
                    toast.set_timeout(6);
                    st_done.toast_overlay.add_toast(toast);
                }
                Err(PdfPrintError::Canceled) => {
                    st_done.progress_box.set_visible(false);
                    st_done.cancel_btn.set_sensitive(true);
                    st_done.options_container.set_sensitive(true);
                    update_nav_and_summary(&st_done);
                    let toast = adw::Toast::new(&tr("Print job canceled."));
                    toast.set_timeout(4);
                    st_done.toast_overlay.add_toast(toast);
                }
                Err(PdfPrintError::Cups(err)) => {
                    st_done.progress_box.set_visible(false);
                    st_done.cancel_btn.set_sensitive(true);
                    st_done.options_container.set_sensitive(true);
                    update_nav_and_summary(&st_done);
                    show_error_dialog(&st_done.parent_window, &tr("PDF Print Failed"), &err.message);
                }
            }
        },
    );
}

fn show_error_dialog(parent: &adw::ApplicationWindow, heading: &str, body: &str) {
    let err_dialog = adw::AlertDialog::builder()
        .heading(heading)
        .body(body)
        .build();
    err_dialog.add_response("close", &tr("OK"));
    err_dialog.set_default_response(Some("close"));
    err_dialog.set_close_response("close");
    err_dialog.present(Some(parent));
}

fn effective_max_copies(details: &PrinterDetails) -> i32 {
    if details.copies_max > 1 {
        details.copies_max.clamp(1, 999)
    } else if cups::supports_driverless_raster(details) {
        99
    } else {
        1
    }
}

fn go_prev_page(state: &Rc<PrintDialogState>) {
    let pos = state.preview_pos.get();
    if pos > 0 {
        state.preview_pos.set(pos - 1);
        update_nav_and_summary(state);
        schedule_preview_render(state);
    }
}

fn go_next_page(state: &Rc<PrintDialogState>) {
    let len = state.sheets.borrow().len();
    let pos = state.preview_pos.get();
    if pos + 1 < len {
        state.preview_pos.set(pos + 1);
        update_nav_and_summary(state);
        schedule_preview_render(state);
    }
}

fn zoom_reset(state: &Rc<PrintDialogState>) {
    state.zoom.set(ZoomState::Fit);
    apply_zoom(state);
    schedule_zoom_rerender(state);
}

fn zoom_in(state: &Rc<PrintDialogState>) {
    state.zoom.set(next_zoom_in(state.zoom.get()));
    apply_zoom(state);
    schedule_zoom_rerender(state);
}

fn zoom_out(state: &Rc<PrintDialogState>) {
    state.zoom.set(next_zoom_out(state.zoom.get()));
    apply_zoom(state);
    schedule_zoom_rerender(state);
}

fn next_zoom_in(current: ZoomState) -> ZoomState {
    let next = match current {
        ZoomState::Fit => 1.25,
        ZoomState::Scale(z) => (z + 0.25).min(2.5),
    };
    ZoomState::Scale(next)
}

fn next_zoom_out(current: ZoomState) -> ZoomState {
    let next = match current {
        ZoomState::Fit => 0.75,
        ZoomState::Scale(z) => (z - 0.25).max(0.5),
    };
    ZoomState::Scale(next)
}

fn clamp_pan_offset(
    start: f64,
    drag_offset: f64,
    lower: f64,
    upper: f64,
    page_size: f64,
) -> f64 {
    let max_val = (upper - page_size).max(lower);
    (start - drag_offset).clamp(lower, max_val)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cups::PrinterState;

    fn sample_printer_details(copies_max: i32, formats: Option<&str>) -> PrinterDetails {
        PrinterDetails {
            active_uri: "ipps://192.168.15.161:631/ipp/print".to_string(),
            resolved_ip: "192.168.15.161".to_string(),
            name: Some("Mock".to_string()),
            make_and_model: Some("Mock".to_string()),
            info: None,
            location: None,
            uuid: None,
            firmware: None,
            supply_info_uri: None,
            more_info_uri: None,
            state: PrinterState::Idle,
            state_reasons: None,
            color_mode_default: None,
            document_formats: formats.map(str::to_string),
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
            copies_max,
            supports_create_job: true,
            operations_supported: None,
            identify_actions: None,
            supports_identify_printer: false,
            markers: Vec::new(),
        }
    }

    #[test]
    fn test_effective_max_copies() {
        assert_eq!(
            effective_max_copies(&sample_printer_details(99, Some("image/pwg-raster"))),
            99
        );
        assert_eq!(
            effective_max_copies(&sample_printer_details(5000, Some("application/pdf"))),
            999
        );
        assert_eq!(
            effective_max_copies(&sample_printer_details(1, Some("image/urf"))),
            99
        );
        assert_eq!(
            effective_max_copies(&sample_printer_details(1, Some("application/pdf"))),
            1
        );
    }

    #[test]
    fn test_clamp_pan_offset() {
        // Mid-range drag: dragging right (positive offset) moves scroll left
        assert_eq!(clamp_pan_offset(200.0, 40.0, 0.0, 800.0, 500.0), 160.0);
        // Dragging past top/left clamps at lower bound (0.0)
        assert_eq!(clamp_pan_offset(30.0, 100.0, 0.0, 800.0, 500.0), 0.0);
        // Dragging past bottom/right clamps at upper - page_size (300.0)
        assert_eq!(clamp_pan_offset(200.0, -250.0, 0.0, 800.0, 500.0), 300.0);
        // Non-scrollable viewport always clamps at lower bound
        assert_eq!(clamp_pan_offset(0.0, -50.0, 0.0, 400.0, 500.0), 0.0);
    }

    #[test]
    fn test_format_sheet_pages() {
        assert_eq!(format_sheet_pages(&[]), "");
        assert_eq!(format_sheet_pages(&[0]), "1");
        assert_eq!(format_sheet_pages(&[0, 1]), "1, 2");
        assert_eq!(format_sheet_pages(&[0, 1, 2, 3]), "1–4");
        assert_eq!(format_sheet_pages(&[0, 2, 4]), "1, 3, 5");
    }

    #[test]
    fn test_zoom_stepping() {
        assert!(matches!(next_zoom_in(ZoomState::Fit), ZoomState::Scale(z) if (z - 1.25).abs() < 1e-6));
        assert!(matches!(next_zoom_in(ZoomState::Scale(2.5)), ZoomState::Scale(z) if (z - 2.5).abs() < 1e-6));
        assert!(matches!(next_zoom_out(ZoomState::Fit), ZoomState::Scale(z) if (z - 0.75).abs() < 1e-6));
        assert!(matches!(next_zoom_out(ZoomState::Scale(0.5)), ZoomState::Scale(z) if (z - 0.5).abs() < 1e-6));
    }
}
