//! UI tests: the real app on Slint's testing backend (no window), driven through the same
//! accessibility labels and actions TalkBack uses, with a temporary data directory.

use std::path::Path;
use std::time::Duration;

use flausch::{App, ChangeItem, DialogKind, Language, ProjectSort, Screen, Store, Theme};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

/// Starts the app on `dir` as if it was launched again.
fn launch(dir: &Path) -> App {
    flausch::stop();
    let app = App::new().unwrap();
    flausch::start(&app, dir.to_path_buf()).unwrap();
    // Without animations, elements stand where they end up right away (`settle` only advances 1 ms).
    app.global::<Theme>().set_motion(false);
    app
}

/// Starts the app on an empty data directory, in English.
fn fresh() -> (App, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let dir = tempfile::tempdir().unwrap();
    let app = launch(dir.path());
    app.global::<Store>().invoke_set_language(Language::En);
    // Grams and meters, whatever the locale of the machine.
    app.global::<Store>().invoke_set_imperial(false);
    settle();
    (app, dir)
}

/// Runs pending change handlers and instantiates elements that appeared.
fn settle() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
}

/// Sets the window size in logical pixels; settles, so the navigation bar or rail matches it.
fn resize(app: &App, width: f32, height: f32) {
    app.window()
        .set_size(slint::LogicalSize::new(width, height));
    settle();
}

fn find(app: &App, role: AccessibleRole, label: &str) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(app, label).find(|e| e.accessible_role() == Some(role))
}

/// A button, a project card or one option of a choice.
fn control(app: &App, label: &str) -> Option<ElementHandle> {
    find(app, AccessibleRole::Button, label)
        .or_else(|| find(app, AccessibleRole::Tab, label))
        .or_else(|| find(app, AccessibleRole::ListItem, label))
        .or_else(|| find(app, AccessibleRole::RadioButton, label))
}

/// The topmost of several elements with the label, e.g. in a sheet over another one.
fn topmost(app: &App, role: AccessibleRole, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(app, label)
        .filter(|e| e.accessible_role() == Some(role))
        .last()
        .unwrap_or_else(|| panic!("no {role:?} {label:?}"))
}

fn exists(app: &App, label: &str) -> bool {
    control(app, label).is_some()
}

fn tap(app: &App, label: &str) {
    control(app, label)
        .unwrap_or_else(|| panic!("no button {label:?}"))
        .invoke_accessible_default_action();
    settle();
}

fn type_into(app: &App, label: &str, text: &str) {
    find(app, AccessibleRole::TextInput, label)
        .unwrap_or_else(|| panic!("no field {label:?}"))
        .set_accessible_value(text);
    settle();
}

/// The error a field shows below it, e.g. "From 1 to 999"; empty if none.
fn field_error(app: &App, label: &str) -> String {
    find(app, AccessibleRole::TextInput, label)
        .unwrap_or_else(|| panic!("no field {label:?}"))
        .accessible_description()
        .unwrap_or_default()
        .into()
}

/// Presses Enter in the focused field, which moves on to the next one.
fn enter(app: &App) {
    let key: slint::SharedString = Key::Return.into();
    app.window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
    app.window()
        .dispatch_event(WindowEvent::KeyReleased { text: key });
    settle();
}

/// Taps Back in the top bar. Waits first, because the app drops a second Back within 300 ms
/// (Android delivers one press twice).
fn go_back(app: &App) {
    std::thread::sleep(Duration::from_millis(310));
    if exists(app, "Back") {
        tap(app, "Back");
    } else {
        // A main area has the menu button instead; the system Back still works.
        store(app).invoke_back();
        settle();
    }
}

/// Opens a main area from the navigation bar, or the glossary, settings and about from the drawer (☰).
fn menu(app: &App, label: &str) {
    match label {
        "Yarn" | "Hooks" => {
            tap(app, "Materials");
            tap(app, label);
        }
        "Abbreviations" => {
            open_menu(app);
            tap(app, "Glossary");
        }
        _ => {
            open_menu(app);
            tap(app, label);
        }
    }
}

/// Opens the drawer (☰), or expands the rail of a wide window unless it is expanded already.
fn open_menu(app: &App) {
    if exists(app, "Menu") || !exists(app, "Close menu") {
        tap(app, "Menu");
    }
}

fn store(app: &App) -> Store<'_> {
    app.global::<Store>()
}

/// Creates a project in progress (new ones are planned).
fn create_project(app: &App, name: &str) {
    tap(app, "New project");
    type_into(app, "Name", name);
    tap(app, "Create");
    // On the project screen.
    set_status(app, "In progress");
}

/// Sets the status of the open project through the status chip and its menu.
fn set_status(app: &App, status: &str) {
    let current = match store(app).get_current().status {
        flausch::ProjectStatus::Planned => "Planned",
        flausch::ProjectStatus::Active => "In progress",
        flausch::ProjectStatus::Paused => "Paused",
        flausch::ProjectStatus::Finished => "Finished",
    };
    tap(app, &format!("Status: {current}"));
    assert!(store(app).get_menu_open());
    tap(app, status);
    assert!(!store(app).get_menu_open());
}

/// Picks an entry of the ⋮ menu of the project screen.
fn project_menu(app: &App, item: &str) {
    tap(app, "More options");
    tap(app, item);
}

fn add_part(app: &App, name: &str, rows: &str) {
    tap(app, "Add part");
    type_into(app, "Name", name);
    type_into(app, "Rows (optional)", rows);
    tap(app, "Add");
}

#[test]
fn counting_rows_survives_a_restart() {
    let (app, dir) = fresh();
    create_project(&app, "Bunny");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    add_part(&app, "Head", "12");
    assert_eq!(
        store(&app).get_screen(),
        Screen::Project,
        "adding a part stays"
    );

    tap(&app, "Head, row 0 of 12");
    assert_eq!(store(&app).get_screen(), Screen::Part);
    tap(&app, "Next row");
    tap(&app, "Next row");
    tap(&app, "Next row");
    tap(&app, "Previous row");
    assert_eq!(store(&app).get_part().row, 2);

    let app = launch(dir.path());
    settle();
    tap(&app, "Bunny");
    assert!(exists(&app, "Head, row 2 of 12"));
}

#[test]
fn the_counter_stops_at_the_goal() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    add_part(&app, "Ear", "2");
    tap(&app, "Ear, row 0 of 2");
    for _ in 0..3 {
        tap(&app, "Next row");
    }
    assert_eq!(store(&app).get_part().row, 2);
    assert!(store(&app).get_part().at_last_row);
    // The volume keys count the same way.
    store(&app).invoke_increment();
    assert_eq!(store(&app).get_part().row, 2);
    tap(&app, "Previous row");
    assert!(!store(&app).get_part().at_last_row);
}

/// The text of an element, e.g. a reminder at the counter.
fn shown(app: &App, label: &str) -> bool {
    find(app, AccessibleRole::Text, label).is_some()
}

#[test]
fn reminders_show_at_their_rows() {
    // The reminder sheet lies over the part dialog; both have these buttons.
    let tap_top = |app: &App, label: &str| {
        topmost(app, AccessibleRole::Button, label).invoke_accessible_default_action();
        settle();
    };
    let (app, dir) = fresh();
    resize(&app, 412., 2000.);
    create_project(&app, "Bunny");
    tap(&app, "Add part");
    type_into(&app, "Name", "Head");
    type_into(&app, "Rows (optional)", "12");
    tap(&app, "Add reminder");
    assert!(store(&app).get_reminder_open());
    type_into(&app, "Reminder", "Insert eyes");
    // Rows as in a print dialog; a range has to end after it starts.
    type_into(&app, "Rows", "3-2");
    assert_eq!(
        field_error(&app, "Rows"),
        "Rows like 12, 3, 8 or 7-12; 4- means from row 4 on"
    );
    tap_top(&app, "Add");
    assert!(store(&app).get_reminder_open(), "not taken");
    type_into(&app, "Rows", "3");
    tap_top(&app, "Add");
    assert!(!store(&app).get_reminder_open());
    assert_eq!(store(&app).get_dialog(), DialogKind::AddPart);
    tap(&app, "Add reminder");
    type_into(&app, "Reminder", "Increase");
    type_into(&app, "Rows", "2-");
    type_into(&app, "Every … rows (optional)", "4");
    tap_top(&app, "Add");
    assert_eq!(store(&app).get_part_reminders().row_count(), 2);
    tap(&app, "Add");
    assert_eq!(store(&app).get_dialog(), DialogKind::None);

    tap(&app, "Head, row 0 of 12");
    assert!(!shown(&app, "Reminder: Increase"));
    tap(&app, "Next row");
    assert!(shown(&app, "Next row: Increase"));
    tap(&app, "Next row");
    assert!(shown(&app, "Reminder: Increase"));
    assert!(shown(&app, "Next row: Insert eyes"));
    tap(&app, "Next row");
    assert!(shown(&app, "Reminder: Insert eyes"));
    assert!(!shown(&app, "Reminder: Increase"));
    assert!(shown(&app, "In 3 rows: Increase"));
    for _ in 0..3 {
        tap(&app, "Next row");
    }
    assert!(shown(&app, "Reminder: Increase"), "every 4 rows from row 2");

    // The part's form lists them; a tap edits one in its sheet, which also deletes it. Saved with the part.
    tap(&app, "More options");
    tap(&app, "Edit part");
    assert_eq!(store(&app).get_part_reminders().row_count(), 2);
    assert!(shown(&app, "Rows 2-, every 4 rows"));
    tap(&app, "Insert eyes");
    assert_eq!(
        store(&app).get_edited_reminder(),
        1,
        "sorted by their first row"
    );
    type_into(&app, "Rows", "3, 9");
    tap_top(&app, "Save");
    assert!(shown(&app, "Rows 3, 9"));
    tap(&app, "Increase");
    tap(&app, "Delete reminder");
    tap_top(&app, "Delete");
    assert_eq!(store(&app).get_part_reminders().row_count(), 1);
    // Back closes the reminder sheet first, then the part dialog without saving.
    tap(&app, "Insert eyes");
    go_back(&app);
    assert!(!store(&app).get_reminder_open());
    assert_eq!(store(&app).get_dialog(), DialogKind::EditPart);
    go_back(&app);
    tap(&app, "More options");
    tap(&app, "Edit part");
    assert_eq!(
        store(&app).get_part_reminders().row_count(),
        2,
        "nothing changes without Save"
    );
    tap(&app, "Increase");
    tap(&app, "Delete reminder");
    tap_top(&app, "Delete");
    tap(&app, "Save");
    assert!(!shown(&app, "Reminder: Increase"));

    // They belong to the pattern and are kept.
    let app = launch(dir.path());
    settle();
    tap(&app, "Bunny");
    tap(&app, "Head, row 6 of 12");
    tap(&app, "Previous row");
    tap(&app, "Previous row");
    tap(&app, "Previous row");
    assert!(shown(&app, "Reminder: Insert eyes"));
}

#[test]
fn forms_keep_to_their_limits() {
    let (app, _dir) = fresh();
    resize(&app, 412., 2000.);
    create_project(&app, "Bunny");
    tap(&app, "Add part");
    type_into(&app, "Name", "Leg");
    for (rows, error) in [
        ("1000", "From 1 to 999"),
        ("-3", "From 1 to 999"),
        ("0", "From 1 to 999"),
        ("999", ""),
        ("", ""),
    ] {
        type_into(&app, "Rows (optional)", rows);
        assert_eq!(field_error(&app, "Rows (optional)"), error, "{rows}");
    }
    type_into(&app, "How many (optional)", "1000");
    tap(&app, "Add");
    assert_eq!(store(&app).get_dialog(), DialogKind::AddPart, "not taken");
    type_into(&app, "How many (optional)", "4");
    // Names count their characters near the limit and can't be longer.
    type_into(&app, "Name", &"x".repeat(41));
    tap(&app, "Add");
    assert_eq!(store(&app).get_dialog(), DialogKind::AddPart, "too long");
    type_into(&app, "Name", &"x".repeat(40));
    tap(&app, "Add");
    assert_eq!(store(&app).get_dialog(), DialogKind::None);
    assert_eq!(store(&app).get_parts().row_data(0).unwrap().quantity, 4);

    go_back(&app);
    menu(&app, "Yarn");
    tap(&app, "Add yarn");
    type_into(&app, "Grams per skein", "5000");
    assert_eq!(field_error(&app, "Grams per skein"), "From 1 to 1,000");
    type_into(&app, "Hook from (mm)", "50");
    assert_eq!(field_error(&app, "Hook from (mm)"), "From 0.5 to 30 mm");
    tap(&app, "Add");
    assert_eq!(
        store(&app).get_dialog(),
        DialogKind::AddYarnLine,
        "not taken"
    );
    type_into(&app, "Grams per skein", "50");
    type_into(&app, "Hook from (mm)", "4");
    tap(&app, "Add");
    type_into(&app, "Color", "Black");
    for skeins in ["100", "2.55", "-1"] {
        type_into(&app, "Skeins", skeins);
        assert_eq!(
            field_error(&app, "Skeins"),
            "Up to 99 skeins, e.g. 2.5",
            "{skeins}"
        );
    }
    type_into(&app, "Skeins", "98,5");
    tap(&app, "Add");
    assert_eq!(store(&app).get_dialog(), DialogKind::None);
    // + stops at 99 skeins.
    tap(&app, "One skein more of Black");
    assert!(
        !control(&app, "One skein more of Black")
            .unwrap()
            .accessible_enabled()
            .unwrap_or(true)
    );
    let line = store(&app).get_current_yarn_line();
    assert_eq!(line.colors.row_data(0).unwrap().amount.units, 99 * 50);
}

#[test]
fn progress_bar_reports_the_current_fraction() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    add_part(&app, "Head", "4");
    tap(&app, "Head, row 0 of 4");
    tap(&app, "Next row");
    tap(&app, "Next row");

    let progress = ElementHandle::find_by_element_type_name(&app, "ProgressBar")
        .find(|element| element.accessible_role() == Some(AccessibleRole::ProgressIndicator))
        .expect("counter progress indicator");
    assert_eq!(progress.accessible_value().as_deref(), Some("0.5"));
    assert_eq!(progress.accessible_value_minimum(), Some(0.0));
    assert_eq!(progress.accessible_value_maximum(), Some(1.0));
    let fill = ElementHandle::find_by_element_id(&app, "ProgressBar::fill")
        .next()
        .expect("progress fill");
    assert!((fill.absolute_position().x - progress.absolute_position().x).abs() < 0.1);
    assert!((fill.size().width - progress.size().width * 0.5).abs() < 0.1);
}

#[test]
fn status_and_notes() {
    let (app, dir) = fresh();
    resize(&app, 412., 2000.);
    create_project(&app, "Bunny");
    set_status(&app, "Paused");
    assert_eq!(
        store(&app).get_current().status,
        flausch::ProjectStatus::Paused
    );

    tap(&app, "Add notes");
    assert_eq!(store(&app).get_dialog(), DialogKind::Notes);
    type_into(&app, "Notes", "4 mm hook");
    tap(&app, "Save");
    assert!(exists(&app, "Edit notes"));

    let app = launch(dir.path());
    resize(&app, 412., 2000.);
    settle();
    tap(&app, "Bunny (Paused)");
    assert_eq!(store(&app).get_current().notes, "4 mm hook");

    // ✕ clears long notes at once.
    tap(&app, "Edit notes");
    tap(&app, "Clear Notes");
    tap(&app, "Save");
    assert_eq!(store(&app).get_current().notes, "");
    assert!(exists(&app, "Add notes"));
}

#[test]
fn a_new_project_starts_with_status_and_notes() {
    let (app, _dir) = fresh();
    tap(&app, "New project");
    // PDF and parts belong to the pattern: the new pattern form and the project page take them.
    assert!(!exists(&app, "Add part") && !exists(&app, "Add PDF pattern"));
    type_into(&app, "Name", "Scarf");
    tap(&app, "Planned");
    type_into(&app, "Notes", "Blue yarn");
    tap(&app, "Create");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    let current = store(&app).get_current();
    assert_eq!(current.status, flausch::ProjectStatus::Planned);
    assert_eq!(current.notes, "Blue yarn");
    assert_eq!(current.pattern_name, "Scarf");
    assert_eq!(store(&app).get_parts().row_count(), 0);
}

#[test]
fn the_first_project_adds_its_pattern_on_the_way() {
    let (app, _dir) = fresh();
    resize(&app, 412.0, 1600.0);
    tap(&app, "New project");
    tap(&app, "Planned");
    // The library is empty, but takes a new pattern right there.
    tap(&app, "From the library");
    tap(&app, "New pattern");
    assert!(store(&app).get_new_pattern_open());
    // The form of the pattern lies over the one of the project.
    topmost(&app, AccessibleRole::TextInput, "Name").set_accessible_value("Bunny");
    tap(&app, "Add part");
    type_into(&app, "Part", "Head");
    topmost(&app, AccessibleRole::Button, "Create").invoke_accessible_default_action();
    settle();

    // Back in the project form, with the pattern picked and its name taken over.
    assert!(!store(&app).get_new_pattern_open() && !store(&app).get_pattern_picker_open());
    assert_eq!(store(&app).get_dialog(), DialogKind::Create);
    assert_eq!(store(&app).get_new_pattern().name, "Bunny");
    tap(&app, "Create");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    let current = store(&app).get_current();
    assert_eq!(
        (current.name.as_str(), current.pattern_name.as_str()),
        ("Bunny", "Bunny")
    );
    assert_eq!(current.active.name, "Head");
    assert_eq!(store(&app).get_patterns().row_count(), 1);
}

#[test]
fn a_new_pattern_starts_with_its_parts() {
    let (app, _dir) = fresh();
    // Tall enough for the whole form: elements scrolled out of view can't be found.
    resize(&app, 412.0, 1600.0);
    tap(&app, "Patterns");
    tap(&app, "New pattern");
    type_into(&app, "Name", "Scarf");
    // The fields of a part open with "Add part".
    assert!(find(&app, AccessibleRole::TextInput, "Part").is_none());
    tap(&app, "Add part");
    type_into(&app, "Part", "Left half");
    type_into(&app, "Rows", "120");
    tap(&app, "Add part");
    type_into(&app, "Part", "Fringe");
    type_into(&app, "How many", "12");
    tap(&app, "Create");
    assert_eq!(store(&app).get_screen(), Screen::Pattern);
    let parts: Vec<_> = store(&app).get_pattern_parts().iter().collect();
    assert_eq!(parts.len(), 2, "a part typed in but not added counts, too");
    assert_eq!(parts[0].goal, 120);
    assert_eq!(parts[1].quantity, 12);

    // A project from it works on the first part.
    tap(&app, "Start project");
    assert_eq!(store(&app).get_current().active.name, "Left half");
}

#[test]
fn a_part_made_several_times() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    tap(&app, "Add part");
    type_into(&app, "Name", "Leg");
    type_into(&app, "Rows (optional)", "2");
    type_into(&app, "How many (optional)", "4");
    tap(&app, "Add");
    tap(&app, "Leg 1/4, row 0 of 2");
    tap(&app, "Next row");
    assert!(!exists(&app, "Next piece (2/4)"));
    tap(&app, "Next row");
    tap(&app, "Next piece (2/4)");
    assert_eq!(store(&app).get_part().title, "Leg 2/4");
    assert_eq!(store(&app).get_current().rows_done, 2);
    tap(&app, "Previous row");
    assert_eq!(
        (store(&app).get_part().piece, store(&app).get_part().row),
        (1, 2)
    );
}

#[test]
fn resetting_and_deleting_ask_first() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    add_part(&app, "Head", "");
    tap(&app, "Head, row 0");
    tap(&app, "Next row");

    // Resetting asks right above the counter.
    tap(&app, "Reset counter");
    tap(&app, "Keep");
    assert_eq!(store(&app).get_part().row, 1);
    tap(&app, "Reset counter");
    tap(&app, "Reset");
    assert_eq!(store(&app).get_part().row, 0);

    // The part page deletes from its ⋮ menu and asks right there, like the project.
    project_menu(&app, "Delete part");
    tap(&app, "Keep");
    assert_eq!(store(&app).get_screen(), Screen::Part);
    project_menu(&app, "Delete part");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    assert_eq!(store(&app).get_parts().row_count(), 0);

    project_menu(&app, "Delete project");
    tap(&app, "Keep");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    project_menu(&app, "Delete project");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_screen(), Screen::List);
    assert!(!store(&app).get_has_projects());
}

#[test]
fn a_part_is_edited_and_deleted_from_the_project() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    add_part(&app, "Head", "");
    add_part(&app, "Leg", "");

    tap(&app, "Edit Head");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    type_into(&app, "Rows (optional)", "8");
    tap(&app, "Save");
    assert!(exists(&app, "Head, row 0 of 8"));
    assert_eq!(store(&app).get_part().name, "Leg", "still counting the leg");

    tap(&app, "Edit Head");
    tap(&app, "Delete part");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    assert!(!exists(&app, "Head, row 0 of 8"));
    assert!(exists(&app, "Leg, row 0"));
}

#[test]
fn time_is_tracked_and_planned() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    assert!(!exists(&app, "Start timer"), "off until switched on");
    project_menu(&app, "Track time");
    tap(&app, "Start timer");
    assert!(store(&app).get_timer_running());
    tap(&app, "Stop timer");
    assert!(!store(&app).get_timer_running());

    tap(&app, "Edit time");
    // Minutes past 5 can only be one digit.
    type_into(&app, "Planned time (optional), minutes", "7");
    assert_eq!(
        find(
            &app,
            AccessibleRole::TextInput,
            "Planned time (optional), minutes"
        )
        .unwrap()
        .accessible_value()
        .unwrap(),
        "07"
    );
    type_into(&app, "Planned time (optional), hours", "10");
    type_into(&app, "Planned time (optional), minutes", "");
    type_into(&app, "Time crocheted, hours", "2");
    type_into(&app, "Time crocheted, minutes", "30");
    tap(&app, "Save");
    let time = store(&app).get_project_time();
    assert_eq!((time.text.as_str(), time.goal.as_str()), ("2:30", "10:00"));

    // Resetting asks first and keeps the plan.
    tap(&app, "Reset time");
    tap(&app, "Reset");
    let time = store(&app).get_project_time();
    assert_eq!((time.text.as_str(), time.goal.as_str()), ("0:00", "10:00"));

    // The counter has the stopwatch, too.
    add_part(&app, "Head", "");
    tap(&app, "Head, row 0");
    assert_eq!(store(&app).get_screen(), Screen::Part);
    tap(&app, "Start timer, 0:00 h");
    assert!(store(&app).get_timer_running());

    // Switched off, the time is hidden and stops, but stays.
    go_back(&app);
    project_menu(&app, "Stop tracking time");
    assert!(!store(&app).get_timer_running());
    assert!(!exists(&app, "Start timer"));
    project_menu(&app, "Track time");
    assert_eq!(store(&app).get_project_time().goal, "10:00");
}

#[test]
fn search_finds_projects_by_part_name() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    add_part(&app, "Ears", "");
    go_back(&app);
    create_project(&app, "Scarf");
    go_back(&app);
    assert!(exists(&app, "Bunny") && exists(&app, "Scarf"));

    tap(&app, "Search");
    assert!(!exists(&app, "Clear search"), "nothing to clear yet");
    type_into(&app, "Search", "ears");
    assert!(exists(&app, "Bunny"));
    assert!(!exists(&app, "Scarf"));

    // ✕ clears the query but keeps the search open; ← closes it.
    tap(&app, "Clear search");
    assert!(store(&app).get_search_open());
    assert_eq!(store(&app).get_query(), "");
    assert!(exists(&app, "Scarf"));
    type_into(&app, "Search", "ears");
    tap(&app, "Close search");
    assert!(!store(&app).get_search_open());
    assert!(exists(&app, "Scarf"));
}

#[test]
fn projects_are_organized_in_folders() {
    let (app, dir) = fresh();
    create_project(&app, "Scarf");
    go_back(&app);
    assert!(
        !exists(&app, "Move to folder"),
        "no folder row without folders"
    );

    // A new folder (from the ⋮ menu) opens right away, and projects created in it stay there.
    tap(&app, "More options");
    assert!(store(&app).get_menu_open());
    tap(&app, "New folder");
    assert!(!store(&app).get_menu_open());
    type_into(&app, "Name", "Toys");
    tap(&app, "Create");
    assert_eq!(store(&app).get_folder().name, "Toys");
    assert!(!exists(&app, "Scarf"));
    create_project(&app, "Bunny");
    go_back(&app);
    assert!(exists(&app, "Bunny"));
    go_back(&app);
    assert!(exists(&app, "Folder Toys, 1 project"));
    assert!(exists(&app, "Scarf") && !exists(&app, "Bunny"));

    // Moving a project from its screen (⋮ menu).
    tap(&app, "Scarf");
    project_menu(&app, "Move to folder");
    tap(&app, "Toys");
    tap(&app, "More options");
    assert!(exists(&app, "In folder Toys"));
    store(&app).set_menu_open(false);
    settle();
    go_back(&app);
    assert!(exists(&app, "Folder Toys, 2 projects"));
    assert!(!exists(&app, "Scarf"));

    // The search looks into every folder.
    tap(&app, "Search");
    type_into(&app, "Search", "scarf");
    assert!(exists(&app, "Scarf"));
    assert!(!exists(&app, "Folder Toys, 2 projects"));
    tap(&app, "Close search");

    let app = launch(dir.path());
    settle();
    tap(&app, "Folder Toys, 2 projects");
    tap(&app, "More options");
    tap(&app, "Rename folder");
    type_into(&app, "Name", "Amigurumi");
    tap(&app, "Save");
    assert_eq!(store(&app).get_folder().name, "Amigurumi");
    assert!(!exists(&app, "Delete folder"), "renaming doesn't delete");

    // Deleting the folder asks first and keeps its projects.
    tap(&app, "More options");
    tap(&app, "Delete folder");
    tap(&app, "Keep");
    assert_eq!(store(&app).get_folder().name, "Amigurumi");
    tap(&app, "More options");
    tap(&app, "Delete folder");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_folder().id, 0);
    assert!(exists(&app, "Scarf") && exists(&app, "Bunny"));
    assert!(!exists(&app, "Move to folder"));
}

#[test]
fn the_list_filters_and_groups_by_status() {
    let (app, dir) = fresh();
    create_project(&app, "Bunny");
    set_status(&app, "Finished");
    go_back(&app);
    create_project(&app, "Hat");
    set_status(&app, "Planned");
    go_back(&app);
    create_project(&app, "Scarf");
    go_back(&app);

    // Finished projects wait in a collapsed section at the bottom; the other groups have a header.
    let header = |app: &App, title: &str| find(app, AccessibleRole::Text, title).is_some();
    assert!(exists(&app, "Scarf") && exists(&app, "Hat (Planned)"));
    assert!(header(&app, "Planned & paused"));
    assert!(!exists(&app, "Bunny (Finished)"));
    tap(&app, "Show finished projects (1)");
    assert!(exists(&app, "Bunny (Finished)"));
    tap(&app, "Hide finished projects (1)");
    assert!(!exists(&app, "Bunny (Finished)"));

    tap(&app, "Planned");
    assert!(exists(&app, "Hat (Planned)"));
    assert!(!exists(&app, "Scarf"));
    assert!(
        !header(&app, "Planned & paused"),
        "one status needs no header"
    );
    let app = launch(dir.path());
    settle();
    assert!(exists(&app, "Hat (Planned)"));
    assert!(!exists(&app, "Scarf"), "the filter is kept");

    tap(&app, "All");
    tap(&app, "Search");
    type_into(&app, "Search", "finis");
    assert!(exists(&app, "Bunny (Finished)"));
    assert!(!exists(&app, "Scarf") && !exists(&app, "Hat (Planned)"));
}

#[test]
fn the_list_can_be_sorted_by_name() {
    let (app, dir) = fresh();
    create_project(&app, "bunny");
    go_back(&app);
    create_project(&app, "Hat");
    go_back(&app);
    let names = |app: &App| -> Vec<String> {
        store(app)
            .get_projects()
            .iter()
            .map(|p| p.name.to_string())
            .collect()
    };
    assert_eq!(names(&app), ["Hat", "bunny"]);

    tap(&app, "More options");
    tap(&app, "Sort");
    assert_eq!(store(&app).get_dialog(), DialogKind::Sort);
    tap(&app, "Name");
    assert_eq!(store(&app).get_dialog(), DialogKind::None);
    assert_eq!(names(&app), ["bunny", "Hat"]);

    let app = launch(dir.path());
    settle();
    assert_eq!(names(&app), ["bunny", "Hat"], "the order is kept");
}

#[test]
fn projects_can_be_moved_by_hand() {
    use slint::LogicalPosition;
    use slint::platform::PointerEventButton;

    let (app, dir) = fresh();
    resize(&app, 412.0, 924.0);
    // A planned project, so the groups get headers above the cards.
    create_project(&app, "P");
    set_status(&app, "Planned");
    go_back(&app);
    for name in ["A", "B", "C"] {
        create_project(&app, name);
        go_back(&app);
    }
    let names = |app: &App| -> Vec<String> {
        store(app)
            .get_projects()
            .iter()
            .map(|p| p.name.to_string())
            .collect()
    };
    let card = |app: &App, name: &str| find(app, AccessibleRole::ListItem, name).unwrap();
    assert_eq!(names(&app), ["C", "B", "A", "P"]);

    // TalkBack's "Move up" action.
    card(&app, "A").invoke_accessible_increment_action();
    settle();
    assert_eq!(names(&app), ["C", "A", "B", "P"]);
    assert_eq!(store(&app).get_project_sort(), ProjectSort::Custom);

    // Hold C, then drag it down past A.
    let c = card(&app, "C");
    let start = c.absolute_position();
    let size = c.size();
    let mut position =
        LogicalPosition::new(start.x + size.width / 3.0, start.y + size.height / 2.0);
    let window = app.window();
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(700));
    for _ in 0..12 {
        position.y += 10.0;
        window.dispatch_event(WindowEvent::PointerMoved { position });
        settle();
    }
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
    settle();
    assert_eq!(names(&app), ["A", "C", "B", "P"]);
    assert_eq!(store(&app).get_screen(), Screen::List, "a drag is no tap");

    let app = launch(dir.path());
    settle();
    assert_eq!(names(&app), ["A", "C", "B", "P"], "the order is kept");
}

#[test]
fn escape_closes_the_dialog_first() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    project_menu(&app, "Rename project");
    assert_eq!(store(&app).get_dialog(), DialogKind::Edit);

    let press = |key: Key| {
        let window = app.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        window.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        settle();
    };
    press(Key::Escape);
    assert_eq!(store(&app).get_dialog(), DialogKind::None);
    assert_eq!(store(&app).get_screen(), Screen::Project);

    std::thread::sleep(Duration::from_millis(310));
    press(Key::Escape);
    assert_eq!(store(&app).get_screen(), Screen::List);
}

#[test]
fn the_language_setting_is_applied_and_kept() {
    let (app, dir) = fresh();
    // A phone: wide windows show no Back on the settings.
    resize(&app, 412., 2000.);
    menu(&app, "Settings");
    tap(&app, "Deutsch");
    assert!(exists(&app, "Zurück"));

    let app = launch(dir.path());
    settle();
    assert!(exists(&app, "Neues Projekt"));
}

#[test]
fn donating_opens_the_page_in_the_browser() {
    let (app, _dir) = fresh();
    resize(&app, 412., 2000.);
    menu(&app, "Donate");
    assert_eq!(store(&app).get_screen(), Screen::Donate);
    // Don't start a browser in the test.
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log = opened.clone();
    store(&app).on_open_url(move |url| log.borrow_mut().push(url.to_string()));
    tap(&app, "GitHub Sponsors");
    tap(&app, "Liberapay");
    assert_eq!(
        *opened.borrow(),
        [
            "https://github.com/sponsors/ldrick",
            "https://liberapay.com/ldrick"
        ]
    );
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
}

#[test]
fn the_website_opens_in_the_browser() {
    let (app, _dir) = fresh();
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log = opened.clone();
    store(&app).on_open_url(move |url| log.borrow_mut().push(url.to_string()));
    tap(&app, "Menu");
    assert_eq!(
        control(&app, "Website")
            .unwrap()
            .accessible_description()
            .unwrap(),
        "Opens in the browser"
    );
    tap(&app, "Website");
    assert_eq!(*opened.borrow(), ["https://ldrick.github.io/flausch/"]);
    assert_eq!(store(&app).get_screen(), Screen::List);
    assert!(!store(&app).get_drawer_open());
}

#[test]
fn about_pages_show_the_app_and_the_changelog() {
    let (app, _dir) = fresh();
    assert_eq!(store(&app).get_dialog(), DialogKind::None);
    resize(&app, 412., 924.);
    menu(&app, "About Flausch");
    assert_eq!(store(&app).get_screen(), Screen::About);
    assert!(!store(&app).get_drawer_open());
    // Back returns to the drawer it came from.
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
    assert!(store(&app).get_drawer_open());
    tap(&app, "About Flausch");
    let description = "A crochet companion. Flausch is German for fluff and sounds like “fl”, then “ow” as in “now”, then “sh”.";
    assert!(find(&app, AccessibleRole::Text, description).is_some());
    assert!(
        find(
            &app,
            AccessibleRole::Text,
            "Made with love in the Black Forest"
        )
        .is_some()
    );
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);

    let text = "Longer text that has to wrap onto several lines on the page, ".repeat(3);
    let points = |points: &[&str]| {
        ModelRc::new(VecModel::from(
            points
                .iter()
                .map(|&p| p.into())
                .collect::<Vec<slint::SharedString>>(),
        ))
    };
    store(&app).set_changes(ModelRc::new(VecModel::from(vec![
        ChangeItem {
            version: "1.1.0".into(),
            points: points(&[&text, "Dark mode"]),
        },
        ChangeItem {
            version: "1.0.0".into(),
            points: points(&["First release"]),
        },
    ])));
    menu(&app, "Changelog");
    assert_eq!(store(&app).get_screen(), Screen::Changelog);
    let point = find(&app, AccessibleRole::Text, &text).expect("the point is listed");
    // The row must be tall enough for the wrapped text.
    assert!(point.size().height > 40.);
    for label in [
        "Version 1.1.0",
        "Dark mode",
        "Version 1.0.0",
        "First release",
    ] {
        assert!(
            ElementHandle::find_by_accessible_label(&app, label)
                .next()
                .is_some(),
            "{label} is listed"
        );
    }
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
}

#[test]
fn the_abbreviation_table_translates_and_searches() {
    let (app, _dir) = fresh();
    menu(&app, "Abbreviations");
    assert_eq!(store(&app).get_screen(), Screen::Abbreviations);
    let chain = "Luftmasche (Lm). US: ch, chain. UK: ch, chain";
    assert!(find(&app, AccessibleRole::Text, chain).is_some());

    // "dc" is a German Stäbchen in a US pattern, but a feste Masche in a UK one.
    tap(&app, "Search");
    type_into(&app, "Search", "dc");
    let rows = |app: &App| {
        store(app)
            .get_abbreviations()
            .iter()
            .map(|t| t.de_name.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&app)[..2], ["feste Masche", "Stäbchen"]);
    assert!(find(&app, AccessibleRole::Text, chain).is_none());
    assert!(
        find(
            &app,
            AccessibleRole::Text,
            "feste Masche (fM, fe M). US: sc, single crochet. UK: dc, double crochet. \
             The UK term means something else in a US pattern."
        )
        .is_some()
    );

    type_into(&app, "Search", "xyz");
    assert_eq!(rows(&app), Vec::<String>::new());
    assert!(find(&app, AccessibleRole::Text, "No matching abbreviations").is_some());

    // Back clears the search first, then goes to the projects.
    go_back(&app);
    assert_eq!(rows(&app).len(), 34);
    tap(&app, "Search");
    type_into(&app, "Search", "dc");
    go_back(&app);
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
    menu(&app, "Abbreviations");
    assert_eq!(rows(&app).len(), 34, "the search starts over");
}

#[test]
fn the_settings_hold_only_settings() {
    let (app, _dir) = fresh();
    // Everything fits on a phone screen (Pixel 9a), without scrolling.
    resize(&app, 412., 924.);
    menu(&app, "Settings");
    for label in [
        "Deutsch",
        "Keep screen on",
        "Count with volume keys",
        "Green",
        "Backup",
    ] {
        assert!(
            ElementHandle::find_by_accessible_label(&app, label)
                .next()
                .is_some(),
            "{label} is there"
        );
    }
    for label in ["Glossary", "About Flausch", "Donate", "Website"] {
        assert!(!exists(&app, label), "{label} is in the menu now");
    }

    // On by default.
    find(&app, AccessibleRole::Switch, "Keep screen on")
        .unwrap()
        .invoke_accessible_default_action();
    settle();
    assert!(!store(&app).get_keep_screen_on());
    assert!(store(&app).get_haptics());
    find(&app, AccessibleRole::Switch, "Vibrate on tap")
        .unwrap()
        .invoke_accessible_default_action();
    settle();
    assert!(!store(&app).get_haptics());
    tap(&app, "Backup");
    assert_eq!(store(&app).get_screen(), Screen::Backup);
    assert!(exists(&app, "Export") && exists(&app, "Import"));
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::Settings);
}

/// Left edge and top of an element in the window.
fn position(app: &App, label: &str) -> (f32, f32) {
    let p = control(app, label)
        .unwrap_or_else(|| panic!("no button {label:?}"))
        .absolute_position();
    (p.x, p.y)
}

#[test]
fn a_tablet_gets_a_rail_a_grid_and_two_columns() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    add_part(&app, "Head", "20");

    // Tablet in landscape: the parts sit beside the photos.
    resize(&app, 1280., 800.);
    settle();
    let (photo_x, photo_y) = position(&app, "Choose photo");
    let (part_x, part_y) = position(&app, "Add part");
    assert!(photo_x < 640. && part_x > 640., "two columns");
    assert!(part_y < photo_y + 100.);

    // The navigation rail at the left, the projects in a grid.
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
    let (tab_x, tab_y) = position(&app, "Patterns");
    assert!(tab_x < 80. && tab_y < 700., "rail at the left edge");
    create_project(&app, "Hat");
    go_back(&app);
    let (bunny_x, bunny_y) = position(&app, "Bunny");
    let (hat_x, hat_y) = position(&app, "Hat");
    assert!(
        (bunny_y - hat_y).abs() < 1. && (bunny_x - hat_x).abs() > 100.,
        "side by side"
    );

    // ☰ sits in the rail and expands it beside the content: the tabs with their labels, then the pages of the
    // drawer. It stays expanded on another tab, until ⇤ collapses it.
    tap(&app, "Menu");
    assert!(!store(&app).get_drawer_open());
    assert!(exists(&app, "Close menu") && exists(&app, "Glossary"));
    let (hat_x_expanded, _) = position(&app, "Hat");
    assert!(hat_x_expanded > hat_x, "the content moves over");
    find(&app, AccessibleRole::Button, "Patterns")
        .expect("the tab in the expanded rail")
        .invoke_accessible_default_action();
    settle();
    assert_eq!(store(&app).get_screen(), Screen::Patterns);
    assert!(exists(&app, "Close menu"), "still expanded");

    // The rail stays beside the pages of the menu, too; another one takes the place of the page shown.
    tap(&app, "Settings");
    assert_eq!(store(&app).get_screen(), Screen::Settings);
    assert!(exists(&app, "Close menu") && !exists(&app, "Back"));
    resize(&app, 1280., 2000.);
    tap(&app, "Backup");
    assert!(exists(&app, "Close menu") && exists(&app, "Back"));
    resize(&app, 1280., 800.);
    tap(&app, "Glossary");
    assert_eq!(store(&app).get_screen(), Screen::Abbreviations);
    assert!(exists(&app, "Close menu") && !exists(&app, "Back"));
    tap(&app, "Close menu");
    assert!(exists(&app, "Menu") && exists(&app, "Projects"));
    go_back(&app);
    assert_eq!(
        store(&app).get_screen(),
        Screen::Patterns,
        "back to the tab"
    );
    assert!(exists(&app, "Menu") && !exists(&app, "Glossary"));
    tap(&app, "Projects");

    // Forms are basic dialogs there: Cancel at the bottom instead of Back.
    tap(&app, "New project");
    assert!(exists(&app, "Cancel") && !exists(&app, "Back"));
    tap(&app, "Cancel");
    assert_eq!(store(&app).get_dialog(), DialogKind::None);

    // A phone in landscape keeps the bar (the window is low), like Android's NavigationSuiteScaffold.
    resize(&app, 924., 412.);
    settle();
    let (_, tab_y) = position(&app, "Patterns");
    assert!(tab_y > 412. - 80. - 1., "bar at the bottom in landscape");

    // On a phone: the bar at the bottom and one column.
    resize(&app, 412., 924.);
    settle();
    let (_, tab_y) = position(&app, "Patterns");
    assert!(tab_y > 924. - 80. - 1., "bar at the bottom");
    let (bunny_x, bunny_y) = position(&app, "Bunny");
    let (hat_x, hat_y) = position(&app, "Hat");
    assert!(
        (bunny_x - hat_x).abs() < 1. && (bunny_y - hat_y).abs() > 50.,
        "one below the other"
    );
    tap(&app, "Bunny");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    let (photo_x, photo_y) = position(&app, "Choose photo");
    let (part_x, part_y) = position(&app, "Add part");
    assert!(
        (photo_x - part_x).abs() < 1. && part_y > photo_y,
        "one column"
    );
}

/// Adds a yarn line to the stash (open) and its first color; stays on the page of the line.
fn add_yarn(app: &App, line: &[(&str, &str)], color: &[(&str, &str)]) {
    tap(app, "Add yarn");
    for (field, text) in line {
        type_into(app, field, text);
    }
    tap(app, "Add");
    assert_eq!(store(app).get_screen(), Screen::YarnLine);
    assert_eq!(
        store(app).get_dialog(),
        DialogKind::AddYarn,
        "asks for a color"
    );
    add_color(app, color);
}

/// Adds a color on the page of a yarn line.
fn add_color(app: &App, color: &[(&str, &str)]) {
    if store(app).get_dialog() != DialogKind::AddYarn {
        tap(app, "Add color");
    }
    for (field, text) in color {
        type_into(app, field, text);
    }
    tap(app, "Add");
    assert_eq!(store(app).get_dialog(), DialogKind::None);
}

#[test]
fn the_yarn_stash_keeps_yarn_lines_and_colors() {
    let (app, dir) = fresh();
    resize(&app, 412., 2000.);
    // The drawer closes with Back, before anything else.
    tap(&app, "Menu");
    assert!(store(&app).get_drawer_open());
    assert!(store(&app).invoke_back());
    assert!(!store(&app).get_drawer_open());
    assert_eq!(store(&app).get_screen(), Screen::List);

    menu(&app, "Yarn");
    assert_eq!(store(&app).get_screen(), Screen::Stash);
    assert!(!store(&app).get_menu_open());
    add_yarn(
        &app,
        &[
            ("Brand", "Schachenmayr"),
            ("Yarn", "Catania"),
            ("Fiber", "100% cotton"),
            ("Grams per skein", "50"),
            ("Meters per skein", "125"),
            ("Hook from (mm)", "4"),
            ("Hook to (mm)", "2,5"),
            ("Notes", "Washable"),
        ],
        &[("Color", "Black"), ("Color no.", "112"), ("Skeins", "3")],
    );
    let line = store(&app).get_current_yarn_line();
    assert_eq!(
        line.hooks, "2.50\u{2060}–\u{2060}4.00\u{a0}mm",
        "from the smallest"
    );
    assert_eq!(line.form.notes, "Washable");
    // Without a number of skeins, it is one; the swatch shows on the card.
    tap(&app, "Add color");
    type_into(&app, "Color", "White");
    type_into(&app, "Color no.", "001");
    tap(&app, "White");
    tap(&app, "Add");
    let line = store(&app).get_current_yarn_line();
    let colors: Vec<_> = line.colors.iter().map(|y| y.color.to_string()).collect();
    assert_eq!(colors, ["White 001", "Black 112"], "by number");
    assert_eq!(line.colors.row_data(0).unwrap().form.swatch, 0);
    assert_eq!(line.skeins, "4");

    // −/+ count the skeins of a color right on the page.
    tap(&app, "One skein more of White 001");
    tap(&app, "One skein less of Black 112");
    assert!(exists(&app, "Edit White 001"));
    let line = store(&app).get_current_yarn_line();
    assert_eq!(line.skeins, "4");
    assert_eq!(line.colors.row_data(0).unwrap().amount.skeins, "2");

    // The same yarn again opens it instead of a second one, and the brand is suggested.
    go_back(&app);
    assert!(exists(&app, "Schachenmayr Catania, 4 skeins"));
    tap(&app, "Add yarn");
    type_into(&app, "Brand", "sch");
    tap(&app, "Use Schachenmayr");
    type_into(&app, "Yarn", "catania");
    tap(&app, "Add");
    assert_eq!(store(&app).get_screen(), Screen::YarnLine);
    assert_eq!(store(&app).get_dialog(), DialogKind::None, "it has colors");
    go_back(&app);

    // Leftovers without brand and name go to "Other yarn".
    add_yarn(&app, &[], &[("Color", "Leftover green")]);
    go_back(&app);
    assert!(exists(&app, "Other yarn, 1 skein"));
    assert_eq!(store(&app).get_yarn_skeins(), "5");
    assert_eq!(store(&app).get_yarn_grams(), "200");

    // Kept after a restart, and edited.
    let app = launch(dir.path());
    resize(&app, 412., 2000.);
    store(&app).invoke_set_language(Language::En);
    settle();
    menu(&app, "Yarn");
    tap(&app, "Schachenmayr Catania, 4 skeins");
    tap(&app, "Edit Black 112");
    assert_eq!(store(&app).get_dialog(), DialogKind::EditYarn);
    type_into(&app, "Skeins", "1.5");
    tap(&app, "Save");
    assert_eq!(store(&app).get_current_yarn_line().skeins, "3.5");
    project_menu(&app, "Edit yarn");
    type_into(&app, "Fiber", "Cotton");
    tap(&app, "Save");
    assert_eq!(store(&app).get_current_yarn_line().form.fiber, "Cotton");

    // Deleting asks first, right in the form.
    tap(&app, "Edit White 001");
    tap(&app, "Delete color");
    tap(&app, "Keep");
    tap(&app, "Delete color");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_current_yarn_line().colors.row_count(), 1);
    // The yarn has a page, so it deletes from the ⋮ menu; the form only edits.
    project_menu(&app, "Edit yarn");
    assert!(!exists(&app, "Delete yarn"), "the form only edits");
    go_back(&app);
    project_menu(&app, "Delete yarn");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_screen(), Screen::Stash);
    assert_eq!(store(&app).get_yarn_lines().row_count(), 1);

    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
}

#[test]
fn the_yarn_stash_can_be_searched_and_filtered() {
    let (app, _dir) = fresh();
    resize(&app, 412., 2000.);
    menu(&app, "Yarn");
    add_yarn(
        &app,
        &[
            ("Brand", "Schachenmayr"),
            ("Yarn", "Catania"),
            ("Fiber", "100% cotton"),
        ],
        &[("Color", "Black"), ("Color no.", "112")],
    );
    add_color(
        &app,
        &[
            ("Color", "White"),
            ("Color no.", "001"),
            ("Notes", "For skin"),
        ],
    );
    go_back(&app);
    add_yarn(&app, &[], &[("Color", "Leftover green")]);
    go_back(&app);
    add_yarn(
        &app,
        &[("Brand", "Drops"), ("Yarn", "Paris")],
        &[("Color", "Pink")],
    );
    go_back(&app);
    let titles = |app: &App| -> Vec<String> {
        store(app)
            .get_yarn_lines()
            .iter()
            .map(|l| {
                format!(
                    "{}: {}",
                    l.title,
                    l.colors
                        .iter()
                        .map(|y| y.color.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .collect()
    };
    tap(&app, "Drops");
    assert_eq!(titles(&app), ["Drops Paris: Pink"]);
    tap(&app, "All");
    tap(&app, "Search");
    type_into(&app, "Search", "112");
    assert_eq!(
        titles(&app),
        ["Schachenmayr Catania: Black 112"],
        "only the matching color"
    );
    type_into(&app, "Search", "skin");
    assert_eq!(
        titles(&app),
        ["Schachenmayr Catania: White 001"],
        "notes, too"
    );
    type_into(&app, "Search", "cotton");
    assert_eq!(titles(&app), ["Schachenmayr Catania: White 001, Black 112"]);
    // Back closes the search first.
    std::thread::sleep(Duration::from_millis(310));
    assert!(store(&app).invoke_back());
    assert_eq!(store(&app).get_yarn_query(), "");
    assert_eq!(store(&app).get_screen(), Screen::Stash);
    assert_eq!(store(&app).get_yarn_lines().row_count(), 3);
}

#[test]
fn crochet_hooks_get_their_us_size() {
    let (app, dir) = fresh();
    menu(&app, "Hooks");
    assert_eq!(store(&app).get_screen(), Screen::Hooks);
    tap(&app, "Add hook");
    // A comma works, too, and the form shows the US size while typing.
    type_into(&app, "Size in mm", "3,5");
    assert!(find(&app, AccessibleRole::Text, "US E-4").is_some());
    type_into(&app, "Brand", "Clover");
    type_into(&app, "Type", "Amour");
    tap(&app, "Add");
    // A short list leaves the tabs at their height (they used to take a share of the free space).
    let tab = find(&app, AccessibleRole::Tab, "Hooks").unwrap();
    assert!(tab.size().height < 80.0, "{:?}", tab.size());

    tap(&app, "Add hook");
    for size in ["0", "0,4", "31", "3,555", "-3"] {
        type_into(&app, "Size in mm", size);
        assert_eq!(
            field_error(&app, "Size in mm"),
            "From 0.5 to 30 mm",
            "{size}"
        );
        tap(&app, "Add");
        assert_eq!(store(&app).get_dialog(), DialogKind::AddHook, "not taken");
    }
    type_into(&app, "Size in mm", "3");
    assert!(find(&app, AccessibleRole::Text, "No US size").is_some());
    tap(&app, "Add");
    // Brand and type suggest those of the other hooks.
    tap(&app, "Add hook");
    type_into(&app, "Size in mm", "2");
    enter(&app);
    type_into(&app, "Brand", "cl");
    tap(&app, "Use Clover");
    tap(&app, "Use Amour");
    tap(&app, "Add");
    assert!(exists(&app, "2.00 mm, US 4 (steel), Clover Amour"));

    // The search finds hooks by size, brand or type.
    tap(&app, "Search");
    type_into(&app, "Search", "3,5");
    assert_eq!(store(&app).get_hooks().row_count(), 1);
    type_into(&app, "Search", "amour");
    assert_eq!(store(&app).get_hooks().row_count(), 2);
    // Nothing found: a hint, and the page keeps its height (the navigation bar stays at the bottom; on a phone,
    // wider windows get a rail).
    resize(&app, 412., 924.);
    type_into(&app, "Search", "xyz");
    assert_eq!(store(&app).get_hooks().row_count(), 0);
    assert!(find(&app, AccessibleRole::Text, "No matching hooks").is_some());
    let tab = find(&app, AccessibleRole::Tab, "Materials").unwrap();
    let height = app
        .window()
        .size()
        .to_logical(app.window().scale_factor())
        .height;
    assert!(tab.absolute_position().y > height / 2.0);
    tap(&app, "Close search");
    assert_eq!(store(&app).get_hooks().row_count(), 3);

    let labels: Vec<_> = store(&app)
        .get_hooks()
        .iter()
        .map(|h| h.form.size.to_string())
        .collect();
    assert_eq!(labels, ["2.00", "3.00", "3.50"], "from the smallest");
    assert!(exists(&app, "3.00 mm"));

    // Kept after a restart, in German with a comma, and edited from its card.
    let app = launch(dir.path());
    store(&app).invoke_set_language(Language::De);
    settle();
    store(&app).invoke_open_page(Screen::Hooks);
    settle();
    tap(&app, "3,50 mm, US E-4, Clover Amour");
    assert_eq!(store(&app).get_dialog(), DialogKind::EditHook);
    store(&app).invoke_set_language(Language::En);
    settle();
    type_into(&app, "Size in mm", "4");
    tap(&app, "Save");
    assert!(exists(&app, "4.00 mm, US G-6, Clover Amour"));

    // Deleting asks first, right in the form.
    tap(&app, "3.00 mm");
    tap(&app, "Delete hook");
    tap(&app, "Keep");
    assert_eq!(store(&app).get_hooks().row_count(), 3);
    tap(&app, "Delete hook");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_dialog(), DialogKind::None);
    assert_eq!(store(&app).get_hooks().row_count(), 2);

    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
}

#[test]
fn projects_take_yarn_from_the_stash_and_use_hooks() {
    let (app, dir) = fresh();
    resize(&app, 412., 2000.);
    menu(&app, "Yarn");
    add_yarn(
        &app,
        &[("Yarn", "Catania")],
        &[("Color", "Rosa"), ("Skeins", "3")],
    );
    go_back(&app);
    go_back(&app);
    menu(&app, "Hooks");
    tap(&app, "Add hook");
    type_into(&app, "Size in mm", "3.5");
    tap(&app, "Add");
    go_back(&app);

    create_project(&app, "Hat");
    tap(&app, "Add yarn or hook");
    assert_eq!(store(&app).get_dialog(), DialogKind::PickMaterial);
    tap(&app, "Catania · Rosa · 3 skeins free");
    // One skein is planned for the project; it stays in the stash until the project is finished.
    assert_eq!(store(&app).get_dialog(), DialogKind::None);
    let skeins = |app: &App| {
        let yarn = store(app).get_current_yarns().row_data(0).unwrap();
        (
            yarn.used.skeins.to_string(),
            yarn.yarn.free.skeins.to_string(),
        )
    };
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(skeins(&app), pair("1", "2"));
    tap(&app, "Take one more skein");
    tap(&app, "Take one more skein");
    assert_eq!(skeins(&app), pair("3", "0"));
    tap(&app, "Put one skein back");
    assert_eq!(skeins(&app), pair("2", "1"));
    // Typed in: half a skein goes back.
    tap(&app, "Change amount used");
    type_into(&app, "Skeins used", "1,5");
    tap(&app, "Save");
    assert_eq!(skeins(&app), pair("1.5", "1.5"));
    tap(&app, "Take one more skein");
    assert_eq!(skeins(&app), pair("2.5", "0.5"));
    assert_eq!(store(&app).get_yarn_skeins(), "3");

    tap(&app, "Add yarn or hook");
    tap(&app, "3.50 mm · US E-4");
    assert_eq!(store(&app).get_current_hooks().row_count(), 1);
    // Everything is in the project now.
    tap(&app, "Add yarn or hook");
    assert_eq!(store(&app).get_other_yarns().row_count(), 0);
    assert_eq!(store(&app).get_other_hooks().row_count(), 0);
    go_back(&app);

    // Kept after a restart; the stash shows what is planned, and where.
    let app = launch(dir.path());
    resize(&app, 412., 2000.);
    store(&app).invoke_set_language(Language::En);
    settle();
    menu(&app, "Yarn");
    tap(&app, "Catania, 3 skeins");
    let color = control(&app, "Edit Rosa").unwrap();
    assert_eq!(
        color.accessible_description().unwrap(),
        "2.5 skeins planned · Used in Hat"
    );
    go_back(&app);
    go_back(&app);
    tap(&app, "Hat");
    assert_eq!(skeins(&app), pair("2.5", "0.5"));

    // Finished: now the yarn is used up; opened again, it is only planned.
    set_status(&app, "Finished");
    assert_eq!(store(&app).get_yarn_skeins(), "0.5");
    set_status(&app, "In progress");
    assert_eq!(store(&app).get_yarn_skeins(), "3");

    // Taking things off frees the yarn.
    tap(&app, "Take hook off the project");
    assert_eq!(store(&app).get_current_hooks().row_count(), 0);
    tap(&app, "Put one skein back");
    tap(&app, "Put one skein back");
    assert_eq!(skeins(&app), pair("0.5", "2.5"));
    tap(&app, "Take off the project");
    assert_eq!(store(&app).get_current_yarns().row_count(), 0);
    assert_eq!(store(&app).get_yarn_skeins(), "3");
}

#[test]
fn yarn_is_counted_in_grams_and_used_up_yarn_is_tucked_away() {
    let (app, _dir) = fresh();
    resize(&app, 412., 2000.);
    menu(&app, "Settings");
    tap(&app, "Grams");
    assert!(store(&app).get_yarn_in_grams());
    go_back(&app);

    menu(&app, "Yarn");
    add_yarn(
        &app,
        &[("Yarn", "Paris"), ("Grams per skein", "50")],
        &[("Color", "Black"), ("Skeins", "2.4")],
    );
    go_back(&app);
    assert!(exists(&app, "Paris, 120 g"));
    go_back(&app);

    // Adding asks for the grams right away.
    create_project(&app, "Hat");
    tap(&app, "Add yarn or hook");
    tap(&app, "Paris · Black · 120 g free");
    assert_eq!(store(&app).get_dialog(), DialogKind::YarnGrams);
    type_into(&app, "Grams used", "80");
    tap(&app, "Save");
    let used = |app: &App| {
        store(app)
            .get_current_yarns()
            .row_data(0)
            .map(|y| y.used.grams)
    };
    assert_eq!(used(&app).as_deref(), Some("80"));
    assert_eq!(store(&app).get_yarn_grams(), "120", "only planned");
    // Weighed again: all of it.
    tap(&app, "Change amount used");
    type_into(&app, "Grams used", "500");
    tap(&app, "Save");
    assert_eq!(
        used(&app).as_deref(),
        Some("120"),
        "no more than the stash had"
    );
    // Finished: it is used up.
    set_status(&app, "Finished");
    assert_eq!(store(&app).get_yarn_grams(), "", "nothing left to weigh");
    go_back(&app);

    // Nothing left: the yarn moves into the collapsed "Used up" section.
    menu(&app, "Yarn");
    assert_eq!(store(&app).get_yarn_lines().row_count(), 0);
    assert_eq!(store(&app).get_used_up_lines().row_count(), 1);
    assert!(!exists(&app, "Paris, 0 g"));
    tap(&app, "Show used up yarns (1)");
    assert!(exists(&app, "Paris, 0 g"));
    tap(&app, "Hide used up yarns (1)");
    go_back(&app);

    // ✕ on the finished project puts it all back.
    tap(&app, "Show finished projects (1)");
    tap(&app, "Hat (Finished)");
    tap(&app, "Take off the project");
    assert_eq!(used(&app), None);
    assert_eq!(store(&app).get_yarn_grams(), "120");

    // Counting in skeins again: −/+ instead.
    store(&app).invoke_set_yarn_in_grams(false);
    settle();
    tap(&app, "Add yarn or hook");
    tap(&app, "Paris · Black · 2.4 skeins free");
    // One skein: the rest stays in the stash.
    assert_eq!(
        store(&app)
            .get_current_yarns()
            .row_data(0)
            .unwrap()
            .used
            .skeins,
        "1"
    );
    assert!(exists(&app, "Take one more skein"));
}

#[test]
fn yarn_in_ounces_and_yards() {
    let (app, _dir) = fresh();
    resize(&app, 412., 2000.);
    menu(&app, "Settings");
    tap(&app, "Grams");
    tap(&app, "oz & yd");
    assert!(store(&app).get_imperial());
    go_back(&app);

    // A US label: "7 oz / 198 g · 364 yds / 333 m".
    menu(&app, "Yarn");
    add_yarn(
        &app,
        &[
            ("Yarn", "Paris"),
            ("Ounces per skein", "7"),
            ("Yards per skein", "364"),
        ],
        &[("Color", "Black"), ("Skeins", "2")],
    );
    let line = store(&app).get_current_yarn_line();
    assert_eq!((line.weight.as_str(), line.length.as_str()), ("7", "364"));
    go_back(&app);
    assert!(exists(&app, "Paris, 14 oz"));
    assert_eq!(store(&app).get_yarn_grams(), "14");

    // Metric again: the same yarn in grams and meters, stored exactly as typed.
    store(&app).invoke_set_imperial(false);
    settle();
    let line = store(&app).get_yarn_lines().row_data(0).unwrap();
    assert_eq!((line.weight.as_str(), line.length.as_str()), ("198", "333"));
    assert_eq!(store(&app).get_yarn_grams(), "396");
    go_back(&app);

    // Ounces used, typed with a decimal.
    store(&app).invoke_set_imperial(true);
    settle();
    create_project(&app, "Hat");
    tap(&app, "Add yarn or hook");
    tap(&app, "Paris · Black · 14 oz free");
    type_into(&app, "Ounces used", "3.5");
    tap(&app, "Save");
    let used = store(&app).get_current_yarns().row_data(0).unwrap().used;
    assert_eq!((used.units, used.grams.as_str()), (99, "3.5"));
}

#[test]
fn the_navigation_bar_and_the_drawer() {
    let (app, _dir) = fresh();
    // A phone: the bar and the drawer (wide windows have the rail).
    resize(&app, 412., 924.);
    for (tab, screen) in [
        ("Patterns", Screen::Patterns),
        ("Materials", Screen::Stash),
        ("Hooks", Screen::Hooks),
        ("Yarn", Screen::Stash),
        ("Hooks", Screen::Hooks),
        ("Projects", Screen::List),
    ] {
        tap(&app, tab);
        assert_eq!(store(&app).get_screen(), screen);
        assert!(exists(&app, "Menu"), "no Back on a main area");
    }
    // Materials opens the tab used last; Back from it goes to the projects.
    tap(&app, "Materials");
    assert_eq!(store(&app).get_screen(), Screen::Hooks);
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);

    // The glossary is in the drawer: Back instead of ☰, no navigation bar, and Back opens the drawer again.
    tap(&app, "Menu");
    tap(&app, "Glossary");
    assert_eq!(store(&app).get_screen(), Screen::Abbreviations);
    assert!(!exists(&app, "Menu"));
    assert!(!exists(&app, "Projects"));
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
    assert!(store(&app).get_drawer_open());
    store(&app).set_drawer_open(false);
    settle();

    tap(&app, "Menu");
    tap(&app, "About Flausch");
    assert_eq!(store(&app).get_screen(), Screen::About);
    assert!(!exists(&app, "Projects"), "no navigation bar further in");
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
    assert!(store(&app).get_drawer_open());

    // From a sub-page, Back goes through the page to the drawer.
    resize(&app, 412., 2000.);
    tap(&app, "Settings");
    tap(&app, "Backup");
    assert_eq!(store(&app).get_screen(), Screen::Backup);
    go_back(&app);
    assert!(!store(&app).get_drawer_open());
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::List);
    assert!(store(&app).get_drawer_open());
    go_back(&app);
    assert!(!store(&app).get_drawer_open());
}

#[test]
fn patterns_are_kept_in_the_library_and_made_again() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    add_part(&app, "Head", "");
    tap(&app, "Head, row 0");
    tap(&app, "Next row");
    go_back(&app);

    // Made again: the same parts, counted from the start.
    project_menu(&app, "Make again");
    let again = store(&app).get_current();
    assert_eq!((again.name.as_str(), again.shared), ("Bunny", 1));
    assert_eq!((again.active.name.as_str(), again.active.row), ("Head", 0));
    rename_project(&app, "Bunny for Mia");

    // The pattern lists both, and starts a third.
    project_menu(&app, "Show pattern");
    assert_eq!(store(&app).get_screen(), Screen::Pattern);
    assert_eq!(store(&app).get_current_pattern().name, "Bunny");
    assert!(exists(&app, "Bunny for Mia (Planned)"));
    tap(&app, "Start project");
    assert_eq!(store(&app).get_screen(), Screen::Project);
    assert_eq!(store(&app).get_current().shared, 2);
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::Pattern);
    assert_eq!(store(&app).get_pattern_projects().row_count(), 3);

    // A pattern for later, from the library tab; it can go as long as no project is made from it.
    go_back(&app);
    go_back(&app);
    tap(&app, "Patterns");
    assert_eq!(store(&app).get_screen(), Screen::Patterns);
    tap(&app, "New pattern");
    type_into(&app, "Name", "Hat");
    tap(&app, "Add part");
    type_into(&app, "Part", "Crown");
    tap(&app, "Create");
    assert_eq!(store(&app).get_screen(), Screen::Pattern);
    let hat = store(&app).get_current_pattern();
    assert_eq!(
        (hat.name.as_str(), hat.part_count, hat.projects),
        ("Hat", 1, 0)
    );
    project_menu(&app, "Delete pattern");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_screen(), Screen::Patterns);
    assert_eq!(store(&app).get_patterns().row_count(), 1);
    // Sorted like the projects: ⋮, then Sort.
    tap(&app, "More options");
    tap(&app, "Sort");
    assert_eq!(store(&app).get_dialog(), DialogKind::Sort);
    tap(&app, "Name");
    assert_eq!(store(&app).get_pattern_sort(), flausch::PatternSort::Name);

    // The new project form takes a pattern from the library.
    tap(&app, "Projects");
    tap(&app, "New project");
    tap(&app, "From the library");
    assert!(store(&app).get_pattern_picker_open());
    // It searches like the library, with its own search over the projects' one.
    topmost(&app, AccessibleRole::Button, "Search").invoke_accessible_default_action();
    settle();
    assert!(!store(&app).get_search_open());
    type_into(&app, "Search", "scarf");
    assert_eq!(store(&app).get_patterns().row_count(), 0);
    type_into(&app, "Search", "bun");
    assert_eq!(store(&app).get_patterns().row_count(), 1);
    tap(&app, "Bunny");
    assert_eq!(store(&app).get_new_pattern().name, "Bunny");
    tap(&app, "Create");
    let current = store(&app).get_current();
    assert_eq!((current.name.as_str(), current.shared), ("Bunny", 3));
    assert_eq!(store(&app).get_parts().row_count(), 1);
}

/// Renames the open project through its ⋮ menu.
fn rename_project(app: &App, name: &str) {
    project_menu(app, "Rename project");
    type_into(app, "Name", name);
    tap(app, "Save");
}

#[test]
fn the_navigation_bar_marks_the_open_tab() {
    let (app, _dir) = fresh();
    let selected = |label| {
        find(&app, AccessibleRole::Tab, label)
            .unwrap()
            .accessible_item_selected()
    };
    assert_eq!(selected("Projects"), Some(true));
    assert_eq!(selected("Materials"), Some(false));
    tap(&app, "Materials");
    assert_eq!(store(&app).get_screen(), Screen::Stash);
    assert_eq!(selected("Materials"), Some(true));
    assert_eq!(selected("Projects"), Some(false));
    // Tabs below the top bar switch between the yarn stash and the hooks, without a ⋮ menu.
    assert!(!exists(&app, "More options"));
    assert_eq!(selected("Yarn"), Some(true));
    assert_eq!(selected("Hooks"), Some(false));
    tap(&app, "Hooks");
    assert_eq!(store(&app).get_screen(), Screen::Hooks);
    assert_eq!(selected("Materials"), Some(true));
    assert_eq!(selected("Hooks"), Some(true));
    assert_eq!(selected("Yarn"), Some(false));
    assert!(!exists(&app, "More options"));
    tap(&app, "Projects");
    assert_eq!(store(&app).get_screen(), Screen::List);
    assert_eq!(selected("Projects"), Some(true));
}

#[test]
fn overlays_slide_in_unless_animations_are_off() {
    let (app, _dir) = fresh();
    // The drawer of a phone.
    resize(&app, 412., 924.);
    let settings_x = |app: &App| control(app, "Settings").map(|e| e.absolute_position().x);
    // Off (Android's "Remove animations"): the drawer is in place at once.
    tap(&app, "Menu");
    let rest = settings_x(&app).unwrap();
    store(&app).set_drawer_open(false);
    settle();
    // On: it slides in from the left.
    app.global::<Theme>().set_motion(true);
    tap(&app, "Menu");
    assert!(settings_x(&app).is_none_or(|x| x < rest));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(600));
    assert_eq!(settings_x(&app), Some(rest));
}

#[test]
fn new_projects_start_as_planned() {
    let (app, _dir) = fresh();
    tap(&app, "New project");
    type_into(&app, "Name", "Blanket");
    tap(&app, "Create");
    go_back(&app);
    assert!(exists(&app, "Blanket (Planned)"));
}

/// Gives the first project `count` photos (`1-0.jpg` oldest), as the photo picker would leave them.
fn add_photos(dir: &Path, count: usize) {
    flausch::stop();
    let path = dir.join("projects.json");
    let mut library: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/photo.jpg");
    let photos: Vec<_> = (0..count)
        .map(|i| {
            let file = format!("1-{i}.jpg");
            std::fs::copy(&fixture, dir.join("photos").join(&file)).unwrap();
            serde_json::json!({ "file": file, "added": i + 1 })
        })
        .collect();
    library["projects"][0]["photos"] = photos.into();
    std::fs::write(&path, serde_json::to_vec(&library).unwrap()).unwrap();
}

#[test]
fn photos_open_full_screen_and_are_deleted_there() {
    let (app, dir) = fresh();
    create_project(&app, "Bunny");
    assert!(exists(&app, "Choose photo"));
    assert!(!exists(&app, "Take photo"), "the desktop has no camera");
    add_photos(dir.path(), 2);

    let app = launch(dir.path());
    store(&app).invoke_set_language(Language::En);
    resize(&app, 412., 2000.);
    settle();
    tap(&app, "Bunny");
    tap(&app, "Photo 1 of 2");
    assert_eq!(store(&app).get_screen(), Screen::Photo);
    tap(&app, "Next photo");
    assert_eq!(store(&app).get_photo().index, 1);

    tap(&app, "More options");
    tap(&app, "Delete photo");
    tap(&app, "Delete");
    assert_eq!(store(&app).get_photo().index, 0);
    assert!(
        !dir.path().join("photos/1-0.jpg").exists(),
        "the oldest was shown second"
    );
    assert!(dir.path().join("photos/1-1.jpg").exists());

    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::Project);
    assert!(exists(&app, "Photo 1 of 1"));
}

#[test]
fn many_photos_open_in_a_gallery() {
    let (app, dir) = fresh();
    create_project(&app, "Bunny");
    add_photos(dir.path(), 6);

    let app = launch(dir.path());
    store(&app).invoke_set_language(Language::En);
    settle();
    tap(&app, "Bunny");
    // The three newest and a tile for the rest.
    assert!(exists(&app, "Photo 3 of 6"));
    assert!(!exists(&app, "Photo 4 of 6"));

    tap(&app, "All 6 photos");
    assert_eq!(store(&app).get_screen(), Screen::Photos);
    tap(&app, "Photo 6 of 6");
    assert_eq!(store(&app).get_screen(), Screen::Photo);
    assert_eq!(store(&app).get_photo().index, 5);
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::Photos);
    go_back(&app);
    assert_eq!(store(&app).get_screen(), Screen::Project);
}

#[test]
fn continue_opens_the_counter_of_the_active_part() {
    let (app, _dir) = fresh();
    create_project(&app, "Bunny");
    assert!(!exists(&app, "Continue"), "nothing to continue yet");
    add_part(&app, "Head", "");
    tap(&app, "Continue: Head");
    assert_eq!(store(&app).get_screen(), Screen::Part);
    go_back(&app);
    set_status(&app, "Finished");
    assert!(!exists(&app, "Continue: Head"));
}
