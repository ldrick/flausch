//! Controller tests: the real `App` on Slint's testing backend (no window, no event loop) with a
//! temporary data directory. Each test runs on its own thread with its own controller.

use std::time::Duration;

use slint::{ComponentHandle, Model, SharedPixelBuffer};

use super::*;

const METRIC: Units = Units {
    imperial: false,
    decimal_comma: false,
};
const US: Units = Units {
    imperial: true,
    decimal_comma: false,
};

const PATTERN: &[u8] = include_bytes!("../tests/fixtures/pattern.pdf");

struct Harness {
    app: App,
    dir: tempfile::TempDir,
}

impl Harness {
    fn new() -> Self {
        i_slint_backend_testing::init_no_event_loop();
        let dir = tempfile::tempdir().unwrap();
        let app = App::new().unwrap();
        start(&app, dir.path().to_path_buf()).unwrap();
        // Grams and meters, whatever the locale of the machine.
        app.global::<Store>().invoke_set_imperial(false);
        Self { app, dir }
    }

    fn store(&self) -> Store<'_> {
        self.app.global::<Store>()
    }

    /// The library as it is on disk.
    fn saved(&self) -> Library {
        Storage::new(self.dir.path().to_path_buf())
            .unwrap()
            .load_library()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        stop();
    }
}

fn ctl<R>(f: impl FnOnce(&mut Controller) -> R) -> R {
    with(f).expect("the controller is running")
}

/// Presses Back after the window in which a second Back counts as a duplicate.
fn back() -> bool {
    ctl(|c| {
        c.last_back = None;
        c.back()
    })
}

fn form(name: &str, rows: &str) -> PartForm {
    PartForm {
        name: name.into(),
        rows: rows.into(),
        ..PartForm::default()
    }
}

fn named(name: &str) -> ProjectForm {
    ProjectForm {
        name: name.into(),
        status: ProjectStatus::Active,
        ..ProjectForm::default()
    }
}

/// Picks `bytes` as the PDF of the new project form, as the file picker would.
fn pick_new(nanos: u128, bytes: &[u8]) -> String {
    let file = Storage::new_pdf_file(0, nanos);
    ctl(|c| {
        std::fs::write(c.storage.pdf_path(&file), bytes).unwrap();
        c.new_pdf_picked(
            &file,
            PickResult::Picked {
                title: "pattern.pdf".into(),
            },
        );
    });
    file
}

/// Creates the project "Bunny" with the part "Head" (10 rows) and returns their ids.
fn project_with_part() -> (u64, u64) {
    ctl(|c| {
        c.create_project(&named("Bunny"));
        c.add_part(&form("Head", "10"));
        c.active_part().unwrap()
    })
}

/// The pattern project `id` is made from.
fn pattern_of(id: u64) -> u64 {
    ctl(|c| c.library.get(id).unwrap().pattern)
}

/// Imports `bytes` as the PDF of project `id`'s pattern, as the file picker would, and returns the file name.
fn import(id: u64, nanos: u128, bytes: &[u8]) -> String {
    let file = Storage::new_pdf_file(id, nanos);
    let pattern = pattern_of(id);
    ctl(|c| {
        std::fs::write(c.storage.pdf_path(&file), bytes).unwrap();
        c.pdf_picked(
            pattern,
            &file,
            PickResult::Picked {
                title: "pattern.pdf".into(),
            },
        );
    });
    file
}

fn pdf_path(file: &str) -> PathBuf {
    ctl(|c| c.storage.pdf_path(file))
}

fn rendered(serial: u64, page: u32, result: Result<(), &str>) -> pdf::Rendered {
    pdf::Rendered {
        serial,
        page,
        page_count: 2,
        width: 100,
        result: result
            .map(|()| SharedPixelBuffer::new(100, 141))
            .map_err(str::to_owned),
    }
}

#[test]
fn back_closes_a_dialog_before_leaving_the_screen() {
    let h = Harness::new();
    ctl(|c| c.create_project(&named("Bunny")));
    assert_eq!(h.store().get_screen(), Screen::Project);

    h.store().set_dialog(DialogKind::Edit);
    assert!(back());
    assert_eq!(h.store().get_dialog(), DialogKind::None);
    assert_eq!(h.store().get_screen(), Screen::Project);

    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::List);
    assert!(!back(), "an unhandled Back on the list closes the app");
}

#[test]
fn a_new_project_gets_status_notes_and_a_pattern_of_its_own() {
    let h = Harness::new();
    h.store().set_dialog(DialogKind::Create);
    // Only the new pattern form takes a PDF.
    let file = pick_new(1, PATTERN);
    assert!(!pdf_path(&file).exists());
    ctl(|c| {
        c.create_project(&ProjectForm {
            name: "Bunny".into(),
            status: ProjectStatus::Planned,
            notes: "4 mm hook".into(),
        });
    });
    assert_eq!(h.store().get_screen(), Screen::Project);
    let saved = h.saved();
    let project = saved.projects.first().unwrap();
    assert_eq!(project.status, model::Status::Planned);
    assert_eq!(project.notes, "4 mm hook");
    let pattern = saved.pattern(project.pattern).unwrap();
    assert_eq!(pattern.name, "Bunny");
    assert_eq!((pattern.parts.len(), pattern.pdf.is_none()), (0, true));
}

#[test]
fn a_new_pattern_gets_its_pdf_and_parts() {
    let h = Harness::new();
    h.store().set_dialog(DialogKind::CreatePattern);
    let first = pick_new(1, PATTERN);
    let file = pick_new(2, PATTERN);
    assert!(!pdf_path(&first).exists(), "a replaced pick is deleted");
    assert_eq!(h.store().get_new_pdf_title(), "pattern.pdf");
    ctl(|c| {
        c.add_new_part(form("Head", "10"));
        c.add_new_part(form("Ear", ""));
        c.add_new_part(form("Arm", "8"));
        c.remove_new_part(1);
    });
    assert_eq!(h.store().get_new_parts().row_count(), 2);

    ctl(|c| c.create_pattern("Bunny"));
    assert_eq!(h.store().get_screen(), Screen::Pattern);
    assert_eq!(h.store().get_new_pdf_title(), "");
    assert_eq!(h.store().get_new_parts().row_count(), 0);
    let saved = h.saved();
    let pattern = saved.patterns.first().unwrap();
    let parts: Vec<_> = pattern
        .parts
        .iter()
        .map(|p| (p.name.as_str(), p.row_goal))
        .collect();
    assert_eq!(parts, [("Head", Some(10)), ("Arm", Some(8))]);
    assert_eq!(pattern.pdf.as_ref().unwrap().file, file);
    assert!(pdf_path(&file).exists());
}

#[test]
fn closing_the_new_pattern_form_deletes_its_pdf() {
    let h = Harness::new();
    h.store().set_dialog(DialogKind::CreatePattern);
    let file = pick_new(1, PATTERN);
    ctl(|c| c.add_new_part(form("Head", "")));
    assert!(back());
    assert_eq!(h.store().get_new_parts().row_count(), 0);
    assert_eq!(h.store().get_dialog(), DialogKind::None);
    assert!(!pdf_path(&file).exists());
    assert_eq!(h.store().get_new_pdf_title(), "");

    let late = pick_new(2, PATTERN);
    assert!(
        !pdf_path(&late).exists(),
        "a pick after closing the form is dropped"
    );
    assert_eq!(h.saved().patterns.len(), 0);
}

#[test]
fn a_second_back_right_after_the_first_is_dropped() {
    let h = Harness::new();
    let (_, part) = project_with_part();
    ctl(|c| c.open_part(part));
    assert_eq!(h.store().get_screen(), Screen::Part);

    assert!(ctl(Controller::back));
    assert!(ctl(Controller::back));
    assert_eq!(h.store().get_screen(), Screen::Project);
}

#[test]
fn a_part_opens_the_pattern_if_the_project_has_one() {
    let h = Harness::new();
    let (id, head) = project_with_part();
    ctl(|c| c.open_part(head));
    assert_eq!(h.store().get_screen(), Screen::Part, "no PDF: the counter");
    assert!(back());

    import(id, 1, PATTERN);
    ctl(|c| c.add_part(&form("Leg", "")));
    ctl(|c| c.open_part(head));
    assert_eq!(h.store().get_screen(), Screen::Pdf);
    assert_eq!(h.store().get_part().name, "Head", "the PDF view counts it");
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::Project);
}

#[test]
fn the_abbreviations_open_from_the_pattern_and_go_back_to_it() {
    let h = Harness::new();
    let (id, head) = project_with_part();
    import(id, 1, PATTERN);
    ctl(|c| c.open_part(head));
    assert_eq!(h.store().get_screen(), Screen::Pdf);

    // The top bar menu: Back closes it first, then its entry opens the table.
    let tap = |label: &str| {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1));
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&h.app, label)
            .next()
            .unwrap_or_else(|| panic!("no {label:?}"))
            .invoke_accessible_default_action();
    };
    tap("More options");
    assert!(h.store().get_menu_open());
    assert!(back());
    assert!(!h.store().get_menu_open());
    assert_eq!(h.store().get_screen(), Screen::Pdf);
    tap("More options");

    h.store().set_abbreviation_query("old".into());
    tap("Glossary");
    assert!(!h.store().get_menu_open());
    assert_eq!(h.store().get_screen(), Screen::Abbreviations);
    assert_eq!(
        h.store().get_abbreviation_query(),
        "",
        "a new search each time"
    );
    assert!(
        !h.store().get_top_level(),
        "Back, no menu button or navigation bar"
    );
    let all = h.store().get_abbreviations().row_count();
    assert_eq!(all, abbreviations::TERMS.len());

    h.store().set_abbreviation_query("sc".into());
    ctl(Controller::search_abbreviations);
    let first = h.store().get_abbreviations().row_data(0).unwrap();
    assert_eq!((first.de.as_str(), first.uk.as_str()), ("fM, fe M", "dc"));
    assert!(first.uk_differs);
    assert!(h.store().get_abbreviations().row_count() < all);

    // Back clears the search first, then returns to the pattern.
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::Abbreviations);
    assert_eq!(h.store().get_abbreviations().row_count(), all);
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::Pdf);
    assert_eq!(h.store().get_part().name, "Head");
}

#[test]
fn editing_or_deleting_a_part_keeps_the_active_one() {
    let h = Harness::new();
    let (_, head) = project_with_part();
    ctl(|c| c.add_part(&form("Leg", "")));
    let leg = ctl(|c| c.active_part().unwrap().1);

    ctl(|c| c.edit_part(head, &form("Big head", "12")));
    let parts = h.store().get_parts();
    assert_eq!(
        (
            parts.row_data(0).unwrap().name.as_str(),
            parts.row_data(0).unwrap().goal
        ),
        ("Big head", 12)
    );
    assert_eq!(h.store().get_part().name, "Leg");

    ctl(|c| c.delete_part(head));
    assert_eq!(h.store().get_parts().row_count(), 1);
    assert_eq!(ctl(|c| c.active_part()).map(|(_, p)| p), Some(leg));
}

#[test]
fn back_collapses_the_counter_and_ends_the_search() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    import(id, 1, PATTERN);
    ctl(Controller::open_pdf);
    h.store().set_counter_expanded(true);

    assert!(back());
    assert!(!h.store().get_counter_expanded());
    assert_eq!(h.store().get_screen(), Screen::Pdf);
    assert!(back());
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::List);

    h.store().set_query("xyz".into());
    ctl(|c| c.refresh());
    assert_eq!(h.store().get_projects().row_count(), 0);
    assert!(back());
    assert_eq!(h.store().get_query(), "");
    assert_eq!(h.store().get_projects().row_count(), 1);
}

#[test]
fn folders_on_the_list() {
    let h = Harness::new();
    ctl(|c| c.create_project(&named("Scarf")));
    ctl(|c| c.create_folder("Toys"));
    let toys = h.store().get_folder().id as u64;
    assert_ne!(toys, 0);
    assert_eq!(h.store().get_projects().row_count(), 0);
    assert!(!h.store().get_show_folders());

    ctl(|c| c.create_project(&named("Bunny")));
    let bunny = h.store().get_current().id as u64;
    assert_eq!(h.saved().get(bunny).unwrap().folder, Some(toys));
    assert_eq!(h.store().get_current().folder.name, "Toys");
    assert!(back());
    assert_eq!(h.store().get_projects().row_data(0).unwrap().name, "Bunny");

    // Back closes the folder, then the app.
    assert!(back());
    assert!(h.store().get_show_folders());
    assert_eq!(h.store().get_folders().row_data(0).unwrap().count, 1);
    let names: Vec<_> = h.store().get_projects().iter().map(|p| p.name).collect();
    assert_eq!(names, ["Scarf"]);
    assert!(!back());

    // The search covers every folder, but the folder stays open.
    ctl(|c| c.open_folder(toys));
    h.store().set_query("scarf".into());
    ctl(|c| c.refresh());
    assert_eq!(h.store().get_projects().row_data(0).unwrap().name, "Scarf");
    assert!(back());
    assert_eq!(h.store().get_folder().id as u64, toys);

    // The incoming PDF can go to projects in any folder.
    let (pdf, name) = Storage::incoming_paths(h.dir.path());
    std::fs::write(pdf, PATTERN).unwrap();
    std::fs::write(name, "cat.pdf").unwrap();
    ctl(Controller::check_incoming);
    assert_eq!(h.store().get_incoming_projects().row_count(), 2);
    ctl(Controller::discard_incoming);

    ctl(Controller::delete_folder);
    assert_eq!(h.store().get_notice(), Notice::FolderDeleted);
    assert_eq!(h.store().get_folder().id, 0);
    assert_eq!(h.store().get_projects().row_count(), 2);
    assert_eq!(h.saved().get(bunny).unwrap().folder, None);
    assert_eq!(h.saved().folders, []);
}

#[test]
fn moving_a_project_to_a_folder() {
    let h = Harness::new();
    ctl(|c| c.create_folder("Gifts"));
    let gifts = h.store().get_folder().id;
    ctl(|c| c.open_folder(0));
    ctl(|c| c.create_project(&named("Hat")));
    let hat = h.store().get_current().id as u64;

    ctl(|c| c.move_to_folder(hat, gifts as u64));
    assert_eq!(h.store().get_current().folder.id, gifts);
    assert_eq!(h.saved().get(hat).unwrap().folder, Some(gifts as u64));
    assert_eq!(h.store().get_projects().row_count(), 0);
    ctl(|c| c.move_to_folder(hat, 999));
    assert_eq!(h.store().get_current().folder.id, gifts, "no such folder");
    ctl(|c| c.move_to_folder(hat, 0));
    assert_eq!(h.saved().get(hat).unwrap().folder, None);

    ctl(|c| c.open_folder(gifts as u64));
    ctl(|c| c.rename_folder("  "));
    ctl(|c| c.rename_folder("Presents"));
    assert_eq!(h.store().get_folder().name, "Presents");
    assert_eq!(h.saved().folders[0].name, "Presents");
}

#[test]
fn rows_are_saved_right_away() {
    let h = Harness::new();
    let (id, part) = project_with_part();
    ctl(|c| {
        c.count(Library::increment);
        c.count(Library::increment);
        c.count(Library::increment);
        c.count(Library::decrement);
    });

    assert_eq!(h.store().get_part().row, 2);
    assert_eq!(h.store().get_part().goal, 10);
    let saved = h.saved();
    let saved = &saved.get(id).unwrap().parts;
    assert_eq!(
        (saved[0].id, saved[0].row, saved[0].row_goal),
        (part, 2, Some(10))
    );
}

#[test]
fn only_valid_pdfs_are_imported() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    let first = import(id, 1, PATTERN);
    assert!(h.store().get_current().has_pdf);
    assert_eq!(h.saved().get(id).unwrap().pdf.as_ref().unwrap().file, first);

    let broken = import(id, 2, b"not a pdf");
    assert_eq!(h.store().get_notice(), Notice::PdfInvalid);
    assert!(!pdf_path(&broken).exists());
    assert_eq!(h.saved().get(id).unwrap().pdf.as_ref().unwrap().file, first);

    let cancelled = Storage::new_pdf_file(id, 3);
    std::fs::write(pdf_path(&cancelled), PATTERN).unwrap();
    let pattern = pattern_of(id);
    ctl(|c| c.pdf_picked(pattern, &cancelled, PickResult::Cancelled));
    assert!(!pdf_path(&cancelled).exists());

    let second = import(id, 4, PATTERN);
    assert!(!pdf_path(&first).exists(), "a replaced pattern is deleted");
    assert_eq!(
        h.saved().get(id).unwrap().pdf.as_ref().unwrap().file,
        second
    );
}

#[test]
fn the_project_screen_shows_the_cover_of_the_pattern() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    let file = import(id, 1, PATTERN);
    // A cover as the worker writes it after the import (`pdf::Covers`).
    let cover = ctl(|c| c.storage.cover_path(&file));
    std::fs::create_dir_all(cover.parent().unwrap()).unwrap();
    let mut encoder = png::Encoder::new(std::fs::File::create(&cover).unwrap(), 2, 3);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[255; 2 * 3 * 4])
        .unwrap();
    ctl(|c| c.refresh());
    let current = h.store().get_current();
    assert!(current.has_cover);
    assert_eq!(
        (current.cover.size().width, current.cover.size().height),
        (2, 3)
    );
}

#[test]
fn the_pdf_view_is_saved_after_a_pause() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    import(id, 1, PATTERN);
    ctl(|c| {
        c.open_pdf();
        c.pdf_view_changed(1, 2.0, 0.0, 0.5, 400.0);
    });
    assert_eq!(h.store().get_pdf().page, 1);
    assert_eq!(h.saved().get(id).unwrap().pdf.as_ref().unwrap().page, 0);

    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
    let saved = h.saved();
    let pdf = saved.get(id).unwrap().pdf.as_ref().unwrap();
    assert_eq!((pdf.page, pdf.zoom, pdf.scroll_y), (1, 2.0, 0.5));
}

#[test]
fn each_part_keeps_its_place_in_the_pdf() {
    let h = Harness::new();
    let (id, head) = project_with_part();
    import(id, 1, PATTERN);
    ctl(|c| {
        c.open_pdf();
        c.pdf_view_changed(1, 2.0, 0.25, 0.5, 400.0);
        c.pdf_line_shown(true, 0.3);
        c.add_part(&form("Leg", ""));
    });
    let leg = ctl(|c| c.active_part().unwrap().1);
    let pdf = ctl(|c| c.current_pdf().cloned().unwrap());
    assert_eq!(
        (pdf.page, pdf.zoom),
        (1, 2.0),
        "a new part starts where the PDF is"
    );

    ctl(|c| {
        c.select_part(leg);
        c.pdf_view_changed(0, 1.0, 0.0, 0.0, 400.0);
        c.pdf_line_moved(0.8);
        c.select_part(head);
    });
    let view = h.store().get_pdf();
    assert_eq!((view.page, view.zoom, view.jump), (1, 2.0, 1));
    assert_eq!((view.scroll_x, view.scroll_y), (0.25, 0.5));
    assert!(view.loading, "the page of the head is rendered");
    assert!((view.line - 0.3).abs() < 1e-6);

    ctl(|c| c.select_part(leg));
    let view = h.store().get_pdf();
    assert_eq!((view.page, view.zoom, view.jump), (0, 1.0, 2));
    assert!((view.line - 0.8).abs() < 1e-6);

    // Opening the PDF from a part goes to its place; the places are saved.
    ctl(|c| c.open_part(head));
    let view = h.store().get_pdf();
    assert_eq!((view.page, view.zoom), (1, 2.0));
    let saved = h.saved();
    let project = saved.get(id).unwrap();
    assert_eq!(project.part(leg).unwrap().place.as_ref().unwrap().page, 0);
}

#[test]
fn the_reading_line_follows_the_page() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    import(id, 1, PATTERN);
    ctl(|c| {
        c.open_pdf();
        c.pdf_line_shown(true, 0.3);
    });
    let view = h.store().get_pdf();
    assert!(view.line_visible && view.line_saved);
    assert!((view.line - 0.3).abs() < 1e-6);

    ctl(|c| {
        c.pdf_line_moved(0.6);
        c.pdf_view_changed(1, 1.0, 0.0, 0.0, 400.0);
    });
    let view = h.store().get_pdf();
    assert!(
        view.line_visible && !view.line_saved,
        "page 2 has no line yet"
    );

    ctl(|c| c.pdf_view_changed(0, 1.0, 0.0, 0.0, 400.0));
    assert!((h.store().get_pdf().line - 0.6).abs() < 1e-6);
}

#[test]
fn only_the_newest_render_is_shown() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    import(id, 1, PATTERN);
    ctl(|c| {
        c.open_pdf();
        c.pdf_view_changed(0, 1.0, 0.0, 0.0, 400.0);
    });
    let serial = ctl(|c| c.pdf.serial);

    ctl(|c| c.pdf_rendered(rendered(serial - 1, 0, Ok(()))));
    assert!(h.store().get_pdf().loading, "an outdated render is dropped");

    ctl(|c| c.pdf_rendered(rendered(serial, 0, Ok(()))));
    let view = h.store().get_pdf();
    assert!(!view.loading);
    assert_eq!((view.page_count, view.serial), (2, 1));
    assert!((view.aspect - 1.41).abs() < 1e-6);
}

#[test]
fn swiping_turns_the_page() {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton, WindowEvent};

    let h = Harness::new();
    let (id, _) = project_with_part();
    import(id, 1, PATTERN);
    h.app.window().set_size(slint::LogicalSize::new(412., 924.));
    ctl(Controller::open_pdf);
    let serial = ctl(|c| c.pdf.serial);
    ctl(|c| c.pdf_rendered(rendered(serial, 0, Ok(()))));

    let drag = |from: (f32, f32), to: (f32, f32)| {
        let window = h.app.window();
        let at = |(x, y): (f32, f32)| LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed {
            position: at(from),
            button,
        });
        for step in 1..=10 {
            let t = step as f32 / 10.;
            let position = at((from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t));
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
            window.dispatch_event(WindowEvent::PointerMoved { position });
        }
        window.dispatch_event(WindowEvent::PointerReleased {
            position: at(to),
            button,
        });
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(500));
    };
    let page = || h.store().get_pdf().page;

    drag((300., 400.), (100., 410.));
    assert_eq!(page(), 1, "swipe left: next page");
    let image = || {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&h.app, "Page 2 of 2")
            .next()
            .unwrap()
    };
    assert!(
        image().absolute_position().x < -300.,
        "the old page slid out"
    );
    let serial = ctl(|c| c.pdf.serial);
    ctl(|c| c.pdf_rendered(rendered(serial, 1, Ok(()))));
    // The first tick runs the change handler that starts the animation.
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(500));
    assert!(
        image().absolute_position().x.abs() < 1.,
        "the new page slid in"
    );
    drag((300., 400.), (100., 410.));
    assert_eq!(page(), 1, "there is no third page");
    drag((300., 400.), (280., 600.));
    assert_eq!(page(), 1, "a vertical drag keeps the page");
    drag((100., 400.), (300., 390.));
    assert_eq!(page(), 0, "swipe right: previous page");

    let mut view = h.store().get_pdf();
    view.zoom = 2.0;
    h.store().set_pdf(view);
    drag((300., 400.), (100., 410.));
    assert_eq!(page(), 0, "zoomed in, a drag moves the view instead");
}

#[test]
fn double_tapping_zooms_in_and_out() {
    use slint::LogicalPosition;
    use slint::platform::{PointerEventButton, WindowEvent};

    let h = Harness::new();
    let (id, _) = project_with_part();
    import(id, 1, PATTERN);
    h.app.window().set_size(slint::LogicalSize::new(412., 924.));
    ctl(Controller::open_pdf);
    let serial = ctl(|c| c.pdf.serial);
    ctl(|c| c.pdf_rendered(rendered(serial, 0, Ok(()))));

    let double_tap = || {
        let window = h.app.window();
        let position = LogicalPosition::new(200., 300.);
        let button = PointerEventButton::Left;
        for _ in 0..2 {
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(40));
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(60));
        }
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(500));
    };
    let zoom = || ctl(|c| c.library.get(id).unwrap().pdf.as_ref().unwrap().zoom);

    double_tap();
    assert!(zoom() > 2.0, "zoomed in: {}", zoom());
    double_tap();
    assert!((zoom() - 1.0).abs() < 0.01, "zoomed out: {}", zoom());
}

#[test]
fn a_page_that_no_longer_exists_shows_the_last_one() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    import(id, 1, PATTERN);
    ctl(|c| {
        c.open_pdf();
        c.pdf_view_changed(5, 1.0, 0.0, 0.0, 400.0);
    });
    let serial = ctl(|c| c.pdf.serial);
    ctl(|c| c.pdf_rendered(rendered(serial, 5, Err("out of range"))));
    assert_eq!(h.store().get_pdf().page, 1);
    assert_eq!(h.store().get_notice(), Notice::None);

    let serial = ctl(|c| c.pdf.serial);
    ctl(|c| c.pdf_rendered(rendered(serial, 1, Err("broken page"))));
    assert_eq!(h.store().get_notice(), Notice::PdfRenderFailed);
}

#[test]
fn continue_opens_the_pattern_and_back_returns_to_the_list() {
    let h = Harness::new();
    let (with_pdf, _) = project_with_part();
    import(with_pdf, 1, PATTERN);
    let without_pdf = ctl(|c| {
        c.create_project(&named("Scarf"));
        c.current.unwrap()
    });

    ctl(|c| c.continue_project(with_pdf));
    assert_eq!(h.store().get_screen(), Screen::Pdf);
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::List);

    ctl(|c| c.continue_project(without_pdf));
    assert_eq!(h.store().get_screen(), Screen::Project);
}

#[test]
fn deleting_a_project_keeps_its_pattern() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    let file = import(id, 1, PATTERN);
    let pattern = pattern_of(id);
    ctl(Controller::delete_project);

    assert!(pdf_path(&file).exists());
    assert_eq!(h.store().get_screen(), Screen::List);
    assert!(!h.store().get_has_projects());
    assert_eq!(h.saved().projects.len(), 0);
    assert_eq!(h.saved().patterns.len(), 1);

    // The pattern goes with its PDF once no project is made from it.
    ctl(|c| c.open_pattern(pattern));
    ctl(Controller::delete_pattern);
    assert!(!pdf_path(&file).exists());
    assert_eq!(h.saved().patterns, []);
}

#[test]
fn restoring_a_backup_replaces_projects_and_settings() {
    let h = Harness::new();
    ctl(|c| c.create_project(&named("Old")));
    let mut library = Library::default();
    library.create("From the backup", 1);
    let settings = Settings {
        language: model::Language::De,
        ..Settings::default()
    };
    let path = h.dir.path().join("backup.zip");
    ctl(|c| c.storage.export(&library, &settings, &path)).unwrap();

    ctl(|c| c.backup_picked(Some(Storage::read_backup(&path))));
    assert_eq!(h.store().get_dialog(), DialogKind::RestoreBackup);
    assert_eq!(h.store().get_backup_projects(), 1);

    ctl(|c| {
        let restored = c.storage.restore(&path);
        c.backup_restored(restored);
    });
    let names: Vec<_> = h.store().get_projects().iter().map(|p| p.name).collect();
    assert_eq!(names, ["From the backup"]);
    assert_eq!(h.store().get_language(), Language::De);
    assert_eq!(h.store().get_notice(), Notice::BackupRestored);
    assert_eq!(h.store().get_screen(), Screen::List);
    assert_eq!(h.saved().projects[0].name, "From the backup");
}

#[test]
fn unreadable_backups_are_reported() {
    let h = Harness::new();
    for (error, notice) in [
        (BackupError::TooNew, Notice::BackupTooNew),
        (BackupError::Invalid, Notice::BackupInvalid),
    ] {
        ctl(|c| c.backup_picked(Some(Err(error))));
        assert_eq!(h.store().get_notice(), notice);
        assert_eq!(h.store().get_dialog(), DialogKind::None);
        assert!(!h.store().get_backup_busy());
    }
}

/// Puts a PDF where another app hands it over, as `platform::receive_document` does.
fn hand_over(h: &Harness, bytes: &[u8], title: &str) {
    let (pdf, name) = Storage::incoming_paths(h.dir.path());
    std::fs::write(pdf, bytes).unwrap();
    std::fs::write(name, title).unwrap();
    ctl(Controller::check_incoming);
}

#[test]
fn a_part_made_four_times() {
    let h = Harness::new();
    ctl(|c| {
        c.create_project(&named("Bunny"));
        c.add_part(&PartForm {
            quantity: "4".into(),
            ..form("Leg", "2")
        });
        c.open_part(c.active_part().unwrap().1);
    });
    let part = || h.store().get_part();
    assert_eq!(
        (part().title.as_str(), part().can_next_piece),
        ("Leg 1/4", false)
    );
    ctl(|c| {
        c.count(Library::increment);
        c.count(Library::increment);
    });
    assert!(part().can_next_piece);
    ctl(|c| c.count(Library::next_piece));
    assert_eq!(
        (part().title.as_str(), part().row, part().piece),
        ("Leg 2/4", 0, 2)
    );
    assert_eq!(
        (
            h.store().get_current().rows_done,
            h.store().get_current().rows_total
        ),
        (2, 8)
    );
    assert_eq!(h.saved().projects[0].parts[0].pieces_done, 1);
}

#[test]
fn status_and_notes_are_saved() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    ctl(|c| {
        c.set_status(model::Status::Paused);
        c.set_notes("  4 mm hook\n");
    });
    assert_eq!(h.store().get_current().status, ProjectStatus::Paused);
    assert_eq!(h.store().get_current().notes, "4 mm hook");

    let saved = h.saved();
    let project = saved.get(id).unwrap();
    assert_eq!(project.status, model::Status::Paused);
    assert_eq!(project.notes, "4 mm hook");
}

#[test]
fn volume_keys_count_only_on_the_counter_screens() {
    let h = Harness::new();
    let (_, part) = project_with_part();
    ctl(|c| c.update_settings(|s| s.volume_keys = true));
    ctl(|c| c.volume_key(true));
    assert_eq!(
        h.store().get_current().active.row,
        0,
        "the project screen ignores them"
    );

    ctl(|c| c.open_part(part));
    ctl(|c| c.volume_key(true));
    ctl(|c| c.volume_key(true));
    ctl(|c| c.volume_key(false));
    assert_eq!(h.store().get_part().row, 1);

    h.store().set_dialog(DialogKind::Reset);
    ctl(|c| c.volume_key(true));
    assert_eq!(h.store().get_part().row, 1, "not while a dialog is open");
    h.store().set_dialog(DialogKind::None);

    ctl(|c| c.update_settings(|s| s.volume_keys = false));
    ctl(|c| c.volume_key(true));
    assert_eq!(h.store().get_part().row, 1);
}

#[test]
fn a_handed_over_pdf_becomes_a_new_project() {
    let h = Harness::new();
    hand_over(&h, PATTERN, "Amigurumi Cat.pdf");
    assert_eq!(h.store().get_dialog(), DialogKind::IncomingPdf);
    assert_eq!(h.store().get_incoming_title(), "Amigurumi Cat.pdf");

    ctl(Controller::incoming_to_new_project);
    assert_eq!(h.store().get_dialog(), DialogKind::None);
    assert_eq!(h.store().get_screen(), Screen::Project);
    assert_eq!(h.store().get_current().name, "Amigurumi Cat");
    let saved = h.saved();
    let pdf = saved.projects[0].pdf.as_ref().unwrap();
    assert_eq!(pdf.title, "Amigurumi Cat.pdf");
    assert_eq!(std::fs::read(pdf_path(&pdf.file)).unwrap(), PATTERN);
    assert!(ctl(|c| c.storage.incoming()).is_none());
}

#[test]
fn a_handed_over_pdf_replaces_the_pattern_of_a_project() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    let old = import(id, 1, PATTERN);
    assert!(back());
    hand_over(&h, PATTERN, "new.pdf");

    ctl(|c| c.incoming_to_project(id));
    let saved = h.saved();
    let pdf = saved.get(id).unwrap().pdf.as_ref().unwrap();
    assert_eq!(pdf.title, "new.pdf");
    assert_ne!(pdf.file, old);
    assert!(!pdf_path(&old).exists());
    assert_eq!(h.store().get_current().name, "Bunny");
}

#[test]
fn a_handed_over_pdf_can_be_discarded() {
    let h = Harness::new();
    hand_over(&h, PATTERN, "pattern.pdf");
    assert!(back());
    assert_eq!(h.store().get_dialog(), DialogKind::None);
    assert!(ctl(|c| c.storage.incoming()).is_none());
    assert_eq!(h.saved().projects.len(), 0);

    hand_over(&h, b"not a pdf", "broken.pdf");
    assert_eq!(h.store().get_dialog(), DialogKind::None);
    assert_eq!(h.store().get_notice(), Notice::PdfInvalid);
    assert!(ctl(|c| c.storage.incoming()).is_none());
}

#[test]
fn fdroid_version_code_matches_version() {
    let manifest = include_str!("../Cargo.toml");
    let code: u32 = manifest
        .lines()
        .find_map(|line| line.strip_prefix("version_code = "))
        .expect("version_code in [package.metadata.fdroid]")
        .parse()
        .unwrap();
    assert_eq!(
        code,
        changes::current(),
        "update version_code in Cargo.toml"
    );
}

#[test]
fn android_sdk_versions_match() {
    let sdk = include_str!("../android/sdk.env");
    let get = |key: &str| {
        sdk.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or_else(|| panic!("{key} in android/sdk.env"))
    };
    let platform = get("ANDROID_PLATFORM");
    let build_tools = get("ANDROID_BUILD_TOOLS_VERSION");
    let ndk = get("ANDROID_NDK_VERSION");
    let manifest = include_str!("../Cargo.toml");
    let target_sdk = manifest
        .lines()
        .find_map(|line| line.strip_prefix("target_sdk_version = "))
        .expect("target_sdk_version in Cargo.toml");
    assert_eq!(
        platform
            .strip_prefix("android-")
            .map(|p| p.split('.').next()),
        Some(Some(target_sdk)),
        "target_sdk_version in Cargo.toml must match ANDROID_PLATFORM"
    );
    let recipe = include_str!("../fdroid/io.github.ldrick.flausch.yml");
    let mut expected = vec![
        format!("\"platforms;{platform}\" \"build-tools;{build_tools}\""),
        format!("ANDROID_PLATFORM={platform} ANDROID_BUILD_TOOLS_VERSION={build_tools}"),
        format!("ndk: {ndk}"),
    ];
    // cargo-apk only finds platforms/android-<targetSdk> (android/link-platform.sh).
    if platform != format!("android-{target_sdk}") {
        expected.push(format!(
            "ln -sfn {platform} $$SDK$$/platforms/android-{target_sdk}"
        ));
    }
    for expected in expected {
        assert!(
            recipe.contains(&expected),
            "the F-Droid recipe needs {expected} (android/sdk.env)"
        );
    }
}

#[test]
fn dev_app_matches_android_metadata() {
    // android/dev only differs in the package, label and resources; everything else must stay in sync.
    let metadata = |manifest: &str| -> Vec<String> {
        let start = manifest.find("[package.metadata.android]").unwrap();
        manifest[start..]
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .filter(|line| {
                !["package =", "label =", "resources ="]
                    .iter()
                    .any(|key| line.starts_with(key))
            })
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        metadata(include_str!("../android/dev/Cargo.toml")),
        metadata(include_str!("../Cargo.toml")),
        "update [package.metadata.android] in android/dev/Cargo.toml"
    );
}

#[test]
fn hook_sizes_are_parsed_and_formatted() {
    assert_eq!(parse_hook_size("3.5"), Some(350));
    assert_eq!(parse_hook_size(" 3,5 mm "), Some(350));
    assert_eq!(parse_hook_size("2.25"), Some(225));
    assert_eq!(parse_hook_size("12"), Some(1200));
    assert_eq!(parse_hook_size("-1"), None);
    assert_eq!(parse_hook_size("E-4"), None);
    assert_eq!(parse_hook_size("inf"), None);

    assert_eq!(format_hook_size(350, false), "3.50");
    assert_eq!(format_hook_size(350, true), "3,50");
    assert_eq!(format_hook_size(225, true), "2,25");
    assert_eq!(format_hook_size(1205, false), "12.05");
    assert_eq!(format_hook_size(400, true), "4,00");
}

#[test]
fn skeins_have_one_decimal() {
    // Tenths of a skein, without a weight.
    assert_eq!(format_skeins(24, 10, false), "2.4");
    assert_eq!(format_skeins(24, 10, true), "2,4");
    assert_eq!(format_skeins(30, 10, true), "3");
    // Grams of 50 g skeins: 83 g are 1.66 skeins, a little is at least 0.1.
    assert_eq!(format_skeins(83, 50, false), "1.7");
    assert_eq!(format_skeins(2, 50, false), "0.1");
    assert_eq!(format_skeins(0, 50, false), "0");

    assert_eq!(parse_decimal(" 1,5 "), Some(1.5));
    assert_eq!(parse_decimal("2"), Some(2.0));
    assert_eq!(parse_decimal("-1"), None);
    assert_eq!(parse_decimal("x"), None);
}

#[test]
fn number_fields_keep_to_the_limits() {
    for (kind, ok, not) in [
        (
            NumberKind::Rows,
            &["1", " 999 "][..],
            &["0", "1000", "-1", "1.5", "x"][..],
        ),
        (NumberKind::Pieces, &["4"], &["1000"]),
        (NumberKind::Weight, &["1000"], &["1001"]),
        (NumberKind::Length, &["5000"], &["5001"]),
        (
            NumberKind::Skeins,
            &["0", "2,5", "99"],
            &["99.5", "2.55", "-1"],
        ),
        (
            NumberKind::HookSize,
            &["0,5", "3.25", "30 mm"],
            &["0.4", "30.5", "3.555"],
        ),
    ] {
        for text in ok {
            assert!(valid_number(METRIC, kind, text), "{kind:?} {text}");
        }
        for text in not {
            assert!(!valid_number(METRIC, kind, text), "{kind:?} {text}");
        }
    }
    assert!(yarn_amount(METRIC, "4950", 50, true).is_some());
    assert!(yarn_amount(METRIC, "4951", 50, true).is_none());
    assert!(
        yarn_amount(METRIC, "12.5", 50, true).is_none(),
        "whole grams"
    );

    // In ounces and yards: 1000 g are 35.3 oz, 5000 m 5468 yd, 99 skeins of 50 g 174.6 oz.
    for (kind, ok, not) in [
        (
            NumberKind::Weight,
            &["0.1", "35,3"][..],
            &["0", "35.4", "1.25"][..],
        ),
        (NumberKind::Length, &["5468"], &["5469", "10.5"]),
    ] {
        for text in ok {
            assert!(valid_number(US, kind, text), "{kind:?} {text}");
        }
        for text in not {
            assert!(!valid_number(US, kind, text), "{kind:?} {text}");
        }
    }
    assert_eq!(yarn_amount(US, "174.6", 50, true), Some(4950));
    assert!(yarn_amount(US, "174.7", 50, true).is_none());
    let us = limits(US, Numbers::ENGLISH);
    assert_eq!((us.weight.as_str(), us.length.as_str()), ("35.3", "5,468"));

    let limits = limits(
        Units {
            imperial: false,
            decimal_comma: true,
        },
        Numbers::GERMAN,
    );
    assert_eq!(
        (limits.hook_min.as_str(), limits.hook_max.as_str()),
        ("0,5", "30")
    );
}

#[test]
fn the_navigation_bar_switches_main_areas() {
    let h = Harness::new();
    ctl(|c| c.create_project(&named("Scarf")));
    assert!(back());
    assert!(h.store().get_top_level());

    h.store().set_query("sc".into());
    ctl(|c| c.open_tab(Screen::Hooks));
    assert_eq!(h.store().get_screen(), Screen::Hooks);
    assert!(h.store().get_top_level());
    ctl(|c| c.open_tab(Screen::Stash));
    assert_eq!(h.store().get_screen(), Screen::Stash);
    assert!(h.store().get_top_level());

    // Back from a main area goes to the projects, with a new search.
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::List);
    assert_eq!(h.store().get_query(), "");
    assert!(!back());

    // The projects tab closes an open folder; a project page is no main area.
    ctl(|c| c.create_folder("Toys"));
    let toys = h.store().get_folder().id as u64;
    ctl(|c| c.open_folder(toys));
    ctl(|c| c.open_tab(Screen::List));
    assert_eq!(h.store().get_folder().id, 0);
    let scarf = h.store().get_projects().row_data(0).unwrap().id as u64;
    ctl(|c| c.open_project(scarf));
    assert!(!h.store().get_top_level());

    // The glossary is no main area: Back closes its search first, then leaves it.
    ctl(|c| c.navigate(Screen::Abbreviations));
    assert!(!h.store().get_top_level());
    h.store().set_search_open(true);
    assert!(back());
    assert!(!h.store().get_search_open());
    assert_eq!(h.store().get_screen(), Screen::Abbreviations);

    // The drawer closes with Back and on every screen change.
    h.store().set_drawer_open(true);
    assert!(back());
    assert!(!h.store().get_drawer_open());
    h.store().set_drawer_open(true);
    ctl(|c| c.navigate(Screen::Settings));
    assert!(!h.store().get_drawer_open());
}

const PHOTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/photo.jpg");

/// Adds the fixture as a photo of project `id`, as the photo picker would, and returns the file name.
fn add_photo(id: u64, nanos: u128) -> String {
    let file = Storage::new_photo_file(id, nanos);
    ctl(|c| {
        let tmp = c.storage.photo_import_path();
        std::fs::copy(PHOTO, &tmp).unwrap();
        photo::import(
            &tmp,
            &c.storage.photo_path(&file),
            &c.storage.thumb_path(&file),
        )
        .unwrap();
        c.photo_picked(id, &file, PhotoResult::Added);
    });
    file
}

fn photo_files(file: &str) -> (PathBuf, PathBuf) {
    ctl(|c| (c.storage.photo_path(file), c.storage.thumb_path(file)))
}

#[test]
fn photos_are_added_newest_first() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    let first = add_photo(id, 1);
    let second = add_photo(id, 2);

    let saved: Vec<_> = h
        .saved()
        .get(id)
        .unwrap()
        .photos
        .iter()
        .map(|p| p.file.clone())
        .collect();
    assert_eq!(saved, [first, second.clone()]);
    let shown = h.store().get_current_photos();
    assert_eq!(shown.row_count(), 2);
    assert!(shown.row_data(0).unwrap().has_thumb);
    assert_eq!(ctl(|c| c.displayed_photos())[0], second);
}

#[test]
fn photos_that_fail_leave_no_files() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    for (nanos, result, notice) in [
        (1, PhotoResult::Invalid, Notice::PhotoInvalid),
        (
            2,
            PhotoResult::Failed("gone".into()),
            Notice::PhotoImportFailed,
        ),
        (3, PhotoResult::Cancelled, Notice::None),
    ] {
        h.store().set_notice(Notice::None);
        let file = Storage::new_photo_file(id, nanos);
        let (photo, thumb) = photo_files(&file);
        std::fs::write(&photo, b"half").unwrap();
        std::fs::write(&thumb, b"half").unwrap();
        ctl(|c| c.photo_picked(id, &file, result));
        assert_eq!(h.store().get_notice(), notice);
        assert!(!photo.exists() && !thumb.exists());
    }
    assert_eq!(h.saved().get(id).unwrap().photos, []);
}

#[test]
fn a_photo_for_a_deleted_project_is_dropped() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    ctl(Controller::delete_project);
    let file = add_photo(id, 1);
    assert!(!photo_files(&file).0.exists());
    assert_eq!(h.saved().projects.len(), 0);
}

#[test]
fn the_viewer_shows_the_newest_load_and_deletes_photos() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    let older = add_photo(id, 1);
    let newer = add_photo(id, 2);
    ctl(|c| c.open_photo(1));
    assert_eq!(h.store().get_screen(), Screen::Photo);
    assert_eq!(h.store().get_photo().index, 1);
    assert!(h.store().get_photo().loading);

    let loaded = |serial| photo::Loaded {
        serial,
        result: Ok(SharedPixelBuffer::new(4, 3)),
    };
    ctl(|c| c.show_photo(0));
    ctl(|c| c.photo_loaded(loaded(1)));
    assert!(h.store().get_photo().loading, "an older load is dropped");
    ctl(|c| c.photo_loaded(loaded(2)));
    assert!(!h.store().get_photo().loading);
    assert_eq!(h.store().get_photo().image.size().width, 4);

    ctl(Controller::delete_photo);
    assert!(!photo_files(&newer).0.exists() && !photo_files(&newer).1.exists());
    assert_eq!(h.store().get_photo().index, 0);
    assert_eq!(h.store().get_current_photos().row_count(), 1);
    assert_eq!(ctl(|c| c.displayed_photos()), std::slice::from_ref(&older));

    ctl(Controller::delete_photo);
    assert!(!photo_files(&older).0.exists());
    assert_eq!(h.store().get_screen(), Screen::Project);
    assert_eq!(h.saved().get(id).unwrap().photos, []);
}

#[test]
fn back_from_the_viewer_returns_to_the_project() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    add_photo(id, 1);
    ctl(|c| c.open_photo(0));
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::Project);
    ctl(|c| c.open_photo(5));
    assert_eq!(h.store().get_screen(), Screen::Project);
}

#[test]
fn deleting_a_project_deletes_its_photos() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    let file = add_photo(id, 1);
    ctl(Controller::delete_project);
    let (photo, thumb) = photo_files(&file);
    assert!(!photo.exists() && !thumb.exists());
    assert_eq!(h.store().get_screen(), Screen::List);
}

#[test]
fn the_timer_shows_and_saves_the_time() {
    let h = Harness::new();
    let (id, _) = project_with_part();
    ctl(|c| c.set_track_time(true));
    assert!(h.store().get_current().track_time);
    ctl(Controller::toggle_timer);
    assert!(h.store().get_timer_running());
    assert!(
        h.saved().get(id).unwrap().timer.is_some(),
        "saved right away"
    );

    // An hour, two minutes and five seconds later.
    ctl(|c| c.library.get_mut(id).unwrap().timer = Some(now() - 3725));
    ctl(Controller::tick);
    // (A second may pass meanwhile.)
    let shown = h.store().get_project_time().seconds_text;
    assert!(shown == "1:02:05" || shown == "1:02:06", "{shown}");

    ctl(Controller::toggle_timer);
    assert!(!h.store().get_timer_running());
    let saved = h.saved().get(id).unwrap().time;
    assert!((3725..=3727).contains(&saved), "{saved}");

    ctl(|c| {
        c.set_time(&TimeForm {
            hours: "2".into(),
            minutes: "15".into(),
            goal_hours: "3".into(),
            goal_minutes: String::new().into(),
        });
    });
    let time = h.store().get_project_time();
    assert_eq!((time.text.as_str(), time.goal.as_str()), ("2:15", "3:00"));
    assert!((time.progress - 0.75).abs() < 1e-4);
    assert_eq!(
        (
            time.form.goal_hours.as_str(),
            time.form.goal_minutes.as_str()
        ),
        ("3", "00")
    );

    ctl(Controller::reset_time);
    let time = h.store().get_project_time();
    assert_eq!((time.text.as_str(), time.goal.as_str()), ("0:00", "3:00"));
}

#[test]
fn time_fields_take_hours_and_minutes() {
    assert_eq!(parse_time("", ""), None);
    assert_eq!(parse_time("", "45"), Some(2700));
    assert_eq!(parse_time("2", ""), Some(7200));
    assert_eq!(parse_time("1000", "75"), Some(999 * 3600 + 59 * 60));
    for (typed, minutes, shown) in [
        ("12", false, "12"),
        ("1234", false, "4"),
        ("1a", false, "1"),
        ("5", true, "5"),
        ("7", true, "07"),
        ("45", true, "45"),
        ("456", true, "06"),
        ("453", true, "3"),
        ("078", true, "08"),
    ] {
        assert_eq!(time_section(typed, minutes), shown, "{typed}");
    }
    assert_eq!(format_time(36_000 + 65, true), "10:01:05");
    assert_eq!(format_time(59, false), "0:00");
}

#[test]
fn a_project_is_made_again_from_its_pattern() {
    let h = Harness::new();
    let (id, head) = project_with_part();
    import(id, 1, PATTERN);
    ctl(|c| {
        c.count(Library::increment);
        c.make_again();
    });
    let again = h.store().get_current();
    assert_ne!(again.id as u64, id);
    assert_eq!(again.name, "Bunny");
    assert_eq!(again.shared, 1);
    assert!(again.has_pdf);
    assert_eq!((again.active.id as u64, again.active.row), (head, 0));
    assert_eq!(h.saved().projects.len(), 2);
    assert_eq!(h.saved().patterns.len(), 1);

    // Its part is the pattern's: a new goal reaches the first project, too.
    ctl(|c| c.edit_part(head, &form("Head", "12")));
    assert_eq!(
        h.saved().get(id).unwrap().part(head).unwrap().row_goal,
        Some(12)
    );
    assert_eq!(h.saved().get(id).unwrap().part(head).unwrap().row, 1);
}

#[test]
fn the_library_keeps_patterns_and_starts_projects_from_them() {
    let h = Harness::new();
    ctl(|c| c.open_tab(Screen::Patterns));
    assert!(h.store().get_top_level());
    assert!(!h.store().get_has_patterns());

    // A new pattern with a PDF and a part from the form, opened on its page.
    h.store().set_dialog(DialogKind::CreatePattern);
    pick_new(1, PATTERN);
    ctl(|c| {
        c.add_new_part(form("Head", "10"));
        c.create_pattern("Bunny");
    });
    // The form closes itself.
    h.store().set_dialog(DialogKind::None);
    assert_eq!(h.store().get_screen(), Screen::Pattern);
    let pattern = h.store().get_current_pattern();
    assert_eq!((pattern.name.as_str(), pattern.part_count), ("Bunny", 1));
    assert!(pattern.has_pdf);
    assert_eq!(h.store().get_patterns().row_count(), 1);

    // Its parts are edited right there.
    ctl(|c| c.add_part(&form("Leg", "6")));
    assert_eq!(h.store().get_pattern_parts().row_count(), 2);

    // A project from it; Back returns to the pattern, which lists it.
    ctl(Controller::start_project);
    assert_eq!(h.store().get_screen(), Screen::Project);
    assert_eq!(h.store().get_current().name, "Bunny");
    assert_eq!(h.store().get_parts().row_count(), 2);
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::Pattern);
    assert_eq!(h.store().get_current_pattern().projects, 1);
    assert_eq!(h.store().get_pattern_projects().row_count(), 1);

    // Deleting a project opened from the pattern returns there.
    let project = h
        .store()
        .get_pattern_projects()
        .row_data(0)
        .unwrap()
        .project
        .id;
    ctl(|c| {
        c.open_project(project as u64);
        c.delete_project();
    });
    assert_eq!(h.store().get_screen(), Screen::Pattern);
    assert_eq!(h.store().get_current_pattern().projects, 0);
    ctl(Controller::start_project);
    assert!(back());

    // Read without a project: no counter, and the place in it isn't kept.
    ctl(Controller::read_pattern);
    assert_eq!(h.store().get_screen(), Screen::Pdf);
    assert!(h.store().get_pdf_reading());
    let before = h.saved();
    ctl(|c| {
        c.pdf_view_changed(0, 2.0, 0.0, 0.5, 400.0);
        c.count(Library::increment);
        c.flush();
    });
    assert_eq!(h.saved(), before);
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::Pattern);

    // The search covers the part names.
    h.store().set_pattern_query("leg".into());
    ctl(|c| c.refresh());
    assert_eq!(h.store().get_patterns().row_count(), 1);
    h.store().set_pattern_query("scarf".into());
    ctl(|c| c.refresh());
    assert_eq!(h.store().get_patterns().row_count(), 0);
}

#[test]
fn a_new_project_can_start_from_the_library() {
    let h = Harness::new();
    let pattern = ctl(|c| {
        let id = c.library.create_pattern("Granny square", now());
        c.library
            .add_pattern_part(id, &PartSpec::new("Square", Some(8)), now());
        id
    });
    h.store().set_dialog(DialogKind::Create);
    ctl(|c| {
        c.pick_new_pattern(pattern);
        c.create_project(&named("Blanket for Oma"));
    });
    h.store().set_dialog(DialogKind::None);
    let current = h.store().get_current();
    assert_eq!(current.name, "Blanket for Oma");
    assert_eq!(current.pattern as u64, pattern);
    assert_eq!(current.active.name, "Square");
    assert_eq!(current.status, ProjectStatus::Active);
    assert_eq!(h.store().get_new_pattern().id, 0);
    assert_eq!(h.saved().patterns.len(), 1);
}

#[test]
fn a_handed_over_pdf_becomes_a_new_pattern() {
    let h = Harness::new();
    hand_over(&h, PATTERN, "Amigurumi Cat.pdf");
    ctl(Controller::incoming_to_new_pattern);
    assert_eq!(h.store().get_dialog(), DialogKind::None);
    assert_eq!(h.store().get_screen(), Screen::Pattern);
    assert_eq!(h.store().get_current_pattern().name, "Amigurumi Cat");
    let saved = h.saved();
    assert_eq!(saved.projects, []);
    let pdf = saved.patterns[0].pdf.as_ref().unwrap();
    assert_eq!(std::fs::read(pdf_path(&pdf.file)).unwrap(), PATTERN);
    // Back goes to the library.
    assert!(back());
    assert_eq!(h.store().get_screen(), Screen::Patterns);
}

#[test]
fn back_closes_the_pattern_forms_over_the_new_project_form_one_by_one() {
    let h = Harness::new();
    h.store().set_dialog(DialogKind::Create);
    h.store().set_pattern_picker_open(true);
    h.store().set_new_pattern_open(true);
    let file = pick_new(1, PATTERN);
    assert!(pdf_path(&file).exists());

    assert!(back());
    assert!(!h.store().get_new_pattern_open());
    assert!(
        !pdf_path(&file).exists(),
        "the PDF of the closed form is dropped"
    );
    assert!(h.store().get_pattern_picker_open());
    assert!(back());
    assert!(!h.store().get_pattern_picker_open());
    assert_eq!(h.store().get_dialog(), DialogKind::Create);
    assert!(back());
    assert_eq!(h.store().get_dialog(), DialogKind::None);
    assert_eq!(h.saved().patterns, []);
}

#[test]
fn weights_saved_unchanged_in_ounces_stay_exact() {
    let h = Harness::new();
    h.store().invoke_set_imperial(true);
    let form = |weight: &str, length: &str| YarnLineForm {
        brand: "Lana".into(),
        name: "Paris".into(),
        weight: weight.into(),
        length: length.into(),
        ..Default::default()
    };
    // 50 g / 125 m are shown as 1.8 oz / 137 yd, which would come back as 51 g / 125 m.
    ctl(|c| c.add_yarn_line(&form("", "")));
    let id = h.saved().yarn_lines[0].id;
    ctl(|c| {
        c.settings.measure = Some(Measure::Metric);
        c.apply_settings();
        c.edit_yarn_line(id, &form("50", "125"));
        c.settings.measure = Some(Measure::Imperial);
        c.apply_settings();
        c.refresh();
    });
    let shown = h.store().get_current_yarn_line().form;
    assert_eq!(
        (shown.weight.as_str(), shown.length.as_str()),
        ("1.8", "137")
    );
    ctl(|c| c.edit_yarn_line(id, &form("1.8", "137")));
    let line = &h.saved().yarn_lines[0];
    assert_eq!((line.weight, line.length), (Some(50), Some(125)));
    ctl(|c| c.edit_yarn_line(id, &form("1.9", "137")));
    assert_eq!(h.saved().yarn_lines[0].weight, Some(54));
}

#[test]
fn large_weights_are_grouped_but_typed_without() {
    let h = Harness::new();
    h.store().invoke_set_language(Language::En);
    h.store().invoke_set_yarn_in_grams(true);
    ctl(|c| {
        c.add_yarn_line(&YarnLineForm {
            brand: "Lana".into(),
            name: "Big".into(),
            weight: "1000".into(),
            length: "2500".into(),
            ..Default::default()
        });
        c.add_yarn(&YarnForm {
            color: "Grey".into(),
            quantity: "5".into(),
            ..Default::default()
        });
    });
    let line = h.store().get_current_yarn_line();
    assert_eq!(
        (
            line.weight.as_str(),
            line.length.as_str(),
            line.grams.as_str()
        ),
        ("1,000", "2,500", "5,000")
    );
    assert_eq!(
        (line.form.weight.as_str(), line.form.length.as_str()),
        ("1000", "2500"),
        "the form is typed in"
    );
    let amount = line.colors.row_data(0).unwrap().amount;
    assert_eq!(
        (amount.grams.as_str(), amount.typed.as_str()),
        ("5,000", "5000")
    );
    assert_eq!(h.store().get_yarn_grams(), "5,000");
    assert_eq!(h.store().invoke_percent(45), "45%");

    // German: "5.000" and "45 %".
    h.store().invoke_set_language(Language::De);
    let line = h.store().get_current_yarn_line();
    assert_eq!(line.grams.as_str(), "5.000");
    assert_eq!(h.store().invoke_percent(45), "45\u{a0}%");
}
