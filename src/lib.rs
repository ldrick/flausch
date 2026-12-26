#[cfg(target_os = "android")]
mod a11y;
mod abbreviations;
mod changes;
mod model;
mod pdf;
mod photo;
mod platform;
mod storage;
mod units;

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use model::{
    HookSpec, Library, Measure, PartSpec, PatternPdf, Pdf, Settings, YarnLineSpec, YarnSpec,
    YarnUnit,
};
use platform::{DocumentKind, PickResult};
use storage::{Backup, BackupError, Storage};
use units::{Numbers, Units, decimals, parse_decimal, to_units};

slint::include_modules!();

pub fn run() -> Result<(), slint::PlatformError> {
    let app = App::new()?;
    let data_dir = platform::data_dir();
    // `flausch pattern.pdf` offers the PDF like Android's "Open with".
    #[cfg(not(target_os = "android"))]
    if let Some(path) = std::env::args_os().nth(1) {
        receive_file(&data_dir, std::path::Path::new(&path));
    }
    start(&app, data_dir)?;
    #[cfg(target_os = "android")]
    a11y::start(&app);
    app.run()?;
    stop();
    Ok(())
}

/// Loads the data in `data_dir` and connects it to `app` on the current thread.
/// `run` uses it, and the integration tests drive the app through it with Slint's testing backend.
pub fn start(app: &App, data_dir: PathBuf) -> Result<(), slint::PlatformError> {
    let storage = Storage::new(data_dir).map_err(|e| {
        slint::PlatformError::Other(format!("cannot create the data directory: {e}"))
    })?;

    let renderer = pdf::Renderer::new(|rendered| {
        let _ = slint::invoke_from_event_loop(move || {
            with(|c| c.pdf_rendered(rendered));
        });
    });

    let covers = pdf::Covers::new(|| {
        let _ = slint::invoke_from_event_loop(|| {
            with(|c| c.refresh());
        });
    });

    let thumbs = photo::Thumbs::new(|| {
        let _ = slint::invoke_from_event_loop(|| {
            with(|c| c.refresh_photos());
        });
    });

    let photo_loader = photo::Loader::new(|loaded| {
        let _ = slint::invoke_from_event_loop(move || {
            with(|c| c.photo_loaded(loaded));
        });
    });

    let newer_data = storage.has_newer_data();
    let controller = Controller {
        app: app.as_weak(),
        library: storage.load_library(),
        settings: storage.load_settings(),
        storage,
        nav: vec![Screen::List],
        current: None,
        folder: None,
        yarn_line: None,
        pattern: None,
        reading: None,
        new_pattern: None,
        pdf: PdfSession::default(),
        renderer,
        covers,
        thumbs,
        photo_loader,
        photo_serial: 0,
        save_timer: slint::Timer::default(),
        ticker: slint::Timer::default(),
        screen_on: None,
        volume_keys: None,
        incoming: None,
        new_pdf: None,
        new_parts: Vec::new(),
        reminders: Vec::new(),
        decimal_comma: false,
        numbers: Numbers::ENGLISH,
        imperial: false,
        last_back: None,
        from_drawer: None,
    };
    CONTROLLER.with_borrow_mut(|c| *c = Some(controller));
    with(|c| {
        c.apply_motion();
        c.apply_settings();
        c.refresh();
        c.create_missing_covers();
        c.create_missing_thumbs();
        c.app()
            .global::<Store>()
            .set_has_camera(platform::has_camera());
        c.check_incoming();
        if newer_data {
            c.notify(Notice::DataTooNew);
        }
    });
    connect(app);
    platform::set_dark_theme(app.global::<Theme>().get_dark());
    Ok(())
}

/// Writes pending changes and disconnects the app started with `start`.
pub fn stop() {
    with(Controller::flush);
    CONTROLLER.with_borrow_mut(Option::take);
}

/// Copies `path` to where a PDF from another app waits for the user (`Storage::incoming_paths`).
#[cfg(not(target_os = "android"))]
fn receive_file(data_dir: &std::path::Path, path: &std::path::Path) {
    let (pdf, title) = Storage::incoming_paths(data_dir);
    let name = path
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned());
    let result = std::fs::create_dir_all(data_dir)
        .and_then(|()| std::fs::copy(path, &pdf))
        .and_then(|_| std::fs::write(&title, name));
    if let Err(e) = result {
        eprintln!("flausch: cannot open {}: {e}", path.display());
    }
}

/// The app came back to the foreground: a PDF from another app may be waiting, and the animation setting may
/// have changed meanwhile.
#[cfg_attr(
    not(target_os = "android"),
    allow(dead_code, reason = "used on Android")
)]
fn resumed() {
    with(|c| {
        c.apply_motion();
        c.check_incoming();
    });
}

/// Volume up (`true`) or down was pressed while `platform::set_volume_keys` was on.
#[cfg_attr(
    not(target_os = "android"),
    allow(dead_code, reason = "used on Android")
)]
fn volume_key(up: bool) {
    with(|c| c.volume_key(up));
}

#[cfg(target_os = "android")]
// android-activity declares this as `extern "Rust"` and looks it up by name.
#[allow(unsafe_code, clippy::no_mangle_with_rust_abi)]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    // A PDF opened with or shared to Flausch starts a second activity. It only hands the file
    // over to the app and brings that to the front.
    if platform::receive_document(&app) {
        return;
    }
    platform::init(app.clone());
    slint::android::init(app).unwrap();
    run().unwrap();
}

thread_local! {
    // Lives on the UI thread. Callbacks from other threads go through `invoke_from_event_loop`.
    // The allow works around a clippy false positive on aarch64-linux-android (it is already `const`).
    #[allow(clippy::missing_const_for_thread_local)]
    static CONTROLLER: RefCell<Option<Controller>> = const { RefCell::new(None) };
}

thread_local! {
    /// `Controller::units` for pure callbacks, which run while the UI renders.
    static UNITS: std::cell::Cell<Units> = const {
        std::cell::Cell::new(Units { imperial: false, decimal_comma: false })
    };
    /// `Controller::numbers` for pure callbacks.
    static NUMBERS: std::cell::Cell<Numbers> = const { std::cell::Cell::new(Numbers::ENGLISH) };
}

fn with<R>(f: impl FnOnce(&mut Controller) -> R) -> Option<R> {
    CONTROLLER.with_borrow_mut(|c| c.as_mut().map(f))
}

fn connect(app: &App) {
    let store = app.global::<Store>();
    store.on_back(|| with(Controller::back).unwrap_or(false));
    store.on_open_settings(|| {
        with(|c| c.open_page(Screen::Settings));
    });
    store.on_open_page(|screen| {
        with(|c| c.open_page(screen));
    });
    store.on_open_tab(|screen| {
        with(|c| c.open_tab(screen));
    });
    store.on_hook_query_changed(|| {
        with(|c| c.refresh());
    });
    store.on_abbreviation_query_changed(|| {
        with(Controller::search_abbreviations);
    });
    store.on_open_url(|url| platform::open_url(&url));
    store.on_open_project(|id| {
        with(|c| c.open_project(id as u64));
    });
    store.on_create_project(|form| {
        with(|c| c.create_project(&form));
    });
    store.on_edit_project(|name| {
        with(|c| c.edit_project(&name));
    });
    store.on_delete_project(|| {
        with(Controller::delete_project);
    });
    store.on_set_status(|status| {
        with(|c| c.set_status(status.into()));
    });
    store.on_set_notes(|notes| {
        with(|c| c.set_notes(&notes));
    });
    store.on_open_folder(|id| {
        with(|c| c.open_folder(id as u64));
    });
    store.on_create_folder(|name| {
        with(|c| c.create_folder(&name));
    });
    store.on_rename_folder(|name| {
        with(|c| c.rename_folder(&name));
    });
    store.on_delete_folder(|| {
        with(Controller::delete_folder);
    });
    store.on_move_to_folder(|project, folder| {
        with(|c| c.move_to_folder(project as u64, folder as u64));
    });
    store.on_set_status_filter(|filter| {
        with(|c| c.set_status_filter(filter.into()));
    });
    store.on_set_project_sort(|sort| {
        with(|c| c.set_project_sort(sort.into()));
    });
    store.on_move_project(|id, by| {
        with(|c| c.move_project(id as u64, by));
    });
    store.on_query_changed(|| {
        with(|c| c.refresh());
    });
    connect_parts(&store);
    connect_pdf_and_settings(&store);
    connect_patterns(&store);
    connect_photos(&store);
    connect_time(&store);
    connect_materials(&store);
    connect_yarn_settings(&store);
}

/// The pattern library.
/// Parts, their reminders and the row counter.
fn connect_parts(store: &Store) {
    store.on_select_part(|id| {
        with(|c| c.select_part(id as u64));
    });
    store.on_continue_project(|id| {
        with(|c| c.continue_project(id as u64));
    });
    store.on_open_part(|id| {
        with(|c| c.open_part(id as u64));
    });
    store.on_add_part(|form| {
        with(|c| c.add_part(&form));
    });
    store.on_edit_part(|part, form| {
        with(|c| c.edit_part(part as u64, &form));
    });
    store.on_edit_reminders(|part| {
        with(|c| c.edit_reminders(part as u64));
    });
    store.on_add_reminder(|form| {
        with(|c| c.add_reminder(&form));
    });
    store.on_edit_reminder(|index, form| {
        with(|c| c.edit_reminder(index as usize, &form));
    });
    store.on_remove_reminder(|index| {
        with(|c| c.remove_reminder(index as usize));
    });
    store.on_delete_part(|part| {
        with(|c| c.delete_part(part as u64));
    });
    store.on_increment(|| {
        with(|c| c.count(Library::increment));
    });
    store.on_decrement(|| {
        with(|c| c.count(Library::decrement));
    });
    store.on_reset(|| {
        with(|c| c.count(Library::reset));
    });
    store.on_next_piece(|| {
        with(|c| c.count(Library::next_piece));
    });
}

fn connect_patterns(store: &Store) {
    store.on_pattern_query_changed(|| {
        with(|c| c.refresh());
    });
    store.on_set_pattern_sort(|sort| {
        with(|c| {
            c.update_settings(|s| s.pattern_sort = sort.into());
            c.refresh();
        });
    });
    store.on_open_pattern(|id| {
        with(|c| c.open_pattern(id as u64));
    });
    store.on_create_pattern(|name| {
        with(|c| c.create_pattern(&name));
    });
    store.on_rename_pattern(|name| {
        with(|c| c.rename_pattern(&name));
    });
    store.on_delete_pattern(|| {
        with(Controller::delete_pattern);
    });
    store.on_start_project(|| {
        with(Controller::start_project);
    });
    store.on_make_again(|| {
        with(Controller::make_again);
    });
    store.on_read_pattern(|| {
        with(Controller::read_pattern);
    });
    store.on_pick_new_pattern(|id| {
        with(|c| c.pick_new_pattern(id as u64));
    });
    store.on_discard_new_pattern(|| {
        with(Controller::discard_new_pattern);
    });
    store.on_incoming_to_new_pattern(|| {
        with(Controller::incoming_to_new_pattern);
    });
}

/// The stopwatch and the times of the current project.
fn connect_time(store: &Store) {
    store.on_toggle_timer(|| {
        with(Controller::toggle_timer);
    });
    store.on_set_time(|form| {
        with(|c| c.set_time(&form));
    });
    store.on_reset_time(|| {
        with(Controller::reset_time);
    });
    store.on_set_track_time(|on| {
        with(|c| c.set_track_time(on));
    });
}

/// The yarn stash and the crochet hooks.
fn connect_materials(store: &Store) {
    store.on_add_yarn_line(|form| {
        with(|c| c.add_yarn_line(&form));
    });
    store.on_edit_yarn_line(|id, form| {
        with(|c| c.edit_yarn_line(id as u64, &form));
    });
    store.on_delete_yarn_line(|id| {
        with(|c| c.delete_yarn_line(id as u64));
    });
    store.on_open_yarn_line(|id| {
        with(|c| c.open_yarn_line(id as u64));
    });
    store.on_add_yarn(|form| {
        with(|c| c.add_yarn(&form));
    });
    store.on_edit_yarn(|id, form| {
        with(|c| c.edit_yarn(id as u64, &form));
    });
    store.on_delete_yarn(|id| {
        with(|c| c.delete_yarn(id as u64));
    });
    store.on_yarn_query_changed(|| {
        with(|c| c.refresh());
    });
    store.on_set_yarn_brand_filter(|brand| {
        with(|c| {
            c.app().global::<Store>().set_yarn_brand_filter(brand);
            c.refresh();
        });
    });
    store.on_set_yarn_units(|id, units| {
        with(|c| c.set_yarn_units(id as u64, units.max(0) as u32));
    });
    store.on_suggest_brand(|typed| {
        with(|c| c.suggest(c.library.brands(), &typed));
    });
    store.on_suggest_hook_brand(|typed| {
        with(|c| c.suggest(c.library.hook_brands(), &typed));
    });
    store.on_suggest_hook_kind(|brand, typed| {
        with(|c| c.suggest(c.library.hook_kinds(&brand), &typed));
    });
    store.on_add_hook(|form| {
        with(|c| c.add_hook(&form));
    });
    store.on_edit_hook(|id, form| {
        with(|c| c.edit_hook(id as u64, &form));
    });
    store.on_delete_hook(|id| {
        with(|c| c.delete_hook(id as u64));
    });
    store.on_set_project_yarn(|yarn, units| {
        with(|c| c.set_project_yarn(yarn as u64, units.max(0) as u32));
    });
    store.on_set_project_yarn_text(|yarn, text| {
        with(|c| c.set_project_yarn_text(yarn as u64, &text));
    });
    store.on_valid_yarn_amount(|text, unit, in_grams| {
        yarn_amount(UNITS.get(), &text, unit.max(1) as u32, in_grams).is_some()
    });
    store.on_amount_text(|units, unit, in_grams| {
        let (units, unit, shown) = (units.max(0) as u32, unit.max(1) as u32, UNITS.get());
        let text = if in_grams {
            shown.weight(units)
        } else {
            format_skeins(units, unit, shown.decimal_comma)
        };
        NUMBERS.get().group(&text).into()
    });
    store.on_percent(|n| NUMBERS.get().percent(n).into());
    store.on_set_project_hook(|hook, used| {
        with(|c| c.set_project_hook(hook as u64, used));
    });
    store.on_us_hook_size(|text| us_size(parse_hook_size(&text)));
    store.on_valid_number(|kind, text| valid_number(UNITS.get(), kind, &text));
    store.on_valid_rows(|text| model::parse_rows(&text).is_some());
    store.on_time_section(|text, minutes| time_section(&text, minutes).into());
}

/// The yarn settings: count in skeins or grams, and grams and meters or ounces and yards.
fn connect_yarn_settings(store: &Store) {
    store.on_set_yarn_in_grams(|on| {
        with(|c| {
            c.update_settings(|s| {
                s.yarn_unit = if on {
                    YarnUnit::Grams
                } else {
                    YarnUnit::Skeins
                };
            });
            // Amounts are shown in the new unit.
            c.refresh();
        });
    });
    store.on_set_imperial(|on| {
        with(|c| {
            c.update_settings(|s| {
                s.measure = Some(if on {
                    Measure::Imperial
                } else {
                    Measure::Metric
                });
            });
            c.refresh();
        });
    });
}

fn connect_photos(store: &Store) {
    store.on_pick_photo(|| {
        with(|c| c.pick_photo(false));
    });
    store.on_take_photo(|| {
        with(|c| c.pick_photo(true));
    });
    store.on_open_photo(|index| {
        with(|c| c.open_photo(index));
    });
    store.on_open_photos(|| {
        with(|c| c.navigate(Screen::Photos));
    });
    store.on_show_photo(|index| {
        with(|c| {
            c.show_photo(index);
        });
    });
    store.on_delete_photo(|| {
        with(Controller::delete_photo);
    });
}

fn connect_pdf_and_settings(store: &Store) {
    store.on_pick_pdf(|| {
        with(Controller::pick_pdf);
    });
    store.on_pick_new_pdf(|| {
        with(Controller::pick_new_pdf);
    });
    store.on_discard_new_pdf(|| {
        with(Controller::discard_new_pdf);
    });
    store.on_add_new_part(|form| {
        with(|c| c.add_new_part(form));
    });
    store.on_remove_new_part(|index| {
        with(|c| c.remove_new_part(index));
    });
    store.on_discard_new_project(|| {
        with(Controller::discard_new_project);
    });
    store.on_remove_pdf(|| {
        with(Controller::remove_pdf);
    });
    store.on_open_pdf(|| {
        with(Controller::open_pdf);
    });
    store.on_pdf_view_changed(|page, zoom, scroll_x, scroll_y, width| {
        with(|c| c.pdf_view_changed(page, zoom, scroll_x, scroll_y, width));
    });
    store.on_pdf_line_shown(|visible, center| {
        with(|c| c.pdf_line_shown(visible, center));
    });
    store.on_pdf_line_moved(|line| {
        with(|c| c.pdf_line_moved(line));
    });
    store.on_dismiss_notice(|| {
        with(|c| c.notify(Notice::None));
    });
    store.on_set_language(|language| {
        with(|c| {
            c.update_settings(|s| s.language = language.into());
            // Hook sizes are formatted for the language.
            c.refresh();
        });
    });
    store.on_set_appearance(|appearance| {
        with(|c| c.update_settings(|s| s.appearance = appearance.into()));
    });
    store.on_dark_changed(platform::set_dark_theme);
    store.on_hide_text_handles(platform::hide_text_handles);
    store.on_clip_text_handles(platform::clip_text_handles);
    store.on_set_keep_screen_on(|on| {
        with(|c| c.update_settings(|s| s.keep_screen_on = on));
    });
    store.on_set_line_color(|color| {
        with(|c| c.update_settings(|s| s.line_color = color.into()));
    });
    store.on_set_volume_keys(|on| {
        with(|c| c.update_settings(|s| s.volume_keys = on));
    });
    store.on_set_haptics(|on| {
        with(|c| c.update_settings(|s| s.haptics = on));
    });
    store.on_tap_feedback(|| {
        with(|c| {
            if c.settings.haptics {
                platform::tap_feedback();
            }
        });
    });
    store.on_export_backup(|| {
        with(Controller::export_backup);
    });
    store.on_import_backup(|| {
        with(Controller::import_backup);
    });
    store.on_restore_backup(|| {
        with(Controller::restore_backup);
    });
    store.on_incoming_to_new_project(|| {
        with(Controller::incoming_to_new_project);
    });
    store.on_incoming_to_project(|id| {
        with(|c| c.incoming_to_project(id as u64));
    });
    store.on_discard_incoming(|| {
        with(Controller::discard_incoming);
    });
}

#[derive(Default)]
struct PdfSession {
    /// Serial of the newest render request; older results are dropped.
    serial: u64,
    /// Number of results shown so far, exposed to the UI as `PdfView.serial`.
    shown: i32,
    page_count: u32,
    view_width: f32,
    aspect: Option<f32>,
    /// Page and width of the newest render request.
    requested: Option<(u32, u32)>,
}

/// What became of a picked or taken photo.
#[derive(Debug)]
enum PhotoResult {
    /// Converted into the photo directory, with its thumbnail.
    Added,
    /// Not an image the app can read.
    Invalid,
    Failed(String),
    Cancelled,
}

struct Controller {
    app: slint::Weak<App>,
    storage: Storage,
    library: Library,
    settings: Settings,
    nav: Vec<Screen>,
    current: Option<u64>,
    /// The folder open on the project list; `None` is the top level.
    folder: Option<u64>,
    /// The yarn line on its page.
    yarn_line: Option<u64>,
    /// The pattern on its page.
    pattern: Option<u64>,
    /// The PDF view shows the pattern on its page, only to read it; where it is in the PDF isn't saved.
    reading: Option<Pdf>,
    /// The pattern picked from the library in the new project form.
    new_pattern: Option<u64>,
    pdf: PdfSession,
    renderer: pdf::Renderer,
    covers: pdf::Covers,
    thumbs: photo::Thumbs,
    photo_loader: photo::Loader,
    /// Serial of the newest photo shown in the viewer; older loads are dropped.
    photo_serial: u64,
    save_timer: slint::Timer,
    /// Shows the running stopwatch every second.
    ticker: slint::Timer,
    screen_on: Option<bool>,
    volume_keys: Option<bool>,
    /// Title of the PDF from another app that the incoming dialog asks about.
    incoming: Option<String>,
    /// File and title of the PDF picked in the new project form.
    new_pdf: Option<(String, String)>,
    /// Parts added in the new project form.
    new_parts: Vec<PartForm>,
    /// The reminders of the part dialog until it saves them.
    reminders: Vec<model::Reminder>,
    /// The language writes decimals with a comma (German).
    decimal_comma: bool,
    /// How numbers are shown: separators and percent (`units::Numbers`).
    numbers: Numbers,
    /// Yarn weights and lengths are shown in ounces and yards (`Settings::measure`).
    imperial: bool,
    last_back: Option<Instant>,
    /// A page opened from the drawer and the depth of `nav` with it on top: Back from it opens the
    /// drawer again.
    from_drawer: Option<(usize, Screen)>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}

impl Controller {
    fn app(&self) -> App {
        self.app.upgrade().expect("the app window is gone")
    }

    fn save(&mut self) {
        self.save_timer.stop();
        if let Err(e) = self.storage.save_library(&self.library) {
            eprintln!("flausch: cannot save projects: {e}");
        }
    }

    /// Saves after a short pause, for frequent changes like scrolling.
    fn save_later(&mut self) {
        self.save_timer
            .start(slint::TimerMode::SingleShot, Duration::from_secs(1), || {
                with(Controller::save);
            });
    }

    fn flush(&mut self) {
        if self.save_timer.running() {
            self.save();
        }
    }

    /// The projects in the list: filtered, searched and sorted. The search covers all folders.
    fn shown(&self) -> Vec<&model::Project> {
        let app = self.app();
        let store = app.global::<Store>();
        let query = store.get_query();
        let searching = !query.trim().is_empty();
        let names = store.get_status_names();
        let status_name = |status: model::Status| {
            let index = match status {
                model::Status::Planned => 0,
                model::Status::Active => 1,
                model::Status::Paused => 2,
                model::Status::Finished => 3,
            };
            names.row_data(index).unwrap_or_default()
        };
        self.library
            .sorted(self.settings.project_filter, self.settings.project_sort)
            .into_iter()
            .filter(|p| searching || p.folder == self.folder)
            .filter(|p| p.matches(&query, &status_name(p.status)))
            .collect()
    }

    fn project_items(&self, projects: &[&model::Project]) -> Vec<ProjectItem> {
        let group = |i: usize| projects[i].status.group();
        (0..projects.len())
            .map(|i| {
                let start = (0..i).rev().take_while(|&j| group(j) == group(i)).last();
                let end = (i + 1..projects.len())
                    .take_while(|&j| group(j) == group(i))
                    .last();
                ProjectItem {
                    group_start: start.unwrap_or(i) as i32,
                    group_end: end.unwrap_or(i) as i32,
                    ..self.project_item(projects[i])
                }
            })
            .collect()
    }

    fn refresh(&self) {
        let app = self.app();
        let store = app.global::<Store>();
        let query = store.get_query();
        let filter = self.settings.project_filter;
        // While searching, finished projects show up right in the list.
        let collapse = filter == model::StatusFilter::All && query.trim().is_empty();
        let (finished, shown): (Vec<_>, Vec<_>) = self
            .shown()
            .into_iter()
            .partition(|p| collapse && p.status == model::Status::Finished);
        store.set_projects(ModelRc::new(VecModel::from(self.project_items(&shown))));
        store.set_finished(ModelRc::new(VecModel::from(self.project_items(&finished))));
        store.set_has_projects(!self.library.projects.is_empty());
        let folders: Vec<FolderItem> = self
            .library
            .sorted_folders()
            .into_iter()
            .map(|f| self.folder_item(Some(f.id)))
            .collect();
        store.set_folders(ModelRc::new(VecModel::from(folders)));
        store.set_folder(self.folder_item(self.folder));
        store.set_show_folders(self.folder.is_none() && query.trim().is_empty());
        self.refresh_stash(&store);
        let hook_query = store.get_hook_query();
        let hooks: Vec<HookItem> = self
            .library
            .sorted_hooks()
            .into_iter()
            .filter(|h| h.matches(&hook_query))
            .map(|h| hook_item(h, self.decimal_comma))
            .collect();
        store.set_hooks(ModelRc::new(VecModel::from(hooks)));
        store.set_has_hooks(!self.library.hooks.is_empty());
        self.refresh_patterns(&store);
        if let Some(project) = self.current.and_then(|id| self.library.get(id)) {
            store.set_current(self.project_item(project));
            let parts: Vec<PartItem> = project.parts.iter().map(part_item).collect();
            store.set_parts(ModelRc::new(VecModel::from(parts)));
            store.set_part(project.active().map_or_default(part_item));
            self.refresh_time(&store, project);
            self.refresh_project_yarns(&store, project);
            let hooks: Vec<HookItem> = project
                .hooks
                .iter()
                .filter_map(|id| self.library.hooks.iter().find(|h| h.id == *id))
                .map(|h| hook_item(h, self.decimal_comma))
                .collect();
            store.set_current_hooks(ModelRc::new(VecModel::from(hooks)));
            let hooks: Vec<HookItem> = self
                .library
                .sorted_hooks()
                .into_iter()
                .filter(|h| !project.hooks.contains(&h.id))
                .map(|h| hook_item(h, self.decimal_comma))
                .collect();
            store.set_other_hooks(ModelRc::new(VecModel::from(hooks)));
        }
    }

    fn notify(&self, notice: Notice) {
        self.app().global::<Store>().set_notice(notice);
    }

    // Navigation

    fn screen(&self) -> Screen {
        *self.nav.last().unwrap_or(&Screen::List)
    }

    fn show(&mut self) {
        let screen = self.screen();
        let app = self.app();
        let store = app.global::<Store>();
        store.set_screen(screen);
        store.set_top_level(self.top_level());
        store.set_menu_page(self.nav.len() > self.menu_depth());
        store.set_menu_open(false);
        store.set_drawer_open(false);
        if screen == Screen::Project {
            self.refresh_photos();
        }
        self.update_keep_screen_on();
        self.update_volume_keys();
    }

    fn navigate(&mut self, screen: Screen) {
        if Self::is_tab(screen) && screen != self.screen() {
            self.app().global::<Store>().set_search_open(false);
        }
        if screen == Screen::Stash {
            let app = self.app();
            let store = app.global::<Store>();
            store.set_yarn_query("".into());
            store.set_yarn_brand_filter("".into());
            self.refresh();
        }
        if screen == Screen::Hooks {
            self.app().global::<Store>().set_hook_query("".into());
            self.refresh();
        }
        if screen == Screen::Patterns {
            self.app().global::<Store>().set_pattern_query("".into());
            self.refresh();
        }
        if screen == Screen::Abbreviations {
            self.app()
                .global::<Store>()
                .set_abbreviation_query("".into());
            self.search_abbreviations();
        }
        if self.screen() != screen {
            let drawer = self.app().global::<Store>().get_drawer_open();
            self.nav.push(screen);
            if drawer {
                self.from_drawer = Some((self.nav.len(), screen));
            }
            self.show();
        }
    }

    /// The main areas of the navigation bar: projects, patterns, and yarn and hooks under materials.
    fn is_tab(screen: Screen) -> bool {
        matches!(
            screen,
            Screen::List | Screen::Patterns | Screen::Stash | Screen::Hooks
        )
    }

    /// A main area opened from the navigation bar, not a page further in (e.g. the abbreviations from the
    /// PDF view): it shows the navigation bar and the menu button.
    fn top_level(&self) -> bool {
        match self.nav.as_slice() {
            [_] => true,
            [Screen::List, tab] => Self::is_tab(*tab),
            _ => false,
        }
    }

    /// A page of the menu (the drawer or the expanded rail).
    fn is_menu_page(screen: Screen) -> bool {
        matches!(
            screen,
            Screen::Abbreviations
                | Screen::Settings
                | Screen::About
                | Screen::Changelog
                | Screen::Donate
        )
    }

    /// The depth of `nav` without a page of the menu opened from a main area and its sub-pages; all of `nav`
    /// if there is none (e.g. the abbreviations from the PDF view).
    fn menu_depth(&self) -> usize {
        let tabs = self.nav.iter().take_while(|s| Self::is_tab(**s)).count();
        match self.nav.get(tabs) {
            Some(page) if Self::is_menu_page(*page) => tabs,
            _ => self.nav.len(),
        }
    }

    /// Opens a page of the menu or a sub-page. The rail stays beside them, so another page of the menu takes the
    /// place of the one shown: Back returns to the main area.
    fn open_page(&mut self, screen: Screen) {
        if Self::is_menu_page(screen) && screen != self.screen() {
            self.nav.truncate(self.menu_depth());
            self.app().global::<Store>().set_search_open(false);
        }
        self.navigate(screen);
    }

    /// Switches to a main area from the navigation bar. Back from there returns to the project list. Its
    /// search starts over; the projects tab again closes an open folder.
    fn open_tab(&mut self, screen: Screen) {
        if !Self::is_tab(screen) {
            return;
        }
        if self.screen() == screen && self.top_level() {
            if screen == Screen::List && self.folder.is_some() {
                self.open_folder(0);
            }
            return;
        }
        if self.screen() == Screen::Pdf {
            self.flush();
        }
        let app = self.app();
        let store = app.global::<Store>();
        store.set_query("".into());
        store.set_search_open(false);
        self.nav = vec![Screen::List];
        if screen == Screen::List {
            self.refresh();
            self.show();
        } else {
            self.navigate(screen);
        }
    }

    fn search_abbreviations(&mut self) {
        let app = self.app();
        let store = app.global::<Store>();
        let items: Vec<AbbreviationItem> = abbreviations::search(&store.get_abbreviation_query())
            .into_iter()
            .map(|t| AbbreviationItem {
                de: t.de.join(", ").into(),
                de_name: t.de_name.into(),
                us: t.us.into(),
                us_name: t.us_name.into(),
                uk: t.uk.into(),
                uk_name: t.uk_name.into(),
                uk_differs: t.uk_differs(),
            })
            .collect();
        store.set_abbreviations(ModelRc::new(VecModel::from(items)));
    }

    /// Closes a sheet over another one: the reminder over the part dialog, the library over the new project form, or
    /// the new pattern form over that.
    fn close_overlay(&mut self, store: &Store) -> bool {
        if store.get_reminder_open() {
            store.set_reminder_open(false);
            return true;
        }
        if store.get_new_pattern_open() {
            store.set_new_pattern_open(false);
            self.discard_new_pdf();
            self.new_parts.clear();
            self.show_new_parts();
            return true;
        }
        if store.get_pattern_picker_open() {
            store.set_pattern_picker_open(false);
            return true;
        }
        false
    }

    fn back(&mut self) -> bool {
        // With predictive back (targetSdk 34+), Android can deliver one press both as a key
        // event and through the OnBackInvokedCallback; Slint forwards both as Key.Back.
        let now = Instant::now();
        if self
            .last_back
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(300))
        {
            return true;
        }
        let app = self.app();
        let store = app.global::<Store>();
        if self.close_overlay(&store) {
            self.last_back = Some(now);
            return true;
        }
        if store.get_dialog() != DialogKind::None {
            match store.get_dialog() {
                DialogKind::IncomingPdf => self.discard_incoming(),
                DialogKind::Create | DialogKind::CreatePattern => self.discard_new_project(),
                _ => {}
            }
            store.set_dialog(DialogKind::None);
            self.last_back = Some(now);
            return true;
        }
        if store.get_menu_open() {
            store.set_menu_open(false);
            self.last_back = Some(now);
            return true;
        }
        if store.get_drawer_open() {
            store.set_drawer_open(false);
            self.last_back = Some(now);
            return true;
        }
        if self.screen() == Screen::Pdf && store.get_counter_expanded() {
            store.set_counter_expanded(false);
            self.last_back = Some(now);
            return true;
        }
        // Back closes the search of a main area or the glossary first. It stays open on the pages further in,
        // so it is still there when coming back.
        let open = (Self::is_tab(self.screen()) || self.screen() == Screen::Abbreviations)
            && store.get_search_open();
        if open {
            store.set_search_open(false);
        }
        let cleared = open
            | match self.screen() {
                Screen::List if !store.get_query().is_empty() => {
                    store.set_query("".into());
                    true
                }
                Screen::Stash if !store.get_yarn_query().is_empty() => {
                    store.set_yarn_query("".into());
                    true
                }
                Screen::Hooks if !store.get_hook_query().is_empty() => {
                    store.set_hook_query("".into());
                    true
                }
                Screen::Patterns if !store.get_pattern_query().is_empty() => {
                    store.set_pattern_query("".into());
                    true
                }
                Screen::Abbreviations if !store.get_abbreviation_query().is_empty() => {
                    store.set_abbreviation_query("".into());
                    self.search_abbreviations();
                    true
                }
                _ => false,
            };
        if cleared {
            self.last_back = Some(now);
            self.refresh();
            return true;
        }
        if self.screen() == Screen::List && self.folder.is_some() {
            self.last_back = Some(now);
            self.open_folder(0);
            return true;
        }
        if self.nav.len() <= 1 {
            return false;
        }
        self.last_back = Some(now);
        let drawer = self.from_drawer == Some((self.nav.len(), self.screen()));
        if drawer
            || self
                .from_drawer
                .is_some_and(|(depth, _)| depth > self.nav.len())
        {
            self.from_drawer = None;
        }
        if self.nav.pop() == Some(Screen::Pdf) {
            self.flush();
            self.reading = None;
        }
        self.refresh();
        self.show();
        store.set_drawer_open(drawer);
        true
    }

    fn update_keep_screen_on(&mut self) {
        let on = self.settings.keep_screen_on
            && matches!(self.screen(), Screen::Project | Screen::Part | Screen::Pdf);
        if self.screen_on != Some(on) {
            self.screen_on = Some(on);
            platform::keep_screen_on(on);
        }
    }

    /// The volume keys count while the part screen or the PDF view is shown.
    fn update_volume_keys(&mut self) {
        let on = self.settings.volume_keys
            && self.reading.is_none()
            && matches!(self.screen(), Screen::Part | Screen::Pdf);
        if self.volume_keys != Some(on) {
            self.volume_keys = Some(on);
            platform::set_volume_keys(on);
        }
    }

    fn volume_key(&mut self, up: bool) {
        let open = self.app().global::<Store>().get_dialog() != DialogKind::None;
        if self.volume_keys != Some(true) || open {
            return;
        }
        self.count(if up {
            Library::increment
        } else {
            Library::decrement
        });
    }

    // Projects

    /// Opens a project; from the page of its pattern, Back returns there.
    fn open_project(&mut self, id: u64) {
        if self.library.get(id).is_none() {
            return;
        }
        self.current = Some(id);
        if self.screen() == Screen::Pattern {
            self.nav.push(Screen::Project);
        } else {
            self.nav = vec![Screen::List, Screen::Project];
        }
        self.refresh();
        self.show();
    }

    /// Opens the pattern of a project straight from the list; Back returns to the list.
    fn continue_project(&mut self, id: u64) {
        if self.library.get(id).and_then(|p| p.pdf.as_ref()).is_none() {
            return self.open_project(id);
        }
        self.current = Some(id);
        self.nav = vec![Screen::List];
        self.refresh();
        self.open_pdf();
    }

    fn create_project(&mut self, form: &ProjectForm) {
        if form.name.trim().is_empty() {
            return;
        }
        let now = now();
        // From a pattern in the library, or with a new pattern of its own.
        let started = self
            .new_pattern
            .take()
            .and_then(|pattern| self.library.start_project(pattern, now));
        let id = if let Some(id) = started {
            self.library.rename(id, &form.name, now);
            id
        } else {
            self.library.create(&form.name, now)
        };
        self.library.move_to_folder(id, self.folder);
        self.library.set_status(id, form.status.into(), now);
        self.library.set_notes(id, &form.notes, now);
        self.discard_new_project();
        self.save();
        self.open_project(id);
    }

    fn edit_project(&mut self, name: &str) {
        let Some(id) = self.current else { return };
        if name.trim().is_empty() {
            return;
        }
        self.library.rename(id, name, now());
        self.save();
        self.refresh();
    }

    fn set_status_filter(&mut self, filter: model::StatusFilter) {
        self.update_settings(|s| s.project_filter = filter);
        self.refresh();
    }

    fn set_project_sort(&mut self, sort: model::ProjectSort) {
        self.update_settings(|s| s.project_sort = sort);
        self.refresh();
    }

    /// Moves a project `by` places in the shown list, but not out of its status group.
    fn move_project(&mut self, id: u64, by: i32) {
        let shown: Vec<_> = self
            .shown()
            .iter()
            .map(|p| (p.id, p.status.group()))
            .collect();
        let Some(index) = shown.iter().position(|&(p, _)| p == id) else {
            return;
        };
        let group = shown[index].1;
        let start = shown.iter().position(|&(_, g)| g == group).unwrap_or(index);
        let end = shown
            .iter()
            .rposition(|&(_, g)| g == group)
            .unwrap_or(index);
        let to = index.saturating_add_signed(by as isize).clamp(start, end);
        if to == index {
            return;
        }
        if self
            .library
            .move_project(id, shown[to].0, self.settings.project_sort)
        {
            self.update_settings(|s| s.project_sort = model::ProjectSort::Custom);
            self.save_later();
            self.refresh();
        }
    }

    fn set_status(&mut self, status: model::Status) {
        let Some(id) = self.current else { return };
        self.library.set_status(id, status, now());
        self.save();
        self.refresh();
    }

    fn set_notes(&mut self, notes: &str) {
        let Some(id) = self.current else { return };
        self.library.set_notes(id, notes, now());
        self.save();
        self.refresh();
    }

    fn toggle_timer(&mut self) {
        let Some(id) = self.current else { return };
        if self.library.get(id).is_some_and(|p| p.timer.is_some()) {
            self.library.stop_timer(id, now());
        } else {
            self.library.start_timer(id, now());
        }
        self.save();
        self.refresh();
    }

    fn set_time(&mut self, form: &TimeForm) {
        let Some(id) = self.current else { return };
        let time = parse_time(&form.hours, &form.minutes);
        let goal = parse_time(&form.goal_hours, &form.goal_minutes);
        self.library.set_time(id, time, goal, now());
        self.save();
        self.refresh();
    }

    fn set_track_time(&mut self, on: bool) {
        let Some(id) = self.current else { return };
        self.library.set_track_time(id, on, now());
        self.save();
        self.refresh();
    }

    fn reset_time(&mut self) {
        let Some(id) = self.current else { return };
        self.library.reset_time(id, now());
        self.save();
        self.refresh();
    }

    /// The time of the current project, and the ticker that shows a running stopwatch.
    fn refresh_time(&self, store: &Store, project: &model::Project) {
        store.set_project_time(time_item(project.elapsed(now()), project.time_goal));
        store.set_timer_running(project.timer.is_some());
        if project.timer.is_none() {
            self.ticker.stop();
        } else if !self.ticker.running() {
            self.ticker
                .start(slint::TimerMode::Repeated, Duration::from_secs(1), || {
                    with(Controller::tick);
                });
        }
    }

    /// Shows the running stopwatch.
    fn tick(&mut self) {
        let Some(project) = self.current.and_then(|id| self.library.get(id)) else {
            self.ticker.stop();
            return;
        };
        self.refresh_time(&self.app().global::<Store>(), project);
    }

    fn delete_project(&mut self) {
        let Some(id) = self.current.take() else {
            return;
        };
        // Its pattern and the PDF stay in the library.
        if let Some(project) = self.library.remove(id) {
            for photo in project.photos {
                self.storage.remove_photo(&photo.file);
            }
        }
        self.save();
        // Back to the pattern's page if it was opened from there, else to the list.
        match self.nav.iter().position(|&s| s == Screen::Pattern) {
            Some(index) => self.nav.truncate(index + 1),
            None => self.nav = vec![Screen::List],
        }
        self.refresh();
        self.show();
    }

    // Patterns

    fn pattern_item(&self, pattern: &model::Pattern) -> PatternItem {
        let cover = pattern
            .pdf
            .as_ref()
            .map(|pdf| self.storage.cover_path(&pdf.file))
            .filter(|path| path.exists())
            .and_then(|path| Image::load_from_path(&path).ok());
        let projects = self.library.projects_of(pattern.id);
        let count = |status| projects.iter().filter(|p| p.status == status).count() as i32;
        PatternItem {
            id: pattern.id as i32,
            name: pattern.name.as_str().into(),
            has_pdf: pattern.pdf.is_some(),
            pdf_title: pattern
                .pdf
                .as_ref()
                .map_or_default(|p| p.title.as_str())
                .into(),
            has_cover: cover.is_some(),
            cover: cover.unwrap_or_default(),
            part_count: pattern.parts.len() as i32,
            projects: projects.len() as i32,
            made: count(model::Status::Finished),
            in_progress: count(model::Status::Active),
        }
    }

    /// The library and the pattern on its page.
    fn refresh_patterns(&self, store: &Store) {
        let query = store.get_pattern_query();
        let patterns: Vec<PatternItem> = self
            .library
            .sorted_patterns(&query, self.settings.pattern_sort)
            .into_iter()
            .map(|p| self.pattern_item(p))
            .collect();
        store.set_patterns(ModelRc::new(VecModel::from(patterns)));
        store.set_has_patterns(!self.library.patterns.is_empty());
        let Some(pattern) = self.pattern.and_then(|id| self.library.pattern(id)) else {
            return;
        };
        store.set_current_pattern(self.pattern_item(pattern));
        let parts: Vec<PartItem> = pattern
            .parts
            .iter()
            .map(|part| PartItem {
                id: part.id as i32,
                name: part.name.as_str().into(),
                title: part.name.as_str().into(),
                goal: part.row_goal.unwrap_or(0) as i32,
                quantity: part.quantity as i32,
                piece: 1,
                ..PartItem::default()
            })
            .collect();
        store.set_pattern_parts(ModelRc::new(VecModel::from(parts)));
        let projects: Vec<PatternProjectItem> =
            self.library
                .projects_of(pattern.id)
                .into_iter()
                .map(|project| {
                    let photo = project.photos.last().and_then(|p| {
                        Image::load_from_path(&self.storage.thumb_path(&p.file)).ok()
                    });
                    PatternProjectItem {
                        project: self.project_item(project),
                        has_photo: photo.is_some(),
                        photo: photo.unwrap_or_default(),
                    }
                })
                .collect();
        store.set_pattern_projects(ModelRc::new(VecModel::from(projects)));
    }

    fn open_pattern(&mut self, id: u64) {
        if self.library.pattern(id).is_none() {
            return;
        }
        self.pattern = Some(id);
        self.refresh();
        self.navigate(Screen::Pattern);
    }

    /// A new pattern with the PDF and the parts of the form, opened on its page in the library.
    fn create_pattern(&mut self, name: &str) {
        if name.trim().is_empty() {
            return;
        }
        let now = now();
        let id = self.library.create_pattern(name, now);
        let pdf = self.new_pdf.take();
        if let Some((file, title)) = &pdf {
            let pdf = PatternPdf {
                file: file.clone(),
                title: title.clone(),
            };
            self.library.set_pattern_pdf(id, Some(pdf), now);
        }
        for form in std::mem::take(&mut self.new_parts) {
            self.library
                .add_pattern_part(id, &part_spec(&form, &[]), now);
        }
        self.discard_new_project();
        self.save();
        if let Some((file, _)) = &pdf {
            self.create_cover(file);
        }
        // Added for the new project form, it is the pattern the project is made from.
        let app = self.app();
        let store = app.global::<Store>();
        if store.get_new_pattern_open() {
            store.set_new_pattern_open(false);
            return self.pick_new_pattern(id);
        }
        self.nav = vec![Screen::List, Screen::Patterns];
        self.open_pattern(id);
    }

    fn rename_pattern(&mut self, name: &str) {
        let Some(id) = self.pattern else { return };
        if !name.trim().is_empty() && self.library.rename_pattern(id, name, now()) {
            self.save();
            self.refresh();
        }
    }

    /// Deletes the pattern on its page with its PDF, unless a project is made from it.
    fn delete_pattern(&mut self) {
        let Some(id) = self.pattern else { return };
        let Some(pattern) = self.library.remove_pattern(id) else {
            return;
        };
        if let Some(pdf) = pattern.pdf {
            self.storage.remove_pdf(&pdf.file);
        }
        self.pattern = None;
        self.save();
        if self.screen() == Screen::Pattern {
            self.nav.pop();
        }
        self.refresh();
        self.show();
    }

    /// Starts a project from the pattern on its page (in the folder open on the list) and opens it.
    fn start_project(&mut self) {
        let Some(pattern) = self.pattern else { return };
        let Some(id) = self.library.start_project(pattern, now()) else {
            return;
        };
        self.library.move_to_folder(id, self.folder);
        self.save();
        self.open_project(id);
    }

    /// Starts the pattern of the current project again and opens the new project.
    fn make_again(&mut self) {
        let Some(id) = self.current else { return };
        let Some(new) = self.library.make_again(id, now()) else {
            return;
        };
        self.save();
        self.open_project(new);
    }

    /// The new project form starts from a pattern in the library.
    fn pick_new_pattern(&mut self, id: u64) {
        let Some(pattern) = self.library.pattern(id) else {
            return;
        };
        let item = self.pattern_item(pattern);
        self.new_pattern = Some(id);
        let app = self.app();
        let store = app.global::<Store>();
        store.set_new_pattern(item);
        store.set_pattern_picker_open(false);
    }

    fn discard_new_pattern(&mut self) {
        self.new_pattern = None;
        self.app()
            .global::<Store>()
            .set_new_pattern(PatternItem::default());
    }

    // Folders

    fn folder_item(&self, id: Option<u64>) -> FolderItem {
        id.and_then(|id| self.library.folder(id))
            .map_or_default(|f| FolderItem {
                id: f.id as i32,
                name: f.name.as_str().into(),
                count: self.library.folder_size(f.id) as i32,
            })
    }

    fn open_folder(&mut self, id: u64) {
        self.folder = Some(id).filter(|&id| self.library.folder(id).is_some());
        self.refresh();
    }

    fn create_folder(&mut self, name: &str) {
        if name.trim().is_empty() {
            return;
        }
        let id = self.library.create_folder(name);
        self.save();
        self.open_folder(id);
    }

    fn rename_folder(&mut self, name: &str) {
        let Some(id) = self.folder else { return };
        if !name.trim().is_empty() && self.library.rename_folder(id, name) {
            self.save();
            self.refresh();
        }
    }

    /// Deletes the open folder; its projects go back to the top level.
    fn delete_folder(&mut self) {
        let Some(id) = self.folder.take() else { return };
        if self.library.remove_folder(id).is_some() {
            self.save();
            self.notify(Notice::FolderDeleted);
        }
        self.refresh();
    }

    /// Puts a project into folder `id`, or back to the top level with 0.
    fn move_to_folder(&mut self, project: u64, id: u64) {
        if self
            .library
            .move_to_folder(project, Some(id).filter(|&id| id != 0))
        {
            self.save();
            self.refresh();
        }
    }

    // Yarn stash

    /// Adds a yarn line, or finds the one with the same brand and name, and opens it; without
    /// colors yet, the form for its first one.
    fn add_yarn_line(&mut self, form: &YarnLineForm) {
        let id = self
            .library
            .add_yarn_line(&yarn_line_spec(form, self.units(), None), now());
        self.save();
        self.open_yarn_line(id);
        if self.library.line_colors(id).is_empty() {
            self.app().global::<Store>().set_dialog(DialogKind::AddYarn);
        }
    }

    fn edit_yarn_line(&mut self, id: u64, form: &YarnLineForm) {
        let line = self.library.yarn_line(id);
        let spec = yarn_line_spec(form, self.units(), line);
        if self.library.edit_yarn_line(id, &spec) {
            self.save();
            self.refresh();
        }
    }

    fn delete_yarn_line(&mut self, id: u64) {
        if self.library.remove_yarn_line(id).is_some() {
            self.save();
            if self.screen() == Screen::YarnLine {
                self.nav.pop();
                self.show();
            }
            self.yarn_line = None;
            self.refresh();
        }
    }

    fn open_yarn_line(&mut self, id: u64) {
        if self.library.yarn_line(id).is_none() {
            return;
        }
        self.yarn_line = Some(id);
        self.refresh();
        self.navigate(Screen::YarnLine);
    }

    /// Adds a color to the yarn line on its page.
    fn add_yarn(&mut self, form: &YarnForm) {
        let Some(line) = self.yarn_line.and_then(|id| self.library.yarn_line(id)) else {
            return;
        };
        let spec = YarnSpec {
            amount: skeins_to_units(form, line.unit(), None),
            ..yarn_spec(form)
        };
        if self.library.add_yarn(line.id, &spec, now()).is_some() {
            self.save();
            self.refresh();
        }
    }

    fn edit_yarn(&mut self, id: u64, form: &YarnForm) {
        let Some(yarn) = self.library.yarn(id) else {
            return;
        };
        let spec = YarnSpec {
            amount: skeins_to_units(form, yarn.unit(), Some((yarn, self.decimal_comma))),
            ..yarn_spec(form)
        };
        if self.library.edit_yarn(id, &spec) {
            self.save();
            self.refresh();
        }
    }

    fn delete_yarn(&mut self, id: u64) {
        if self.library.remove_yarn(id).is_some() {
            self.save();
            self.refresh();
        }
    }

    fn set_yarn_units(&mut self, id: u64, units: u32) {
        if self.library.set_yarn_units(id, units) {
            self.save();
            self.refresh();
        }
    }

    /// Suggestions for a field from `candidates`: those containing the typed text, the ones starting
    /// with it first; not the one typed exactly.
    fn suggest(&self, candidates: Vec<String>, typed: &str) {
        let typed = typed.trim().to_lowercase();
        let mut found: Vec<String> = candidates
            .into_iter()
            .filter(|c| {
                let c = c.to_lowercase();
                c.contains(&typed) && c != typed
            })
            .collect();
        found.sort_by_key(|c| !c.to_lowercase().starts_with(&typed));
        let found: Vec<slint::SharedString> = found
            .into_iter()
            .take(MAX_SUGGESTIONS)
            .map(Into::into)
            .collect();
        self.app()
            .global::<Store>()
            .set_suggestions(ModelRc::new(VecModel::from(found)));
    }

    // Materials of a project

    fn set_project_yarn(&mut self, yarn: u64, units: u32) {
        let Some(project) = self.current else {
            return;
        };
        if self
            .library
            .set_project_yarn(project, yarn, units, now())
            .is_some()
        {
            self.save();
            self.refresh();
        }
    }

    /// Sets what the current project uses as typed: grams when counting in grams (and the weight is
    /// known), else skeins, e.g. "1,5".
    /// The amount shown unchanged keeps the exact one, e.g. 50 g shown as "1.8" oz.
    fn set_project_yarn_text(&mut self, yarn: u64, text: &str) {
        let (Some(project), Some(stash)) = (
            self.current.and_then(|id| self.library.get(id)),
            self.library.yarns.iter().find(|y| y.id == yarn),
        ) else {
            return;
        };
        let used = project
            .yarns
            .iter()
            .find(|y| y.yarn == yarn)
            .map(|y| y.units(stash.unit()));
        if let Some(used) = used
            && self.amount(used, stash).typed == text.trim()
        {
            return;
        }
        let in_grams = self.in_grams(stash);
        if let Some(units) = yarn_amount(self.units(), text, stash.unit(), in_grams) {
            self.set_project_yarn(yarn, units);
        }
    }

    fn units(&self) -> Units {
        Units {
            imperial: self.imperial,
            decimal_comma: self.decimal_comma,
        }
    }

    fn in_grams(&self, yarn: &model::Yarn) -> bool {
        self.settings.yarn_unit == YarnUnit::Grams && yarn.has_weight()
    }

    fn set_project_hook(&mut self, hook: u64, used: bool) {
        if let Some(project) = self.current
            && self.library.set_project_hook(project, hook, used, now())
        {
            self.save();
            self.refresh();
        }
    }

    fn yarn_item(&self, yarn: &model::Yarn) -> YarnItem {
        let projects: Vec<&str> = self
            .library
            .projects_with_yarn(yarn.id)
            .into_iter()
            .map(|p| p.name.as_str())
            .collect();
        let title = self
            .library
            .yarn_line(yarn.line)
            .map_or_default(model::YarnLine::title);
        YarnItem {
            id: yarn.id as i32,
            title: title.into(),
            color: yarn.label().into(),
            form: YarnForm {
                color: yarn.color.as_str().into(),
                color_code: yarn.color_code.as_str().into(),
                swatch: swatch_index(yarn.swatch.as_deref()),
                quantity: format_skeins(yarn.units(), yarn.unit(), self.decimal_comma).into(),
                notes: yarn.notes.as_str().into(),
            },
            amount: self.amount(yarn.units(), yarn),
            planned: self.amount(self.library.planned(yarn), yarn),
            free: self.amount(self.library.free(yarn), yarn),
            projects: projects.join(", ").into(),
        }
    }

    /// A yarn line with the given colors, and the total of them.
    fn yarn_line_item(&self, line: &model::YarnLine, colors: &[&model::Yarn]) -> YarnLineItem {
        let shown = self.units();
        let weight: SharedString = line.weight.map_or_default(|g| shown.weight(g)).into();
        let length: SharedString = line.length.map_or_default(|m| shown.length(m)).into();
        let hook =
            |size: Option<u32>| size.map_or_default(|s| format_hook_size(s, self.decimal_comma));
        let (from, to) = (line.hooks.map(|h| h.0), line.hooks.map(|h| h.1));
        // The range wraps as a whole: a word joiner around the dash, a no-break space before "mm".
        let hooks = match line.hooks {
            Some((a, b)) if a == b => format!("{}\u{a0}mm", hook(from)),
            Some(_) => format!("{}\u{2060}–\u{2060}{}\u{a0}mm", hook(from), hook(to)),
            None => String::new(),
        };
        let all = self.library.line_colors(line.id);
        let units: u32 = all.iter().map(|y| y.units()).sum();
        YarnLineItem {
            id: line.id as i32,
            title: line.title().into(),
            form: YarnLineForm {
                brand: line.brand.as_str().into(),
                name: line.name.as_str().into(),
                fiber: line.fiber.as_str().into(),
                weight: weight.clone(),
                length: length.clone(),
                hook_from: hook(from).into(),
                hook_to: hook(to.filter(|_| from != to)).into(),
                notes: line.notes.as_str().into(),
            },
            weight: self.numbers.group(&weight).into(),
            length: self.numbers.group(&length).into(),
            hooks: hooks.into(),
            skeins: format_skeins(units, line.unit(), self.decimal_comma).into(),
            grams: if line.weight.is_some() {
                self.numbers.group(&shown.weight(units)).into()
            } else {
                SharedString::new()
            },
            in_grams: self.settings.yarn_unit == YarnUnit::Grams && line.weight.is_some(),
            colors: ModelRc::new(VecModel::from(
                colors.iter().map(|y| self.yarn_item(y)).collect::<Vec<_>>(),
            )),
            color_count: all.len() as i32,
        }
    }

    /// An amount of a yarn for the UI, in the yarn's units.
    fn amount(&self, units: u32, yarn: &model::Yarn) -> YarnAmount {
        let skeins = format_skeins(units, yarn.unit(), self.decimal_comma);
        let weight = self.units().weight(units);
        YarnAmount {
            typed: if self.in_grams(yarn) {
                weight.as_str().into()
            } else {
                skeins.as_str().into()
            },
            units: units as i32,
            unit: yarn.unit() as i32,
            one: skeins == "1",
            skeins: skeins.into(),
            grams: if yarn.has_weight() {
                self.numbers.group(&weight).into()
            } else {
                SharedString::new()
            },
            in_grams: self.in_grams(yarn),
        }
    }

    /// The stash: yarn lines with something left (or no colors yet), the used up ones, and the
    /// totals, all filtered by the search and the brand. A line that doesn't match the search
    /// itself shows only the matching colors.
    fn refresh_stash(&self, store: &Store) {
        let brands = self.library.brands();
        let mut brand = store.get_yarn_brand_filter();
        if !brands.iter().any(|b| brand == *b) {
            brand = "".into();
            store.set_yarn_brand_filter(brand.clone());
        }
        let query = store.get_yarn_query();
        let (mut left, mut used_up) = (Vec::new(), Vec::new());
        let (mut tenths, mut grams) = (0, 0);
        let mut weighed = false;
        for line in self.library.sorted_yarn_lines() {
            if !brand.is_empty() && !model::same_name(&line.brand, &brand) {
                continue;
            }
            let all = self.library.line_colors(line.id);
            let matching: Vec<_> = if line.matches(&query) {
                all.clone()
            } else {
                all.iter().copied().filter(|y| y.matches(&query)).collect()
            };
            if matching.is_empty() && !(all.is_empty() && line.matches(&query)) {
                continue;
            }
            for yarn in &matching {
                tenths += to_units(f64::from(yarn.units()) * 10.0 / f64::from(yarn.unit()));
                if let Some(g) = yarn.grams() {
                    grams += g;
                    weighed = true;
                }
            }
            let colors: Vec<_> = matching.into_iter().filter(|y| !y.used_up()).collect();
            if colors.is_empty() && !all.is_empty() {
                used_up.push(self.yarn_line_item(line, &colors));
            } else {
                left.push(self.yarn_line_item(line, &colors));
            }
        }
        store.set_has_yarn(!self.library.yarn_lines.is_empty());
        store.set_yarn_brands(ModelRc::new(VecModel::from(
            brands
                .into_iter()
                .map(slint::SharedString::from)
                .collect::<Vec<_>>(),
        )));
        store.set_yarn_skeins(
            self.numbers
                .group(&format_skeins(tenths, 10, self.decimal_comma))
                .into(),
        );
        store.set_yarn_grams(if weighed && grams > 0 {
            self.numbers.group(&self.units().weight(grams)).into()
        } else {
            SharedString::new()
        });
        store.set_yarn_lines(ModelRc::new(VecModel::from(left)));
        store.set_used_up_lines(ModelRc::new(VecModel::from(used_up)));
        if let Some(line) = self.yarn_line.and_then(|id| self.library.yarn_line(id)) {
            let colors = self.library.line_colors(line.id);
            store.set_current_yarn_line(self.yarn_line_item(line, &colors));
        }
    }

    /// The yarns of the current project, and the stash yarns with something free it could still get.
    fn refresh_project_yarns(&self, store: &Store, project: &model::Project) {
        let yarns: Vec<ProjectYarnItem> = project
            .yarns
            .iter()
            .filter_map(|used| {
                let yarn = self.library.yarn(used.yarn)?;
                Some(ProjectYarnItem {
                    yarn: self.yarn_item(yarn),
                    used: self.amount(used.units(yarn.unit()), yarn),
                })
            })
            .collect();
        store.set_current_yarns(ModelRc::new(VecModel::from(yarns)));
        let yarns: Vec<YarnItem> = self
            .library
            .sorted_yarns()
            .into_iter()
            .filter(|y| {
                self.library.free(y) > 0 && !project.yarns.iter().any(|used| used.yarn == y.id)
            })
            .map(|y| self.yarn_item(y))
            .collect();
        store.set_other_yarns(ModelRc::new(VecModel::from(yarns)));
    }

    // Crochet hooks

    fn add_hook(&mut self, form: &HookForm) {
        if self.library.add_hook(&hook_spec(form), now()).is_some() {
            self.save();
            self.refresh();
        }
    }

    fn edit_hook(&mut self, id: u64, form: &HookForm) {
        if self.library.edit_hook(id, &hook_spec(form)) {
            self.save();
            self.refresh();
        }
    }

    fn delete_hook(&mut self, id: u64) {
        if self.library.remove_hook(id).is_some() {
            self.save();
            self.refresh();
        }
    }

    // Parts

    fn active_part(&self) -> Option<(u64, u64)> {
        let id = self.current?;
        Some((id, self.library.get(id)?.active_part?))
    }

    fn open_part(&mut self, part: u64) {
        let Some(id) = self.current else { return };
        if self.library.activate_part(id, part) {
            self.save();
            self.refresh();
            if self.current_pdf().is_some() {
                self.open_pdf();
            } else {
                self.navigate(Screen::Part);
            }
        }
    }

    /// Makes `part` the active part without leaving the current screen; the PDF view goes to its place.
    fn select_part(&mut self, part: u64) {
        let Some(id) = self.current else { return };
        let switched = self.active_part() != Some((id, part));
        if self.library.activate_part(id, part) {
            self.save();
            self.refresh();
            if switched && self.screen() == Screen::Pdf && self.reading.is_none() {
                self.jump_pdf();
            }
        }
    }

    /// The pattern the part and PDF callbacks act on: the one on its page, or the current project's.
    fn edited_pattern(&self) -> Option<u64> {
        if self.screen() == Screen::Pattern {
            self.pattern
        } else {
            Some(self.library.get(self.current?)?.pattern)
        }
    }

    fn add_part(&mut self, form: &PartForm) {
        if form.name.trim().is_empty() {
            return;
        }
        if self.screen() == Screen::Pattern {
            let Some(pattern) = self.pattern else { return };
            if self
                .library
                .add_pattern_part(pattern, &part_spec(form, &self.reminders), now())
                .is_some()
            {
                self.save();
                self.refresh();
            }
            return;
        }
        let Some(id) = self.current else { return };
        // Stay on the project screen; the new part becomes the one being worked on.
        if let Some(part) = self
            .library
            .add_part(id, &part_spec(form, &self.reminders), now())
        {
            self.save();
            self.select_part(part);
        }
    }

    fn edit_part(&mut self, part: u64, form: &PartForm) {
        if form.name.trim().is_empty() {
            return;
        }
        if self.screen() == Screen::Pattern {
            let Some(pattern) = self.pattern else { return };
            self.library
                .edit_pattern_part(pattern, part, &part_spec(form, &self.reminders), now());
        } else {
            let Some(id) = self.current else { return };
            self.library
                .edit_part(id, part, &part_spec(form, &self.reminders), now());
        }
        self.save();
        self.refresh();
    }

    /// Starts the reminders of the part dialog with those of a part (on the pattern page, of the pattern), or none
    /// for a new part (id 0).
    fn edit_reminders(&mut self, part: u64) {
        let pattern = if self.screen() == Screen::Pattern {
            self.pattern
        } else {
            self.current
                .and_then(|id| self.library.get(id))
                .map(|p| p.pattern)
        };
        self.app().global::<Store>().set_reminder_open(false);
        self.reminders = pattern
            .and_then(|id| self.library.pattern(id))
            .and_then(|p| p.parts.iter().find(|p| p.id == part))
            .map_or_else(Vec::new, |p| p.reminders.clone());
        self.show_reminders();
    }

    fn add_reminder(&mut self, form: &ReminderForm) {
        let reminder = model::Reminder::new(&form.rows, parse_number(&form.every), &form.text);
        if let Some(reminder) = reminder.filter(|_| self.reminders.len() < model::MAX_REMINDERS) {
            self.insert_reminder(reminder);
        }
    }

    /// Changes a reminder of the dialog; it moves to the place of its new first row.
    fn edit_reminder(&mut self, index: usize, form: &ReminderForm) {
        let reminder = model::Reminder::new(&form.rows, parse_number(&form.every), &form.text);
        if let Some(reminder) = reminder.filter(|_| index < self.reminders.len()) {
            self.reminders.remove(index);
            self.insert_reminder(reminder);
        }
    }

    /// Sorted by the first row, after those with the same one.
    fn insert_reminder(&mut self, reminder: model::Reminder) {
        let at = self
            .reminders
            .partition_point(|r| r.first() <= reminder.first());
        self.reminders.insert(at, reminder);
        self.show_reminders();
    }

    fn remove_reminder(&mut self, index: usize) {
        if index < self.reminders.len() {
            self.reminders.remove(index);
            self.show_reminders();
        }
    }

    fn show_reminders(&self) {
        let items: Vec<ReminderItem> = self
            .reminders
            .iter()
            .map(|r| ReminderItem {
                rows: r.rows.as_str().into(),
                single: r.single(),
                every: r.every.unwrap_or(0) as i32,
                text: r.text.as_str().into(),
            })
            .collect();
        self.app()
            .global::<Store>()
            .set_part_reminders(ModelRc::new(VecModel::from(items)));
    }

    fn delete_part(&mut self, part: u64) {
        if self.screen() == Screen::Pattern {
            let Some(pattern) = self.pattern else { return };
            self.library.remove_pattern_part(pattern, part, now());
            self.save();
            self.refresh();
            return;
        }
        let Some(id) = self.current else { return };
        self.library.remove_part(id, part, now());
        self.save();
        // Back to the project; a page further in may show the part that is gone.
        if self.nav.contains(&Screen::Project) {
            while self.screen() != Screen::Project {
                self.nav.pop();
            }
        } else {
            self.nav = vec![Screen::List, Screen::Project];
        }
        self.refresh();
        self.show();
    }

    fn count(&mut self, op: impl FnOnce(&mut Library, u64, u64, u64) -> Option<u32>) {
        let Some((id, part)) = self.active_part().filter(|_| self.reading.is_none()) else {
            return;
        };
        let row = |library: &Library| library.get(id)?.part(part).map(|p| p.row);
        let before = row(&self.library);
        if op(&mut self.library, id, part, now()).is_some() {
            // Reaching a row with a reminder vibrates (counting back to one doesn't).
            let reached = self
                .library
                .get(id)
                .and_then(|p| p.part(part))
                .is_some_and(|p| {
                    before.is_some_and(|b| p.row > b) && !p.due_reminders().is_empty()
                });
            if reached && self.settings.haptics {
                platform::reminder_feedback();
            }
            self.save();
            self.refresh();
        }
    }

    // PDF patterns

    fn pick_pdf(&mut self) {
        let Some(pattern) = self.edited_pattern() else {
            return;
        };
        let file = Storage::new_pdf_file(pattern, now_nanos());
        let dest = self.storage.pdf_path(&file);
        platform::pick_document(DocumentKind::Pdf, dest, move |result| {
            let _ = slint::invoke_from_event_loop(move || {
                with(|c| c.pdf_picked(pattern, &file, result));
            });
        });
    }

    /// Checks a picked PDF and returns its title, or removes the file and tells why not.
    fn checked_pdf(&mut self, file: &str, result: PickResult) -> Option<String> {
        let title = match result {
            PickResult::Picked { title } => title,
            PickResult::Cancelled => {
                self.storage.remove_pdf(file);
                return None;
            }
            PickResult::Failed(e) => {
                eprintln!("flausch: PDF import failed: {e}");
                self.storage.remove_pdf(file);
                self.notify(Notice::PdfImportFailed);
                return None;
            }
        };
        if let Err(e) = platform::page_count(&self.storage.pdf_path(file)).and_then(|n| match n {
            0 => Err("no pages".into()),
            n => Ok(n),
        }) {
            eprintln!("flausch: {title} is not a usable PDF: {e}");
            self.storage.remove_pdf(file);
            self.notify(Notice::PdfInvalid);
            return None;
        }
        Some(title)
    }

    /// A PDF was picked for `pattern`; it replaces the one it had.
    fn pdf_picked(&mut self, pattern: u64, file: &str, result: PickResult) {
        let Some(title) = self.checked_pdf(file, result) else {
            return;
        };
        if self.library.pattern(pattern).is_none() {
            return self.storage.remove_pdf(file);
        }
        let pdf = PatternPdf {
            file: file.to_owned(),
            title,
        };
        if let Some(old) = self.library.set_pattern_pdf(pattern, Some(pdf), now()) {
            self.storage.remove_pdf(&old.file);
        }
        self.save();
        self.refresh();
        self.create_cover(file);
    }

    fn pick_new_pdf(&mut self) {
        // Project ids start at 1, so 0 marks a PDF without a project yet.
        let file = Storage::new_pdf_file(0, now_nanos());
        let dest = self.storage.pdf_path(&file);
        platform::pick_document(DocumentKind::Pdf, dest, move |result| {
            let _ = slint::invoke_from_event_loop(move || {
                with(|c| c.new_pdf_picked(&file, result));
            });
        });
    }

    fn new_pdf_picked(&mut self, file: &str, result: PickResult) {
        let Some(title) = self.checked_pdf(file, result) else {
            return;
        };
        let app = self.app();
        let store = app.global::<Store>();
        // Only the new pattern form picks a PDF.
        if store.get_dialog() != DialogKind::CreatePattern && !store.get_new_pattern_open() {
            return self.storage.remove_pdf(file);
        }
        self.discard_new_pdf();
        store.set_new_pdf_title(title.as_str().into());
        self.new_pdf = Some((file.to_owned(), title));
    }

    fn discard_new_pdf(&mut self) {
        if let Some((file, _)) = self.new_pdf.take() {
            self.storage.remove_pdf(&file);
        }
        self.app().global::<Store>().set_new_pdf_title("".into());
    }

    fn add_new_part(&mut self, form: PartForm) {
        if form.name.trim().is_empty() {
            return;
        }
        self.new_parts.push(form);
        self.show_new_parts();
    }

    fn remove_new_part(&mut self, index: i32) {
        if let Ok(index) = usize::try_from(index)
            && index < self.new_parts.len()
        {
            self.new_parts.remove(index);
            self.show_new_parts();
        }
    }

    fn show_new_parts(&self) {
        self.app()
            .global::<Store>()
            .set_new_parts(ModelRc::new(VecModel::from(self.new_parts.clone())));
    }

    fn discard_new_project(&mut self) {
        self.discard_new_pdf();
        self.discard_new_pattern();
        self.new_parts.clear();
        self.show_new_parts();
    }

    /// Asks what to do with a PDF that another app opened with or shared to Flausch.
    /// Follows Android's "Remove animations" (`Theme.motion`).
    fn apply_motion(&mut self) {
        self.app()
            .global::<Theme>()
            .set_motion(platform::animations_enabled());
    }

    fn check_incoming(&mut self) {
        if self.incoming.is_some() {
            return;
        }
        let Some((path, title)) = self.storage.incoming() else {
            return;
        };
        if let Err(e) = platform::page_count(&path).and_then(|n| match n {
            0 => Err("no pages".into()),
            n => Ok(n),
        }) {
            eprintln!("flausch: {title} is not a usable PDF: {e}");
            self.storage.discard_incoming();
            return self.notify(Notice::PdfInvalid);
        }
        let targets: Vec<ProjectItem> = self
            .library
            .sorted(model::StatusFilter::All, self.settings.project_sort)
            .into_iter()
            .filter(|p| p.status != model::Status::Finished)
            .map(|p| self.project_item(p))
            .collect();
        let app = self.app();
        let store = app.global::<Store>();
        store.set_incoming_projects(ModelRc::new(VecModel::from(targets)));
        store.set_incoming_title(title.as_str().into());
        store.set_dialog(DialogKind::IncomingPdf);
        self.incoming = Some(title);
    }

    fn incoming_to_new_project(&mut self) {
        let Some(title) = self.incoming.clone() else {
            return;
        };
        let id = self.library.create(pdf_name(&title), now());
        self.library.move_to_folder(id, self.folder);
        self.incoming_to_project(id);
    }

    /// A new pattern in the library with the incoming PDF, opened on its page.
    fn incoming_to_new_pattern(&mut self) {
        let Some(title) = self.incoming.clone() else {
            return;
        };
        let id = self.library.create_pattern(pdf_name(&title), now());
        if self.adopt_incoming(id) {
            self.nav = vec![Screen::List, Screen::Patterns];
            self.open_pattern(id);
        }
    }

    /// Makes the incoming PDF the one of project `id`'s pattern, replacing its old one, and opens the project.
    fn incoming_to_project(&mut self, id: u64) {
        let Some(pattern) = self.library.get(id).map(|p| p.pattern) else {
            return self.discard_incoming();
        };
        if self.adopt_incoming(pattern) {
            self.open_project(id);
        }
    }

    /// Makes the incoming PDF the one of `pattern`, replacing its old one.
    fn adopt_incoming(&mut self, pattern: u64) -> bool {
        let Some(title) = self.incoming.take() else {
            return false;
        };
        self.app().global::<Store>().set_dialog(DialogKind::None);
        let file = Storage::new_pdf_file(pattern, now_nanos());
        if self.library.pattern(pattern).is_none() {
            self.storage.discard_incoming();
            return false;
        }
        if let Err(e) = self.storage.adopt_incoming(&file) {
            eprintln!("flausch: cannot import {title}: {e}");
            self.storage.discard_incoming();
            self.notify(Notice::PdfImportFailed);
            return false;
        }
        let pdf = PatternPdf {
            file: file.clone(),
            title,
        };
        if let Some(old) = self.library.set_pattern_pdf(pattern, Some(pdf), now()) {
            self.storage.remove_pdf(&old.file);
        }
        self.save();
        self.create_cover(&file);
        true
    }

    fn discard_incoming(&mut self) {
        self.incoming = None;
        self.storage.discard_incoming();
        let app = self.app();
        let store = app.global::<Store>();
        if store.get_dialog() == DialogKind::IncomingPdf {
            store.set_dialog(DialogKind::None);
        }
    }

    /// Removes the PDF of the pattern on its page, or of the current project's pattern.
    fn remove_pdf(&mut self) {
        let Some(pattern) = self.edited_pattern() else {
            return;
        };
        if let Some(old) = self.library.set_pattern_pdf(pattern, None, now()) {
            self.storage.remove_pdf(&old.file);
            self.save();
            self.refresh();
        }
    }

    fn create_cover(&self, file: &str) {
        self.covers
            .request(self.storage.pdf_path(file), self.storage.cover_path(file));
    }

    /// Covers are missing for PDFs imported before covers existed, or if rendering failed.
    fn create_missing_covers(&self) {
        for pattern in &self.library.patterns {
            if let Some(pdf) = &pattern.pdf
                && !self.storage.cover_path(&pdf.file).exists()
            {
                self.create_cover(&pdf.file);
            }
        }
    }

    // Photos

    fn pick_photo(&mut self, camera: bool) {
        let Some(id) = self.current else { return };
        let file = Storage::new_photo_file(id, now_nanos());
        let tmp = self.storage.photo_import_path();
        let (photo, thumb) = (
            self.storage.photo_path(&file),
            self.storage.thumb_path(&file),
        );
        let source = tmp.clone();
        let done = move |result: PickResult| {
            let result = match result {
                PickResult::Picked { title } => {
                    match pdf::guard(|| photo::import(&source, &photo, &thumb)) {
                        Ok(()) => PhotoResult::Added,
                        Err(e) => {
                            eprintln!("flausch: {title} is not a usable photo: {e}");
                            PhotoResult::Invalid
                        }
                    }
                }
                PickResult::Cancelled => PhotoResult::Cancelled,
                PickResult::Failed(e) => PhotoResult::Failed(e),
            };
            let _ = std::fs::remove_file(&source);
            let _ = slint::invoke_from_event_loop(move || {
                with(|c| c.photo_picked(id, &file, result));
            });
        };
        if camera {
            platform::take_photo(tmp, done);
        } else {
            platform::pick_photo(tmp, done);
        }
    }

    fn photo_picked(&mut self, id: u64, file: &str, result: PhotoResult) {
        match result {
            PhotoResult::Added if self.library.add_photo(id, file.to_owned(), now()) => {
                self.save();
                self.refresh();
                self.refresh_photos();
                return;
            }
            PhotoResult::Added | PhotoResult::Cancelled => {}
            PhotoResult::Invalid => self.notify(Notice::PhotoInvalid),
            PhotoResult::Failed(e) => {
                eprintln!("flausch: photo import failed: {e}");
                self.notify(Notice::PhotoImportFailed);
            }
        }
        self.storage.remove_photo(file);
    }

    /// The photos of the current project as shown, newest first.
    fn displayed_photos(&self) -> Vec<String> {
        self.current
            .and_then(|id| self.library.get(id))
            .map_or_default(|p| {
                p.photos
                    .iter()
                    .rev()
                    .map(|photo| photo.file.clone())
                    .collect()
            })
    }

    /// Loads the thumbnails of the current project. Not part of `refresh`, which runs on every counted row.
    fn refresh_photos(&self) {
        let photos: Vec<PhotoItem> = self
            .displayed_photos()
            .iter()
            .map(|file| {
                let thumb = Image::load_from_path(&self.storage.thumb_path(file)).ok();
                let aspect = thumb
                    .as_ref()
                    .map(Image::size)
                    .filter(|size| size.width > 0)
                    .map_or(1.0, |size| size.height as f32 / size.width as f32);
                PhotoItem {
                    has_thumb: thumb.is_some(),
                    thumb: thumb.unwrap_or_default(),
                    aspect,
                }
            })
            .collect();
        self.app()
            .global::<Store>()
            .set_current_photos(ModelRc::new(VecModel::from(photos)));
    }

    /// Thumbnails are missing after a restore, or if writing one failed.
    fn create_missing_thumbs(&self) {
        for photo in self.library.projects.iter().flat_map(|p| &p.photos) {
            let (path, thumb) = (
                self.storage.photo_path(&photo.file),
                self.storage.thumb_path(&photo.file),
            );
            if path.exists() && !thumb.exists() {
                self.thumbs.request(path, thumb);
            }
        }
    }

    fn open_photo(&mut self, index: i32) {
        if self.show_photo(index) {
            self.navigate(Screen::Photo);
        }
    }

    /// Shows the photo at `index` (newest first) in the viewer and loads it.
    fn show_photo(&mut self, index: i32) -> bool {
        let photos = self.displayed_photos();
        let Some(file) = usize::try_from(index).ok().and_then(|i| photos.get(i)) else {
            return false;
        };
        self.photo_serial += 1;
        self.app().global::<Store>().set_photo(PhotoView {
            index,
            image: Image::default(),
            loading: true,
            serial: self.photo_serial as i32,
        });
        self.photo_loader.request(photo::Request {
            serial: self.photo_serial,
            path: self.storage.photo_path(file),
        });
        true
    }

    fn photo_loaded(&mut self, loaded: photo::Loaded) {
        if loaded.serial != self.photo_serial {
            return;
        }
        let app = self.app();
        let store = app.global::<Store>();
        let mut view = store.get_photo();
        view.loading = false;
        view.image = match loaded.result {
            Ok(buffer) => Image::from_rgb8(buffer),
            Err(e) => {
                eprintln!("flausch: cannot load the photo: {e}");
                usize::try_from(view.index)
                    .ok()
                    .and_then(|i| store.get_current_photos().row_data(i))
                    .map_or_default(|p| p.thumb)
            }
        };
        store.set_photo(view);
    }

    /// Deletes the photo in the viewer and shows the next one, or goes back once none is left.
    fn delete_photo(&mut self) {
        let Some(id) = self.current else { return };
        let index = self.app().global::<Store>().get_photo().index;
        let Some(file) = usize::try_from(index)
            .ok()
            .and_then(|i| self.displayed_photos().get(i).cloned())
        else {
            return;
        };
        if self.library.remove_photo(id, &file, now()).is_none() {
            return;
        }
        self.storage.remove_photo(&file);
        self.save();
        self.refresh_photos();
        let left = self.displayed_photos().len() as i32;
        if left > 0 {
            self.show_photo(index.min(left - 1));
        } else if self.screen() == Screen::Photo {
            self.nav.pop();
            // An empty gallery has nothing to show either.
            if self.screen() == Screen::Photos {
                self.nav.pop();
            }
            self.refresh();
            self.show();
        }
    }

    fn project_item(&self, project: &model::Project) -> ProjectItem {
        let cover = project
            .pdf
            .as_ref()
            .map(|pdf| self.storage.cover_path(&pdf.file))
            .filter(|path| path.exists())
            .and_then(|path| Image::load_from_path(&path).ok());
        let (done, total) = project.progress();
        let pattern = self.library.pattern(project.pattern);
        ProjectItem {
            id: project.id as i32,
            name: project.name.as_str().into(),
            pattern: project.pattern as i32,
            pattern_name: pattern.map_or_default(|p| p.name.as_str()).into(),
            shared: self
                .library
                .projects_of(project.pattern)
                .len()
                .saturating_sub(1) as i32,
            folder: self.folder_item(project.folder),
            status: project.status.into(),
            notes: project.notes.as_str().into(),
            part_count: project.parts.len() as i32,
            has_active: project.active().is_some(),
            track_time: project.track_time,
            active: project.active().map_or_default(part_item),
            rows_done: done as i32,
            rows_total: total as i32,
            has_pdf: project.pdf.is_some(),
            pdf_title: project
                .pdf
                .as_ref()
                .map_or_default(|p| p.title.as_str())
                .into(),
            has_cover: cover.is_some(),
            cover: cover.unwrap_or_default(),
            group_start: 0,
            group_end: 0,
        }
    }

    /// The PDF in the PDF view: the current project's, or the pattern's while reading it.
    fn current_pdf(&self) -> Option<&Pdf> {
        if self.reading.is_some() {
            return self.reading.as_ref();
        }
        self.library.get(self.current?)?.pdf.as_ref()
    }

    fn current_pdf_mut(&mut self) -> Option<&mut Pdf> {
        if self.reading.is_some() {
            return self.reading.as_mut();
        }
        self.library.get_mut(self.current?)?.pdf.as_mut()
    }

    fn open_pdf(&mut self) {
        self.reading = None;
        self.show_pdf();
    }

    /// Opens the PDF of the pattern on its page, only to read it.
    fn read_pattern(&mut self) {
        let Some(pdf) = self
            .pattern
            .and_then(|id| self.library.pattern(id))
            .and_then(|p| p.pdf.as_ref())
        else {
            return;
        };
        self.reading = Some(Pdf::new(pdf.file.clone(), pdf.title.clone()));
        self.show_pdf();
    }

    fn show_pdf(&mut self) {
        let Some(pdf) = self.current_pdf().cloned() else {
            return;
        };
        self.app()
            .global::<Store>()
            .set_pdf_reading(self.reading.is_some());
        self.pdf = PdfSession {
            serial: self.pdf.serial,
            ..PdfSession::default()
        };
        self.app().global::<Store>().set_pdf(PdfView {
            page: pdf.page as i32,
            page_count: 0,
            zoom: pdf.zoom,
            scroll_x: pdf.scroll_x,
            scroll_y: pdf.scroll_y,
            image: Image::default(),
            aspect: 1.414,
            loading: true,
            serial: 0,
            line_visible: pdf.show_line,
            line_saved: pdf.line(pdf.page).is_some(),
            line: pdf.line(pdf.page).unwrap_or(0.5),
            jump: 0,
        });
        // The page view reports its size when it appears, which triggers the first render.
        self.navigate(Screen::Pdf);
    }

    fn pdf_view_changed(
        &mut self,
        page: i32,
        zoom: f32,
        scroll_x: f32,
        scroll_y: f32,
        view_width: f32,
    ) {
        let mut page = page.max(0) as u32;
        if self.pdf.page_count > 0 {
            page = page.min(self.pdf.page_count - 1);
        }
        let Some(pdf) = self.current_pdf_mut() else {
            return;
        };
        pdf.set_view(page, zoom, scroll_x, scroll_y);
        let (file, zoom) = (pdf.file.clone(), pdf.zoom);
        if self.reading.is_none() {
            self.save_later();
        }
        self.pdf.view_width = view_width;

        let app = self.app();
        let store = app.global::<Store>();
        let mut view = store.get_pdf();
        if view.page != page as i32 {
            view.page = page as i32;
            view.loading = true;
            if let Some(pdf) = self.current_pdf() {
                set_line_view(&mut view, pdf);
            }
            store.set_pdf(view);
        }

        let width = pdf::render_width(view_width, zoom, self.pdf.aspect.unwrap_or(1.414));
        // Skip re-rendering for small zoom changes; the image is scaled meanwhile.
        if let Some((requested_page, requested_width)) = self.pdf.requested
            && requested_page == page
            && (width as f32 / requested_width as f32 - 1.0).abs() < 0.15
        {
            return;
        }
        self.pdf.requested = Some((page, width));
        self.pdf.serial += 1;
        self.renderer.request(pdf::Request {
            serial: self.pdf.serial,
            path: self.storage.pdf_path(&file),
            page,
            width,
        });
    }

    /// Moves the open PDF view to the place saved in the PDF.
    fn jump_pdf(&mut self) {
        let Some(pdf) = self.current_pdf().cloned() else {
            return;
        };
        let app = self.app();
        let store = app.global::<Store>();
        let mut view = store.get_pdf();
        view.zoom = pdf.zoom;
        view.scroll_x = pdf.scroll_x;
        view.scroll_y = pdf.scroll_y;
        view.jump += 1;
        if view.page != pdf.page as i32 {
            view.page = pdf.page as i32;
            view.loading = true;
        }
        set_line_view(&mut view, &pdf);
        store.set_pdf(view);
        self.pdf_view_changed(
            pdf.page as i32,
            pdf.zoom,
            pdf.scroll_x,
            pdf.scroll_y,
            self.pdf.view_width,
        );
    }

    /// Shows or hides the reading line. A page without a saved line gets it at `center`.
    fn pdf_line_shown(&mut self, visible: bool, center: f32) {
        self.update_line(|pdf, page| {
            pdf.show_line = visible;
            if visible && pdf.line(page).is_none() {
                pdf.set_line(page, center);
            }
        });
    }

    fn pdf_line_moved(&mut self, line: f32) {
        self.update_line(|pdf, page| pdf.set_line(page, line));
    }

    fn update_line(&mut self, change: impl FnOnce(&mut Pdf, u32)) {
        let app = self.app();
        let store = app.global::<Store>();
        let mut view = store.get_pdf();
        let Some(pdf) = self.current_pdf_mut() else {
            return;
        };
        change(pdf, view.page.max(0) as u32);
        set_line_view(&mut view, pdf);
        store.set_pdf(view);
        self.save_later();
    }

    fn pdf_rendered(&mut self, rendered: pdf::Rendered) {
        if rendered.serial != self.pdf.serial || self.screen() != Screen::Pdf {
            return;
        }
        let app = self.app();
        let store = app.global::<Store>();
        let mut view = store.get_pdf();
        view.loading = false;
        match rendered.result {
            Ok(buffer) => {
                let aspect = buffer.height() as f32 / buffer.width().max(1) as f32;
                let aspect_changed = self.pdf.aspect.is_some_and(|a| (a - aspect).abs() > 0.01);
                self.pdf.aspect = Some(aspect);
                self.pdf.page_count = rendered.page_count;
                self.pdf.shown += 1;
                view.page = rendered.page as i32;
                view.page_count = rendered.page_count as i32;
                view.aspect = aspect;
                view.image = Image::from_rgba8(buffer);
                view.serial = self.pdf.shown;
                store.set_pdf(view);
                // The render width depends on the aspect ratio (memory cap), so re-check it.
                if aspect_changed || self.pdf.shown == 1 {
                    let zoom = self.current_pdf().map_or(1.0, |p| p.zoom);
                    let width = pdf::render_width(self.pdf.view_width, zoom, aspect);
                    if width < rendered.width {
                        self.pdf.requested = None;
                        let pdf = self.current_pdf().cloned();
                        if let Some(pdf) = pdf {
                            self.pdf_view_changed(
                                rendered.page as i32,
                                pdf.zoom,
                                pdf.scroll_x,
                                pdf.scroll_y,
                                self.pdf.view_width,
                            );
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("flausch: cannot render page {}: {e}", rendered.page);
                self.pdf.page_count = rendered.page_count;
                view.page_count = rendered.page_count as i32;
                store.set_pdf(view);
                if rendered.page_count > 0 && rendered.page >= rendered.page_count {
                    // The saved page no longer exists (e.g. a shorter file): show the last one.
                    self.pdf.requested = None;
                    self.pdf_view_changed(
                        rendered.page_count as i32 - 1,
                        1.0,
                        0.0,
                        0.0,
                        self.pdf.view_width,
                    );
                } else {
                    self.notify(Notice::PdfRenderFailed);
                }
            }
        }
    }

    // Backups

    fn set_busy(&self, busy: bool) {
        self.app().global::<Store>().set_backup_busy(busy);
    }

    /// Writes a backup on a worker thread and lets the user choose where to save it.
    fn export_backup(&mut self) {
        self.flush();
        self.set_busy(true);
        let storage = self.storage.clone();
        let library = self.library.clone();
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            let path = storage.export_path();
            if let Err(e) = storage.export(&library, &settings, &path) {
                eprintln!("flausch: cannot write the backup: {e}");
                let _ = std::fs::remove_file(&path);
                return backup_exported(PickResult::Failed(e.to_string()));
            }
            let name = storage::backup_name(now());
            platform::save_document(DocumentKind::Backup, path.clone(), name, move |result| {
                let _ = std::fs::remove_file(&path);
                backup_exported(result);
            });
        });
    }

    fn import_backup(&mut self) {
        self.set_busy(true);
        let path = self.storage.import_path();
        platform::pick_document(DocumentKind::Backup, path.clone(), move |result| {
            let backup = match result {
                PickResult::Picked { .. } => Some(Storage::read_backup(&path)),
                PickResult::Cancelled => None,
                PickResult::Failed(e) => {
                    eprintln!("flausch: cannot copy the backup: {e}");
                    Some(Err(BackupError::Io(std::io::Error::other(e))))
                }
            };
            let _ = slint::invoke_from_event_loop(move || {
                with(|c| c.backup_picked(backup));
            });
        });
    }

    fn backup_picked(&mut self, backup: Option<Result<Backup, BackupError>>) {
        self.set_busy(false);
        let app = self.app();
        let store = app.global::<Store>();
        match backup {
            Some(Ok(backup)) => {
                store.set_backup_projects(backup.library.projects.len() as i32);
                store.set_dialog(DialogKind::RestoreBackup);
                return;
            }
            Some(Err(e)) => {
                eprintln!("flausch: cannot read the backup: {e}");
                self.notify(match e {
                    BackupError::TooNew => Notice::BackupTooNew,
                    BackupError::Invalid => Notice::BackupInvalid,
                    BackupError::Io(_) => Notice::BackupImportFailed,
                });
            }
            None => {}
        }
        let _ = std::fs::remove_file(self.storage.import_path());
    }

    /// Replaces all data with the backup chosen before, on a worker thread.
    fn restore_backup(&mut self) {
        self.app().global::<Store>().set_dialog(DialogKind::None);
        self.flush();
        self.set_busy(true);
        let storage = self.storage.clone();
        std::thread::spawn(move || {
            let path = storage.import_path();
            let result = storage.restore(&path);
            let _ = std::fs::remove_file(&path);
            let _ = slint::invoke_from_event_loop(move || {
                with(|c| c.backup_restored(result));
            });
        });
    }

    fn backup_restored(&mut self, result: Result<Backup, BackupError>) {
        self.set_busy(false);
        let backup = match result {
            Ok(backup) => backup,
            Err(e) => {
                eprintln!("flausch: cannot restore the backup: {e}");
                return self.notify(Notice::BackupRestoreFailed);
            }
        };
        self.save_timer.stop();
        self.library = backup.library;
        if let Some(settings) = backup.settings {
            self.settings = settings;
            self.apply_settings();
        }
        self.current = None;
        self.folder = None;
        self.nav = vec![Screen::List];
        self.refresh();
        self.show();
        self.create_missing_covers();
        self.create_missing_thumbs();
        self.notify(Notice::BackupRestored);
    }

    // Settings

    fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        if let Err(e) = self.storage.save_settings(&self.settings) {
            eprintln!("flausch: cannot save settings: {e}");
        }
        self.apply_settings();
    }

    fn apply_settings(&mut self) {
        let app = self.app();
        let store = app.global::<Store>();
        store.set_version(env!("CARGO_PKG_VERSION").into());
        store.set_language(self.settings.language.into());
        store.set_appearance(self.settings.appearance.into());
        store.set_keep_screen_on(self.settings.keep_screen_on);
        store.set_line_color(self.settings.line_color.into());
        store.set_volume_keys(self.settings.volume_keys);
        store.set_haptics(self.settings.haptics);
        store.set_yarn_in_grams(self.settings.yarn_unit == YarnUnit::Grams);
        store.set_status_filter(self.settings.project_filter.into());
        store.set_project_sort(self.settings.project_sort.into());
        store.set_pattern_sort(self.settings.pattern_sort.into());
        let language = self
            .settings
            .language
            .translation(platform::system_language().as_deref());
        // A language picked in the app brings its own decimal separator; the system language brings the
        // format of the system's region (English with region Germany writes "1,5").
        self.numbers = match self.settings.language {
            model::Language::System => platform::numbers(language),
            model::Language::De => Numbers::GERMAN,
            model::Language::En => Numbers::ENGLISH,
        };
        self.decimal_comma = self.numbers.decimal_comma;
        NUMBERS.set(self.numbers);
        self.imperial = self
            .settings
            .measure
            .map_or_else(platform::uses_us_units, |m| m == Measure::Imperial);
        UNITS.set(self.units());
        store.set_imperial(self.imperial);
        store.set_limits(limits(self.units(), self.numbers));
        if let Err(e) = slint::select_bundled_translation(language) {
            eprintln!("flausch: cannot select language {language}: {e}");
        }
        let changes: Vec<ChangeItem> = changes::list(language)
            .into_iter()
            .map(|(version, points)| ChangeItem {
                version: version.into(),
                points: ModelRc::new(VecModel::from(
                    points
                        .into_iter()
                        .map(slint::SharedString::from)
                        .collect::<Vec<_>>(),
                )),
            })
            .collect();
        store.set_changes(ModelRc::new(VecModel::from(changes)));
        self.update_keep_screen_on();
        self.update_volume_keys();
    }
}

fn backup_exported(result: PickResult) {
    let _ = slint::invoke_from_event_loop(move || {
        with(|c| {
            c.set_busy(false);
            match result {
                PickResult::Picked { .. } => c.notify(Notice::BackupSaved),
                PickResult::Cancelled => {}
                PickResult::Failed(e) => {
                    eprintln!("flausch: cannot save the backup: {e}");
                    c.notify(Notice::BackupSaveFailed);
                }
            }
        });
    });
}

/// Copies the reading line of the page shown in `view` from `pdf`.
fn set_line_view(view: &mut PdfView, pdf: &Pdf) {
    let line = pdf.line(view.page.max(0) as u32);
    view.line_visible = pdf.show_line;
    view.line_saved = line.is_some();
    view.line = line.unwrap_or(0.5);
}

fn parse_number(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

/// Whether a number field takes the text: a number within the limits of `model`, with at most one
/// decimal for skeins and two for hooks.
fn valid_number(shown: Units, kind: NumberKind, text: &str) -> bool {
    let within = |max: u32| parse_number(text).is_some_and(|n| (1..=max).contains(&n));
    match kind {
        NumberKind::Rows => within(model::MAX_ROWS),
        NumberKind::Pieces => within(model::MAX_PIECES),
        NumberKind::Weight => shown
            .parse_weight(text, model::MAX_WEIGHT)
            .is_some_and(|g| g > 0),
        NumberKind::Length => shown
            .parse_length(text, model::MAX_LENGTH)
            .is_some_and(|m| m > 0),
        NumberKind::Skeins => yarn_amount(shown, text, 10, false).is_some(),
        NumberKind::HookSize => {
            decimals(text.trim().trim_end_matches("mm")) <= 2
                && model::valid_hook_size(parse_hook_size(text)).is_some()
        }
    }
}

/// The units of an amount of yarn as typed: skeins with at most one decimal, or a weight (whole grams,
/// ounces with one decimal); at most `MAX_SKEINS` skeins. `None` if it can't be typed so.
fn yarn_amount(shown: Units, text: &str, unit: u32, in_grams: bool) -> Option<u32> {
    if in_grams {
        return shown.parse_weight(text, model::MAX_SKEINS * unit);
    }
    let skeins = parse_decimal(text)?;
    (decimals(text) <= 1 && skeins <= f64::from(model::MAX_SKEINS))
        .then(|| to_units(skeins * f64::from(unit)))
}

/// The limits for `Store.limits`.
fn limits(shown: Units, numbers: Numbers) -> Limits {
    let decimal_comma = shown.decimal_comma;
    let mm = |size: u32| {
        let text = format_hook_size(size, decimal_comma);
        let text = text.trim_end_matches('0');
        text.trim_end_matches(['.', ',']).to_string()
    };
    Limits {
        rows: model::MAX_ROWS as i32,
        pieces: model::MAX_PIECES as i32,
        skeins: model::MAX_SKEINS as i32,
        weight: numbers.group(&shown.weight(model::MAX_WEIGHT)).into(),
        length: numbers.group(&shown.length(model::MAX_LENGTH)).into(),
        hook_min: mm(model::MIN_HOOK_SIZE).into(),
        hook_max: mm(model::MAX_HOOK_SIZE).into(),
        long_name: model::LONG_NAME as i32,
        short_name: model::SHORT_NAME as i32,
        color_code: model::CODE_LEN as i32,
        notes: model::NOTES_LEN as i32,
        reminder: model::REMINDER_LEN as i32,
        reminders: model::MAX_REMINDERS as i32,
    }
}

fn part_spec<'a>(form: &'a PartForm, reminders: &'a [model::Reminder]) -> PartSpec<'a> {
    PartSpec {
        name: &form.name,
        row_goal: parse_number(&form.rows),
        quantity: parse_number(&form.quantity).unwrap_or(1),
        reminders: Some(reminders),
    }
}

/// Seconds from the hours and minutes of a time field; `None` if both are empty. Empty counts as 0.
fn parse_time(hours: &str, minutes: &str) -> Option<u64> {
    if hours.trim().is_empty() && minutes.trim().is_empty() {
        return None;
    }
    let number = |text: &str| u64::from(parse_number(text).unwrap_or(0));
    Some(number(hours).min(model::MAX_HOURS) * 3600 + number(minutes).min(59) * 60)
}

/// What a section of a time field shows for what is typed: digits only, at most three for hours and
/// two for minutes, where a first digit above 5 can only be "0x". A digit typed into a full section
/// starts it over.
fn time_section(text: &str, minutes: bool) -> String {
    let mut digits: String = text.chars().filter(char::is_ascii_digit).collect();
    if digits.len() > if minutes { 2 } else { 3 } {
        digits = digits.split_off(digits.len() - 1);
    }
    if minutes && digits.len() == 1 && digits.as_str() > "5" {
        digits.insert(0, '0');
    }
    digits
}

/// Hours and minutes, e.g. "1:05", or with seconds, "1:05:32".
fn format_time(seconds: u64, with_seconds: bool) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    if with_seconds {
        format!("{hours}:{minutes:02}:{:02}", seconds % 60)
    } else {
        format!("{hours}:{minutes:02}")
    }
}

/// Tracked and planned seconds for the UI.
fn time_item(time: u64, goal: Option<u64>) -> TimeItem {
    TimeItem {
        text: format_time(time, false).into(),
        seconds_text: format_time(time, true).into(),
        goal: goal.map_or_default(|g| format_time(g, false)).into(),
        progress: goal.map_or(0.0, |g| time as f32 / g.max(1) as f32),
        form: TimeForm {
            hours: (time / 3600).to_string().into(),
            minutes: format!("{:02}", time / 60 % 60).into(),
            goal_hours: goal.map_or_default(|g| (g / 3600).to_string()).into(),
            goal_minutes: goal
                .map_or_default(|g| format!("{:02}", g / 60 % 60))
                .into(),
        },
    }
}

/// How many suggestions a field shows at most.
const MAX_SUGGESTIONS: usize = 8;

/// The index of a swatch in `Theme.yarn-colors`, -1 for none.
fn swatch_index(swatch: Option<&str>) -> i32 {
    swatch
        .and_then(|s| model::SWATCHES.iter().position(|k| *k == s))
        .map_or(-1, |i| i as i32)
}

/// The yarn line form as typed; weight and length shown unchanged keep the exact values of `line`.
fn yarn_line_spec<'a>(
    form: &'a YarnLineForm,
    units: Units,
    line: Option<&model::YarnLine>,
) -> YarnLineSpec<'a> {
    YarnLineSpec {
        brand: &form.brand,
        name: &form.name,
        fiber: &form.fiber,
        weight: units.weight_or(&form.weight, model::MAX_WEIGHT, line.and_then(|l| l.weight)),
        length: units.length_or(&form.length, model::MAX_LENGTH, line.and_then(|l| l.length)),
        hooks: (
            parse_hook_size(&form.hook_from),
            parse_hook_size(&form.hook_to),
        ),
        notes: &form.notes,
    }
}

/// The color form without the amount (`skeins_to_units`).
fn yarn_spec(form: &YarnForm) -> YarnSpec<'_> {
    YarnSpec {
        color: &form.color,
        color_code: &form.color_code,
        swatch: usize::try_from(form.swatch)
            .ok()
            .and_then(|i| model::SWATCHES.get(i).copied()),
        notes: &form.notes,
        amount: 0,
    }
}

/// The skeins of the color form in units of its line; empty means 1. When editing (`yarn`) and the
/// skeins are unchanged, the exact amount stays, e.g. 83 g shown as "1.7" skeins.
fn skeins_to_units(form: &YarnForm, unit: u32, yarn: Option<(&model::Yarn, bool)>) -> u32 {
    if let Some((yarn, decimal_comma)) = yarn
        && form.quantity.trim() == format_skeins(yarn.units(), unit, decimal_comma)
    {
        return yarn.units();
    }
    let skeins = if form.quantity.trim().is_empty() {
        1.0
    } else {
        parse_decimal(&form.quantity).unwrap_or(0.0)
    };
    to_units(skeins * f64::from(unit))
}

/// Skeins with at most one decimal, e.g. "1.4" or "2"; with a comma for German. A bit of yarn is at
/// least "0.1", so it doesn't look like nothing.
fn format_skeins(units: u32, unit: u32, decimal_comma: bool) -> String {
    let mut tenths = to_units(f64::from(units) * 10.0 / f64::from(unit));
    if units > 0 {
        tenths = tenths.max(1);
    }
    let text = if tenths.is_multiple_of(10) {
        (tenths / 10).to_string()
    } else {
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    if decimal_comma {
        text.replace('.', ",")
    } else {
        text
    }
}

/// Hundredths of a millimeter from "3.5", "3,5" or "3.5 mm".
fn parse_hook_size(text: &str) -> Option<u32> {
    let text = text.trim().trim_end_matches("mm").trim().replace(',', ".");
    let mm: f64 = text.parse().ok()?;
    let size = (mm * 100.0).round();
    (mm.is_finite() && size >= 0.0 && size <= f64::from(u32::MAX)).then_some(size as u32)
}

/// "3.50", "4.00" or "1.25": always two decimals, with a comma for German.
fn format_hook_size(size: u32, decimal_comma: bool) -> String {
    let text = format!("{}.{:02}", size / 100, size % 100);
    if decimal_comma {
        text.replace('.', ",")
    } else {
        text
    }
}

fn us_size(size: Option<u32>) -> UsHookSize {
    size.and_then(model::us_hook_size)
        .map_or_default(|us| UsHookSize {
            name: us.name.into(),
            steel: us.steel,
        })
}

fn hook_spec(form: &HookForm) -> HookSpec<'_> {
    HookSpec {
        size: parse_hook_size(&form.size),
        brand: &form.brand,
        kind: &form.kind,
    }
}

fn hook_item(hook: &model::Hook, decimal_comma: bool) -> HookItem {
    let size = format_hook_size(hook.size, decimal_comma);
    HookItem {
        id: hook.id as i32,
        us: us_size(Some(hook.size)),
        title: hook.title().into(),
        form: HookForm {
            size: size.as_str().into(),
            brand: hook.brand.as_str().into(),
            kind: hook.kind.as_str().into(),
        },
        size: size.into(),
    }
}

/// The name of a PDF's title without ".pdf", for a new project or pattern.
fn pdf_name(title: &str) -> &str {
    match title.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("pdf") && !stem.trim().is_empty() => stem,
        _ => title,
    }
}

fn part_item(part: &model::Part) -> PartItem {
    let piece = part.pieces_done + 1;
    let next = part.upcoming_reminders();
    PartItem {
        id: part.id as i32,
        name: part.name.as_str().into(),
        title: if part.quantity > 1 {
            format!("{} {piece}/{}", part.name, part.quantity).into()
        } else {
            part.name.as_str().into()
        },
        row: part.row as i32,
        goal: part.row_goal.unwrap_or(0) as i32,
        quantity: part.quantity as i32,
        piece: piece as i32,
        can_next_piece: part.can_start_next_piece(),
        at_last_row: part.row >= part.last_row(),
        reminders: ModelRc::new(VecModel::from(
            part.due_reminders()
                .iter()
                .map(|r| SharedString::from(r.text.as_str()))
                .collect::<Vec<_>>(),
        )),
        next_reminder: next
            .as_ref()
            .map_or_else(String::new, |(_, rs)| {
                rs.iter()
                    .map(|r| r.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .into(),
        next_in: next.map_or(0, |(row, _)| (row - part.row) as i32),
    }
}

impl From<model::Status> for ProjectStatus {
    fn from(status: model::Status) -> Self {
        match status {
            model::Status::Planned => ProjectStatus::Planned,
            model::Status::Active => ProjectStatus::Active,
            model::Status::Paused => ProjectStatus::Paused,
            model::Status::Finished => ProjectStatus::Finished,
        }
    }
}

impl From<ProjectStatus> for model::Status {
    fn from(status: ProjectStatus) -> Self {
        match status {
            ProjectStatus::Planned => model::Status::Planned,
            ProjectStatus::Active => model::Status::Active,
            ProjectStatus::Paused => model::Status::Paused,
            ProjectStatus::Finished => model::Status::Finished,
        }
    }
}

impl From<model::StatusFilter> for StatusFilter {
    fn from(filter: model::StatusFilter) -> Self {
        match filter {
            model::StatusFilter::All => StatusFilter::All,
            model::StatusFilter::Active => StatusFilter::Active,
            model::StatusFilter::Planned => StatusFilter::Planned,
            model::StatusFilter::Paused => StatusFilter::Paused,
            model::StatusFilter::Finished => StatusFilter::Finished,
        }
    }
}

impl From<StatusFilter> for model::StatusFilter {
    fn from(filter: StatusFilter) -> Self {
        match filter {
            StatusFilter::All => model::StatusFilter::All,
            StatusFilter::Active => model::StatusFilter::Active,
            StatusFilter::Planned => model::StatusFilter::Planned,
            StatusFilter::Paused => model::StatusFilter::Paused,
            StatusFilter::Finished => model::StatusFilter::Finished,
        }
    }
}

impl From<model::PatternSort> for PatternSort {
    fn from(sort: model::PatternSort) -> Self {
        match sort {
            model::PatternSort::Recent => PatternSort::Recent,
            model::PatternSort::Name => PatternSort::Name,
            model::PatternSort::Newest => PatternSort::Newest,
        }
    }
}

impl From<PatternSort> for model::PatternSort {
    fn from(sort: PatternSort) -> Self {
        match sort {
            PatternSort::Recent => model::PatternSort::Recent,
            PatternSort::Name => model::PatternSort::Name,
            PatternSort::Newest => model::PatternSort::Newest,
        }
    }
}

impl From<model::ProjectSort> for ProjectSort {
    fn from(sort: model::ProjectSort) -> Self {
        match sort {
            model::ProjectSort::Recent => ProjectSort::Recent,
            model::ProjectSort::Name => ProjectSort::Name,
            model::ProjectSort::Newest => ProjectSort::Newest,
            model::ProjectSort::Progress => ProjectSort::Progress,
            model::ProjectSort::Custom => ProjectSort::Custom,
        }
    }
}

impl From<ProjectSort> for model::ProjectSort {
    fn from(sort: ProjectSort) -> Self {
        match sort {
            ProjectSort::Recent => model::ProjectSort::Recent,
            ProjectSort::Name => model::ProjectSort::Name,
            ProjectSort::Newest => model::ProjectSort::Newest,
            ProjectSort::Progress => model::ProjectSort::Progress,
            ProjectSort::Custom => model::ProjectSort::Custom,
        }
    }
}

impl From<model::Language> for Language {
    fn from(language: model::Language) -> Self {
        match language {
            model::Language::System => Language::System,
            model::Language::De => Language::De,
            model::Language::En => Language::En,
        }
    }
}

impl From<Language> for model::Language {
    fn from(language: Language) -> Self {
        match language {
            Language::De => model::Language::De,
            Language::En => model::Language::En,
            Language::System => model::Language::System,
        }
    }
}

impl From<model::Appearance> for Appearance {
    fn from(appearance: model::Appearance) -> Self {
        match appearance {
            model::Appearance::System => Appearance::System,
            model::Appearance::Light => Appearance::Light,
            model::Appearance::Dark => Appearance::Dark,
        }
    }
}

impl From<Appearance> for model::Appearance {
    fn from(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Light => model::Appearance::Light,
            Appearance::Dark => model::Appearance::Dark,
            Appearance::System => model::Appearance::System,
        }
    }
}

impl From<model::LineColor> for LineColor {
    fn from(color: model::LineColor) -> Self {
        match color {
            model::LineColor::Magenta => LineColor::Magenta,
            model::LineColor::Red => LineColor::Red,
            model::LineColor::Orange => LineColor::Orange,
            model::LineColor::Blue => LineColor::Blue,
            model::LineColor::Green => LineColor::Green,
        }
    }
}

impl From<LineColor> for model::LineColor {
    fn from(color: LineColor) -> Self {
        match color {
            LineColor::Magenta => model::LineColor::Magenta,
            LineColor::Red => model::LineColor::Red,
            LineColor::Orange => model::LineColor::Orange,
            LineColor::Blue => model::LineColor::Blue,
            LineColor::Green => model::LineColor::Green,
        }
    }
}

#[cfg(test)]
mod tests;
