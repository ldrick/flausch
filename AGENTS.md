# AGENTS.md – Flausch

Flausch is an Android crochet app (projects made of parts with their own row counters, PDF patterns) written in Rust
(edition 2024) with a [Slint](https://slint.dev) 1.19 UI. The same code runs on the desktop via winit, so most
development and checks happen with `cargo run`. APKs are built with `cargo-apk`. Only Android is a release target;
there is no iOS.

This file is the single source of truth for coding agents. Copilot reads it directly; `CLAUDE.md` points here.

## Commands

The `Makefile` wraps cargo and exports `ANDROID_HOME`, `ANDROID_NDK_ROOT` (the newest NDK under
`$ANDROID_HOME/ndk`) and `JAVA_HOME` (default `~/.local/opt/jdk-21`). You can override any of them on the command
line. If `cargo` is not on `PATH`, prefix commands with `export PATH=$HOME/.cargo/bin:$PATH`.

```sh
make run                 # desktop window (cargo run)
make run-mcp             # the same with Slint's MCP server on 127.0.0.1:8080 (see "Driving the desktop app")
make test                # cargo test: unit, controller (src/tests.rs) and UI tests (tests/)
cargo test <name>        # run a single test (substring match)
make check               # cargo fmt --check && cargo clippy --all-targets -- -D warnings
make check-android       # clippy for the Android code (cargo clippy --lib --target $TARGET)
make deny                # cargo deny check: advisories, licenses, sources (deny.toml; needs cargo-deny)
make ci                  # check + check-android + test + deny
make site                # website -> target/site (copies website/, the Montez font and the store screenshots)
make apk                 # debug app "Flausch Dev" -> target/debug/apk/flausch-dev.apk (TARGET defaults to aarch64-linux-android)
make apk-release         # release APK (lto + strip; needs CARGO_APK_RELEASE_KEYSTORE(_PASSWORD))
make install             # cargo apk run: build, install, launch Flausch Dev (then streams logcat until stopped)
make emulator            # start the AVD "flausch"; then build with TARGET=x86_64-linux-android
```

Before you finish a change, run `make check` (clippy uses `-D warnings`) and `make test`. If you touched
anything Android-specific (`src/platform/android.rs`, the Java helper, `build.rs`, Android metadata), also run
`make check-android` and `make apk TARGET=x86_64-linux-android`. After changing dependencies, run `make deny`.

Lints are configured in `Cargo.toml` (`[lints]`): `clippy::pedantic` is on, numeric cast lints are off (Slint uses
`i32`/`f32`). `unsafe` is denied except in `platform/android.rs` (JNI), where every block needs a `// SAFETY:`
comment. Prefer fixing a lint over `#[allow]`; if you must allow one, keep it local and say why.
CI runs fmt, clippy, tests and cargo-deny (`.github/workflows/ci.yml`), plus Android clippy and a debug APK
(`android.yml`; in pull requests only when Android-specific files change).
Versions are pinned, nothing floats:
- Rust (with rustfmt, clippy, Android targets) in `rust-toolchain.toml`; Dependabot opens a PR for each new
  release, and new clippy lints get fixed there.
- Android platform, build tools and NDK in `android/sdk.env`, read by the Makefile, CI and the release build.
  `target_sdk_version` in `Cargo.toml` and the F-Droid recipe repeat them; `cargo test` checks that they match.
  Dependabot doesn't know the SDK, so `android-sdk.yml` opens an issue once a month when newer stable versions
  exist. Raise the platform and `target_sdk_version` together. Since API 37, platforms come with a minor version
  (`android-37.2`), but cargo-apk only finds `platforms/android-<targetSdk>`: `android/link-platform.sh` links it
  (`make apk`/`install`/`apk-release`, CI, release; the F-Droid recipe does it in `prebuild`).
- Slint can't be updated by Dependabot: `i-slint-backend-testing` is pinned to the exact Slint version, so
  `slint`, `slint-build` and it only move together (Dependabot logs "update_not_possible"). `slint-updates.yml`
  opens an issue with the steps once a week when a new Slint release is at least 3 days old.
- cargo-apk 0.10.0 in CI and in the F-Droid recipe.
- Release APKs are reproducible, so F-Droid can ship our signature: the F-Droid recipe, `release.yml` and
  `make apk-release` build with the same `--remap-path-prefix` flags; change them together (`fdroid/README.md`).
- New crate versions must be at least 3 days old: `registry.global-min-publish-age` in `.cargo/config.toml` (applies
  to `cargo update`/`cargo add`; versions in `Cargo.lock` stay) and the same `cooldown` in `.github/dependabot.yml`.
  For an urgent fix: `CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE=0 cargo update -p <crate>`.

## Architecture

```
src/
  lib.rs              Controller: wires Store callbacks, navigation, debounced saving, PDF sessions, android_main;
                      pub start/stop connect an App to a data dir (used by run and the tests)
  tests.rs            controller tests on Slint's testing backend
  main.rs             thin desktop binary -> flausch::run(); no logic here
tests/ui.rs           UI tests: drive the app through accessibility labels; fixtures in tests/fixtures/
  model.rs            UI-independent data model (Library, Project, Pdf, Settings) – no slint
  storage.rs          JSON persistence (projects.json, settings.json, pdfs/, covers/, photos/, thumbs/) with atomic writes, ZIP backups – no slint
  abbreviations.rs    crochet abbreviations DE / US / UK (`TERMS`, ranked `search`) – no slint; for the
                      abbreviation page now and the pattern parser later
  changes.rs          changelog (☰ → Changelog): the F-Droid changelogs embedded by build.rs, version codes
  a11y.rs             Android only: TalkBack bridge (walks the Slint element tree, sends virtual views to Java)
  pdf.rs              render workers: viewer pages (newest request only) and PNG covers of page 1
  units.rs            number format (separators, percent) and yarn weights and lengths as shown and typed:
                      grams/meters or ounces/yards – no slint
  photo.rs            project photos: import (upright JPEG, at most 2048 px, no metadata), thumbnails, viewer loader
  platform/mod.rs     picks android.rs or desktop.rs via cfg
  platform/android.rs JNI: loads the dex built from android/java, picker, PdfRenderer, keep-screen-on, bar colors
  platform/desktop.rs dirs + rfd file dialog + hayro rendering; most other functions are no-ops
android/java/.../FlauschHelper.java   Java helper (compiled by build.rs with javac + d8, embedded as classes.dex)
android/dev/           "Flausch Dev": wrapper crate for debug APKs (own package id, label, icon with a "dev" badge)
android/res/          launcher icon (knitted PNG layers; the monochrome themed icon is the vector wordmark)
slint-project.json    edition (1.19), main file and the "@material" library; read by build.rs and Slint tools
ui/
  app.slint           root window App: page switch, sheets, notice, Back key, safe-area insets
  store.slint         Store global = the Rust↔UI contract (state properties, enums, structs, callbacks)
  theme.slint         Theme global (maps onto MaterialPalette), FlauschScheme (the Material color scheme), fonts
  components.slint    shared widgets (Card, PillButton, IconButton, ExtendedFab, TopBar, Sheet, TopMenu, MenuChip, Field, Segmented, Switch, DeleteQuestion, Divider, TimeField, TimerChip…)
  material/           Slint Material Components (MIT), vendored unchanged, imported as "@material" (slint-project.json): the
                      `ui-libraries/material/src` folder of the Slint tag we use (v1.19.1); Dependabot doesn't
                      know it, so copy it again with every Slint update
  counter.slint       row counter blocks (RowCount, CounterButtons) for the part screen and the PDF view
  pages/*.slint       list, project (parts + pattern + photos), part (row counter), pdf, photo (full-screen viewer), settings (and backup), about (the About hub and its sub-pages),
                      patterns (the pattern library, a pattern's page, the picker of the new project form),
                      abbreviations, stash (yarn stash, the page of a yarn line and their forms), hooks (crochet hooks and their form)
  icons/              SVG icons: Material Symbols Rounded, yarn and needle from Tabler (sources in icons/LICENSE.md)
  fonts/              Montez (Apache 2.0) for the wordmark "Flausch"
tools/release.py      prepares a release (version bump, CHANGELOG.md, F-Droid changelogs) and prints release notes
tools/logo.py         generates logo/flausch.svg (README) and the monochrome launcher icon from the Montez outlines – never edit those by hand (needs fonttools)
tools/knit.py         renders the launcher and store icons: "Flausch" embroidered in gradient yarn on bulging white knit (needs numpy, scipy, pillow)
logo/                 the wordmark SVG; logo/cat/ keeps the old cat logo (ball of yarn with cat ears) and its generators
fastlane/metadata/    F-Droid store texts, icon, screenshots (en-US, de-DE; phone and tenInchScreenshots)
website/              ldrick.github.io/flausch: static HTML (English, de/), deployed by pages.yml via `make site`;
                      style.css repeats the Theme colors, change them together
fdroid/               F-Droid recipe and release steps (fdroid/README.md)
lang/de/LC_MESSAGES/flausch.po   German translations (bundled at build time)
```

- Data flow: the UI only reads `Store` properties and calls `Store` callbacks. `src/lib.rs` handles the
  callbacks, changes the `model`, saves through `storage`, and pushes new state back into `Store`. Keep UI logic
  in Slint minimal.
- Domain: a `Project` is made from a `Pattern` (`Library::patterns`, `Project::pattern`), which holds what every
  project made from it shares: a name of its own, an optional PDF (`PatternPdf`) and any number of parts
  (`PatternPart`: name, row goal, quantity; e.g. head, legs). The project keeps the rest: its name, the rows counted
  per part and where it is in the PDF. `Library` copies the pattern into each project (`Project::sync`, like
  `Yarn::weight`), so `Project::parts` are full `Part`s and `Project::pdf` a full `Pdf`; on disk the project only
  saves its part of them (`skip_serializing`), and every change to parts or the PDF goes through the pattern
  (`add_part`, `edit_part`, `remove_part`, `set_pattern_pdf`), reaching all its projects. Version 4 split them
  (`migrate` gives each project without one a pattern of its own). "Make again" (⋮ of the project,
  `Library::make_again`) and "Start project" on the pattern page (`Library::start_project`) start a planned project
  at row 0 with the pattern's name, the first part active. Deleting a project keeps its pattern and PDF in the
  library; a pattern can only be deleted once no project is made from it. The new project form takes a pattern from
  the library ("From the library": `PatternPicker`, over the form while `Store.pattern-picker-open`, built like the tab:
  `MainTopBar` with Back (`show-menu: false`) and a search of its own, cards, an `ExtendedFab`;
  `Controller::new_pattern`; its "New pattern" opens the new pattern form over it, `Store.new-pattern-open`, and
  `create_pattern` then picks the new pattern for the project instead of opening it), else the project gets a new, empty pattern of the same name, whose PDF and parts are
  added on the project screen. The project screen says when its parts are shared
  (`ProjectItem.shared`), and the part form and the delete questions name the other projects. The pattern
  library is the tab "Patterns" (`Screen.patterns`, `pages/patterns.slint`; search over names, PDF titles and part
  names, sorted by last used, name or newest: `Settings::pattern_sort`); its page (`Screen.pattern`,
  `Controller::pattern`) shows the cover (a tap reads the PDF without a counter: `Controller::reading`,
  `Store.pdf-reading`, nothing of it is saved), the parts (the part callbacks act on the pattern while it is
  shown), the projects made from it with their newest photo, and an `ExtendedFab` "Start project"; its ⋮ menu
  renames it, removes the PDF and deletes it. A shared PDF can also become a new pattern ("Save as pattern").
  Each part has its own row counter and an optional row goal, and row reminders (`Reminder` in
  `PatternPart::reminders`, copied into `Part` like the name: a text and rows as in a print dialog, "12", "7-12",
  "3, 8, 15" or "4-" for "from row 4 on", read by `model::parse_rows`; optionally only every N rows of each range). A reminder is due when the counter shows one of its rows (the counter counts finished rows), in every piece;
  `ReminderBanner` (`ui/reminders.slint`) shows it above the counter on the part screen and in the large counter of
  the PDF view (the small pill only gets a dot), with the next one up to `REMINDER_AHEAD` rows ahead ("In 3 rows: …"; not one due now, e.g. within "6-8").
  Reaching one vibrates (`platform::reminder_feedback`, if haptics are on). The part form lists them in a draft
  (`Store.part-reminders`, `Controller::reminders`, from `edit-reminders`) that its Save hands over; a tap on one or
  "Add reminder" opens `ReminderDialog`, a sheet over the part form (`Store.reminder-open`, `Store.edited-reminder`;
  Back closes it first) that also deletes it. `active_part` is the part opened last; the counter in the PDF view
  counts it (switchable there, and expandable to a large counter: `Store.counter-expanded`, Back collapses it;
  below the page in portrait, beside it in landscape),
  and the project list shows it. Adding a part makes it active but stays on the project screen. The "New project" form sets name, status (planned by default, like every new project),
  the pattern and notes; PDF and parts belong to the pattern, so only the "New pattern" form takes them (the PDF
  picked into `pdfs/0-….pdf` and kept in `Controller::new_pdf`, the parts in `Controller::new_parts` until Create;
  Back or cancel drops both; the part fields open with "Add part", the PDF comes first). A part typed in but not
  added yet is added on Create; a project started from a pattern works on its first part. The PDF view has a
  movable reading line (`Pdf::lines`: fraction of the page height per page, `show_line` per PDF; its color is
  `Settings::line_color` → `Theme.line-color()`). Page, zoom, scroll position and reading lines are kept per part
  and project (`Part::place`, a `PdfPlace`): the project's `Pdf` always holds the active part's place, and
  `Project::set_active` (every change of the active part) saves it in the part left and moves the PDF to the
  place of the new one; a part that has none yet starts where the PDF is, and a new PDF clears them all
  (`Project::sync`). Switching the part in the PDF view moves the view there (`Controller::jump_pdf`,
  `PdfView.jump`). The top bar of the PDF view keeps only the reading line and a ⋮ menu (Abbreviations, Zoom in/out for
  TalkBack and people who can't pinch; `TopMenu`/`MenuItem` with `Store.menu-open`, closed by a tap outside, Back and every
  screen change). At zoom 1, swiping left or right turns the page
  (`SwipeGestureHandler` around the page's `Flickable`); zoomed in, a drag moves the view. List progress sums all
  parts with a goal
  (`Project::progress`); search matches project and part names and the localized status name
  (`Project::matches`, names from `Store.status-names`). Navigation:
  list → project → part → pdf (pdf also from project, and from the list's continue button, where Back returns to
  the list). Tapping a part makes it active and opens the PDF view if the project has a PDF, otherwise the part
  screen. The pencil on a part row opens the edit dialog (with delete) for that part via `Store.edited`, without
  changing the active part. The project screen (`ProjectPage`) puts the pattern and the photos first: a header card
  (`ProjectHeader`: the PDF cover, a tap opens the pattern or adds one; the status as a chip with a menu, `StatusChip`,
  a `TopMenu` with `left`; the pattern's title and the progress over all parts), then the photos, parts, yarn & hooks
  (compact rows in one card each) and the notes (cut off, a tap edits them). Every section adds through the buttons
  in its header, empty or not; an empty one shows a short hint. An `ExtendedFab` "Continue: <part>" opens the PDF, or the counter of
  the active part (not on finished projects). Rename, time, move to folder, make again, show pattern, remove PDF
  and delete sit in the ⋮ menu.
  No row on it scrolls sideways: a horizontal `Flickable` in a vertical one capped the width of the whole page. The main areas are three tabs of our own Material 3 `NavBar` (`components.slint`,
  `MainNavigation` in `app.slint`; the selected tab gets a pill growing in and a filled icon that moves once,
  `NavMotion`): Projects, Patterns (the library) and Materials, which shows the yarn stash or the hooks, switched
  by Material tabs below its top bar (`MaterialsTabs`, Slint Material's `TabBar`; the navigation bar opens the one
  used last, `Store.materials-tab`). Keep it at three to four tabs. They are shown only on their top level
  (`Store.top-level`, `Controller::top_level`; `Store.open-tab` → `Controller::open_tab` sets `nav` to the list
  plus that tab, so Back from a tab goes to the projects; the projects tab again closes an open folder). Their top
  bar (`MainTopBar` in `components.slint`, like Ente Auth) has ☰ on the left, the title in the middle, the page's
  actions and a search icon on the right (optionally followed by a ⋮ menu: `has-menu`, a `TopMenu` on the page; the
  project list keeps New folder and Sort there); the icon opens a search field over the whole bar, like Signal: a
  filled pill (`SearchPill`) with ← to close and ✕ to clear while there is text, revealed by a circle that grows
  from the search icon in 400 ms and shrinks back into it (`MainTopBar.search-open`, bound to `Store.search-open`; ← or Back closes it and clears the
  query, a new tab starts over, pages further in keep it). ☰ opens the navigation drawer (`Drawer`, `Store.drawer-open`, closed by
  a tap outside, Back and every screen change) with the wordmark, Glossary, Settings, a divider and the info pages (Back from a page opened there opens the drawer
  again: `Controller::from_drawer`); opened from further in (the
  glossary from the drawer or the PDF view) it shows Back instead and there is no navigation bar. Top bars and sheets have
  only a title, no subtitle. The info pages (`pages/about.slint`, opened with
  `Store.open-page(Screen)`) are About Flausch, Changelog and Donate (GitHub Sponsors and Liberapay, opened in the
  browser through `Store.open-url` → `platform::open_url`; the same links are in `.github/FUNDING.yml` and the
  F-Droid recipe), plus a Website entry that opens the browser directly. The settings (`pages/settings.slint`) hold only real
  settings, in groups (`Group`: a Material list subheader over a flat list, no cards) of uniform rows (`ChoiceRow`
  with a control below, `SwitchRow`; `SettingRow` instead of Material's `ListTile`, so the supporting text can wrap);
  anything bigger gets a sub-page behind a row with a chevron, like the backup (`Screen.backup`, `BackupPage`: export
  tonal, import outlined). The page must fit on the design window without scrolling (check it in German, which is
  longer); a UI test checks that the rows are there.
  Reference and info pages go into the drawer, not the settings. The drawer (Glossary) and the ⋮ menu
  of the PDF view open the abbreviation table (`Screen.abbreviations`, `pages/abbreviations.slint`): German, US and UK side by
  side, UK terms that differ from US in pink (UK stitches are one taller), searched in Rust
  (`Store.abbreviation-query` → `abbreviations::search`), the search starting over each time it opens (Back closes
  it first, like on a tab).
  New info pages get a `Screen` value and an entry in the drawer. The yarn stash is `Screen.stash`
  (`pages/stash.slint`), the crochet hooks `Screen.hooks` (`pages/hooks.slint`). The stash has two levels: a
  `YarnLine` (`Library::yarn_lines`: brand, name, fiber, grams and meters per skein, the suggested hook sizes
  `YarnLine::hooks` and notes, entered once) and its colors (`Library::yarns`, `Yarn::line`: color name, maker's
  color number, a swatch from `model::SWATCHES` = `Theme.yarn-colors`, notes, the skeins left); backups include both, ids from `next_id`. There is no dye lot on purpose
  (add it when users ask). A line without brand and name collects leftovers ("Other yarn", only one); adding a
  line with the brand and name of an existing one opens that one (`Library::add_yarn_line`), a new one opens the
  form for its first color. A color needs a name or number; colors sort by number (`Library::line_colors`), lines
  by brand and name. `Yarn` keeps a copy of its line's weight for its units (`Library::sync_weights`, after
  `migrate`); `migrate` turns the flat yarns of development builds into lines. The stash (`Store.yarn-lines`)
  shows a card per line with its colors; the line page (`Screen.yarn-line`, `Store.current-yarn-line`,
  `Controller::yarn_line`) lists all colors with −/+ (`Store.set-yarn-units`), a tap edits one (`Store.edited-yarn`).
  The stash search (`Store.yarn-query`) matches lines and colors (a line matching only through a
  color shows only those colors), brand chips filter (`Store.yarn-brand-filter`); both start over when the stash
  opens. The brand field suggests brands from the stash (`Store.suggest-brand` → `suggestions`, `Suggestions`
  chips). Forms delete inline (`DeleteQuestion`) instead of in a dialog. Hooks (`Library::hooks`, searched by size, brand and type: `Store.hook-query`, `Hook::matches`) work the same
  way (`Store.edited-hook`; brand and type suggest those of the other hooks, only the types of the typed brand if it has any:
  `suggest-hook-brand`, `suggest-hook-kind`): a size in hundredths of a millimeter (the form takes "3.5" or "3,5"; shown with two
  decimals, "3,00" or "1,25", and a comma in German: `format_hook_size`, `Controller::decimal_comma`), brand and type, sorted by size; the US size comes from the Craft Yarn Council
  table in `model::us_hook_size` (steel hooks for thread count the other way), and the form shows it while typing
  (`Store.us-hook-size`, a pure callback). Projects use yarns and hooks from the stash (`Project::yarns` with the
  skeins, `Project::hooks`; "Yarn & hooks" on the project screen, added through `MaterialPicker`, a `Sheet` with
  `Store.other-yarns`/`other-hooks`). An unfinished project only plans its yarn: it stays in the stash
  (`Yarn::quantity` is what you own), `Library::planned` sums what unfinished projects plan and `Library::free` is the
  rest, and a project never gets more than is free (`Library::set_project_yarn`). Finishing a project
  (`Library::set_status`) takes its yarn out of the stash, opening it again puts it back; on a finished project a
  changed amount changes the stash. Version 3 put yarn that older versions had taken out for unfinished projects
  back (`migrate`). Each yarn counts in units (`model::units_per_skein`): grams with grams per
  skein, else tenths of a skein; `Yarn::quantity`/`opened` and `ProjectYarn::skeins`/`opened` are full skeins plus
  the opened one, and a new weight of the line converts them (`Library::edit_yarn_line`). The UI gets `YarnAmount`s: skeins with one
  decimal ("1,4", `format_skeins`), or grams. `Settings::yarn_unit` (Settings → Yarn) picks how to count, so the
  two never mix on a screen: in skeins with −/+ (one skein) or in grams with ✕ (only yarns with grams per skein); a
  tap on the amount types it in either way (`YarnGramsDialog`, in grams also right after picking a yarn). The color
  form takes decimal skeins and keeps the exact amount if they are saved unchanged (`skeins_to_units`). Weights and
  lengths are shown and typed in grams and meters or in ounces (one decimal) and yards (`Settings::measure`, Settings →
  Yarn; `Store.imperial`; unset, it follows the system: `platform::uses_us_units`, on Android the measurement
  system of the regional preferences (a `-u-ms-` extension of the format locale), else ICU by region, so English with
  region Germany is metric; "en-US" on the desktop). Numbers on screen (`units::Numbers`: decimal and
  grouping separator, where grouping starts, the percent sign; `Store.percent`) follow the app's language if one
  is picked there, else the system's format locale (`platform::numbers`, ICU samples on Android: "1.234,5" and
  "45 %" for English with region Germany). Fields are filled without grouping (`YarnAmount.typed`, the forms), so
  what is typed back parses. There are no prices in the app. The data stays metric: Rust converts (`units.rs`, `Units`) and sends the numbers
  as strings (`YarnAmount.grams`, `YarnLineItem.weight`), Slint adds the unit (`Units` in `components.slint`); a
  value saved unchanged keeps its exact metric amount (`Units::weight_or`). Tests pin it to metric. Deleting a
  project keeps the stash as it is (an unfinished one frees its yarn, a finished one used it). Deleting a yarn (line or color) or hook takes it off the
  projects, and `migrate` drops links to missing ones. The line page shows the projects that use a color and what is planned; lines
  with nothing left sit in a collapsed section (`Store.used-up-lines`), and only colors with something free are offered to
  projects. A project also has a `Status` (planned, in progress, paused, finished; in the list
  the header of its group, and planned or paused in front of the card's second line) and free-text `notes`. Its `photos` (`Project::photos`, oldest first; on the project screen
  the newest in one row of square tiles, with more than four the last tile "+N" opens all of them in a grid,
  `Screen.photos`, `PhotosPage`; `Store.current-photos`, newest first, loaded by `Controller::refresh_photos` when the project screen shows
  and not on every `refresh`) come from the camera or the gallery ("Take photo" only with a camera,
  `Store.has-camera`); a tap opens the viewer (`Screen.photo`, `pages/photo.slint`: swipe, pinch and double tap
  zoom like the PDF view, ⋮ with zoom and delete, asked inline with `DeleteQuestion`). The project list keeps the
  PDF cover (yarn on a tonal tile without one, as wide as the folder icon so the titles line up); there is no cover photo. Deleting a project deletes its photos; its pattern stays. The list has filter chips (`Settings::project_filter`) and is grouped by status
  (`Library::sorted`: in progress, then planned and paused, then finished, each under a header (`SectionHeader`)
  when "All" shows more than one group; within a group by
  `Settings::project_sort`: last used, name, newest, progress or custom, chosen in the sort menu). Holding a
  card drags it within its group (`ProjectList` in `pages/list.slint`, auto-scrolls near the edges);
  `Store.move-project` → `Library::move_project` switches to the custom order (`Project::position`), starting
  from the current one. TalkBack gets "Move up"/"Move down" actions on cards (`list-item` role → `KIND_ITEM`)); with "All" and no search, finished
  projects sit in a collapsed section (`Store.finished`). "New project" is an `ExtendedFab` that shrinks to its icon
  once the list is scrolled (`expanded`). Folders (`Library::folders`, one level, sorted by name; `Project::folder`) show
  as cards above the projects at the top level of the list; tapping one opens it in place (`Controller::folder`,
  `Store.folder`, Back closes it) and new projects go into the open folder. The search ignores folders and
  matches in all of them. The folder's ⋮ menu renames it (a sheet), sorts and deletes it (asked inline with `DeleteQuestion`
  above the list); deleting keeps the projects (back to the top level). Holding a project card and dropping it on a folder card moves it there
  (`Store.move-to-folder`); inside a folder, dragging it onto the strip at the left edge ("Main list", written along it) takes it out. For TalkBack, the ⋮ menu
  of the project screen opens a full-screen folder picker (only once a folder exists). Finished projects have no continue button. A part can be made several times (`Part::quantity`, e.g. 4 legs): `pieces_done` counts
  finished pieces, "Next piece" (`Library::next_piece`) starts the next one at row 0, Previous row at row 0 goes
  back to the last row of the piece before, Reset starts over, and progress counts `goal × quantity` rows; the UI
  shows `PartItem.title` ("Leg 2/4"). There is deliberately no second counter (removed as too complicated). Time
  tracking is per project only, not per part, and only where the ⋮ menu switched it on (`Project::track_time`;
  off hides it and stops the stopwatch, the time stays): a manual stopwatch in its own
  section "Time" below the project header (`TimeCard`: the time in large digits, the plan with a progress bar,
  round buttons to start/pause and to reset, asked inline with `DialogKind.reset-time`), and a `TimerChip` in the
  large counter of the PDF view and on the part screen (not in the top bars). `Project::timer` holds its start (it
  survives a restart) and `Project::time` what was tracked before; only one runs at a time, starting puts the
  project in progress, any other status stops it. `Store.project-time` (`TimeItem`) is ticked every second by
  `Controller::tick` while it runs. ✎ in the section opens `TimeDialog` to correct the time and set the plan
  (`Project::time_goal`) in `TimeField`s: outlined like `Field`, with a section each for hours and minutes like
  MUI's time field ("hh:mm" while empty, digits only, `Store.time-section` keeps them valid up to 999:59); an
  unchanged time is sent empty, so a running stopwatch keeps what it counted meanwhile. With `Settings::volume_keys`, the volume keys count the active part, but
  only on the part and PDF screens (`update_volume_keys`).
- Opening or sharing a PDF into Flausch (VIEW/SEND intent filters in `Cargo.toml`): NativeActivity has no
  `onNewIntent`, so every intent starts a new activity. `android_main` first calls `platform::receive_document`;
  if the intent carries a PDF, Java copies it to `incoming.pdf` (title in `incoming.txt`), brings the running
  instance to the front (`showRunningApp`, never a second NativeActivity) and Rust returns, which finishes the
  trampoline. The main instance picks the file up in `check_incoming` (on start and on resume) and asks for a new
  project, a new pattern in the library or an existing project (`Storage::adopt_incoming` / `discard_incoming`).
- `model.rs` and `storage.rs` must not depend on `slint`, so they stay unit-testable (`tempfile` in tests).
- Input limits live in `model.rs` (`MAX_ROWS`, `MAX_SKEINS`, `MIN_HOOK_SIZE`, `LONG_NAME`, `NOTES_LEN`, …): the
  model clamps what it stores, `Library::apply_limits` (in every `migrate`, so also for backups) brings older data
  into them, and the UI gets them as `Store.limits`. A form field shows an `error` below it
  (`NumberHint.error` → `Store.valid-number`) or, with `max-length`, a character counter from 80 %; the confirm
  button stays off while a field isn't `valid`. Nothing is cut off while typing. The row counter stops at the goal
  (`Part::last_row`, `PartItem.at-last-row`), also for the volume keys. − and + of skeins are `RepeatButton`s:
  held, they count on screen and save once released (a refresh rebuilds the list and would drop the held button).
- On-disk files are versioned (`LIBRARY_VERSION`, `SETTINGS_VERSION`). `Library::migrate` and
  `Settings::migrate` (called on load and for backups) upgrade old data, e.g. version 1 rows per project become one
  part. Rules for data changes:
  - A new optional field (`serde(default)`, `skip_serializing_if`) needs no new version: older versions ignore it.
    Bump the version only when old data would be misread (a field changes meaning, moves or is replaced).
  - At most one bump per release: all format changes since the last tag share one version. Formats that were
    never released need no migration (data of development builds may lose details).
  - Every bump gets a step `if self.version < N` in `migrate` that is safe to run again, a unit test, and is never
    removed. Check with `git show vX.Y.Z:src/model.rs` what the last release wrote.
  - Golden backups: `tests/fixtures/backups/vX.Y.Z.zip` is a real backup written by release X.Y.Z, one per
    released data version (`write_golden_backup` in `storage.rs`, an ignored test; extend it with every new
    kind of data). `golden_backups_restore` restores them all and checks what each version knew, so exports from
    every earlier version stay importable; `every_released_data_version_has_a_golden_backup` fails when one is
    missing. Before a release that changes a data version, add its backup through a PR to `main` (release skill).
  - Data from a newer version is never overwritten: backups from newer versions are refused (newer settings in a
    backup are left out), and if `projects.json` or `settings.json` in the data directory is newer (after going
    back to an older version), loading copies it to `projects.v<N>.json` / `settings.v<N>.json` first and the app
    shows a notice (`Storage::has_newer_data`, `Notice.data-too-new`).
  Imported PDFs are copied to `pdfs/`; `covers/<pdf>.png` holds a thumbnail of page 1 for the project list,
  created after import and on start if missing. `Storage::remove_pdf` removes both. Photos are converted on the
  picker's thread (`photo::import`) into `photos/<project>-<nanos>.jpg`, with `thumbs/<file>` (320 px short edge)
  for the project screen, recreated on start if missing (`photo::Thumbs`); `Storage::remove_photo` removes both.
- Backups (Settings → Backup) are ZIP files with `projects.json`, `settings.json`, `pdfs/` and `photos/`, but no
  covers or thumbnails.
  `Storage::read_backup` refuses newer versions and runs `migrate`; `Storage::restore` replaces everything. The
  Android side goes through the Storage Access Framework (`platform::pick_document` / `save_document`, no storage
  permission), via temporary `export.zip` / `import.zip` files in the data directory.
- `FLAUSCH_DATA_DIR=/tmp/x cargo run` uses a scratch data directory on the desktop.
- PDF rendering: on Android, `android.graphics.pdf.PdfRenderer` through the Java helper; on the desktop, `hayro`
  (pure Rust). The worker renders at the display width and the viewer scales it.
- Keep platform-specific code behind `cfg(target_os = ...)` so `cargo run` and `cargo test` keep working on the
  desktop. Android builds always use `--lib` (cargo-apk packages the `cdylib`).
- Android config is in `Cargo.toml` under `[package.metadata.android]`: package `io.github.ldrick.flausch`,
  `minSdk` 29 and `targetSdk` 37. cargo-apk derives the versionCode from `version`
  (`1<<24 | major<<16 | minor<<8 | patch`); `[package.metadata.fdroid] version_code` mirrors it for F-Droid's
  update check, and a test keeps both in sync. A release needs a changelog per version code in
  `fastlane/metadata/android/*/changelogs/` (see `fdroid/README.md`).
- Debug APKs (`make apk`, `make install`, the CI build) are a separate app, **Flausch Dev**: the workspace member
  `android/dev` only links the library and has its own metadata (package `io.github.ldrick.flausch.debug`, label,
  `android/dev/res` with symlinks to `android/res` plus the "dev" badge from `tools/logo.py`). So it installs next to
  the F-Droid release (other signature) with its own data. Change Android metadata in both `Cargo.toml` files; a test
  checks that they match. Release builds and F-Droid build the root package as before.

## UI conventions

- Principles: offline and local (no account, no server, no internet access, no permissions; data stays in the app
  directory; only Android's Auto Backup can include it, as cargo-apk can't set `allowBackup`, and the privacy texts
  say so) and usable with one hand (large touch targets, little text, nothing resets by accident). Open tasks
  live in GitHub Issues, grouped by milestone.
- No new modals: on a phone they collide with the keyboard and landscape. New screens and forms are full-screen
  pages (`Sheet` for input) or inline controls; there are no dialog windows of their own. Only on wide windows
  (`Adaptive.rail`) does `Sheet` turn itself into a Material 3 basic dialog (M3: full-screen dialogs are for compact
  windows only): centered over a scrim, at most 560 px wide, title at the top, Cancel and the confirm button at the
  bottom, above the keyboard; `PatternPicker` does the same over it. Scrolled fields show it as M3 asks: in the
  dialog a line below the title (scrolled) and above the buttons (more below), on a phone a darker top bar. A short question is asked inline
  (`DeleteQuestion` with its own `confirm-text`, e.g. reset, remove pattern, restore backup), a choice is a menu
  (`TopMenu`, e.g. sort, pick part; `bottom` opens it upwards from a control near the bottom) or a sheet (folder
  picker, incoming PDF). Rust still sets `Store.dialog` for them, so Back closes them first.
- Design: Material 3, soft and light. The app is built on Slint Material (`ui/material`, never patched): use its
  components where they fit, and `MaterialPalette`, `MaterialTypography` and `MaterialStyleMetrics` for colors,
  text and sizes (or the `Theme` names that map onto them), never hard-coded colors and not `Palette`. The colors
  come from `FlauschScheme` in `theme.slint` (primary #B24B73, soft pink controls and lavender navigation, nearly
  neutral surfaces: white cards and fields on an off-white); `Theme.dark` follows the appearance setting.
  Main actions are tonal (soft pink with dark text: `PillButton` primary, `ExtendedFab`), not filled
  with primary. Progress bars use a blue-pink-yellow gradient with contrast against their track.
  Where the library doesn't fit on a phone, our own components keep the Material look: the overlays (`Sheet`,
  `TopMenu`, the notice as a Material snackbar), `ExtendedFab` (primary container), `MenuChip` (a tonal chip that
  opens a menu: status, part), `Segmented` (equal segments), `Switch` (soft, fixed
  size), `Field`/`TextArea` (outlined like MUI, the label moves into the top edge; the search in `MainTopBar` is
  bare). The gaps are collected
  for upstream issues at Slint.
- Icons: Material Symbols Rounded (weight 400, 24px) from `google/material-design-icons`, saved under our own
  names in `ui/icons/`; a selected tab uses the `_fill1` variant (`*-filled.svg`). What Material Symbols lacks
  comes from another free set with a filled variant or one made by filling its outline (yarn, needle: Tabler).
  Record the source in `ui/icons/LICENSE.md`; the About page credits the sets.
- Motion: overlays animate only in (Slint removes `if` elements at once): the drawer slides in, sheets rise a
  little, dialogs and the ⋮ menu fade and grow in, all with an `init`-driven `shown` 0 → 1. Every duration goes
  through `Theme.anim()`, which returns 0 when `Theme.motion` is off (Android's "Remove animations", read on start
  and resume by `Controller::apply_motion`; `FLAUSCH_NO_ANIMATIONS=1` on the desktop). UI tests turn motion off.
- No borders around cards and no hard shadows; layers differ by tone. Only floating elements (FAB, menus) get
  a soft Material elevation.
- Lists on the main tabs share their building blocks (`components.slint`): a leading column `ListMetrics.leading`
  wide (cover, `LeadingTile` with an icon or a size, or a swatch) so titles line up across tabs, title in
  `title_medium` and supporting lines in `body_medium`, `StateLayer` when pressed (never a swapped background), a
  chevron only on cards that open a page (not on those that open a sheet, like hooks), section titles as
  `SectionHeader` (the Material list subheader, also in the settings), collapsed sections behind a
  `CollapsibleHeader` (48 px), and the main action as an `ExtendedFab` that shrinks to its icon once the list scrolls
  (`expanded`). Touch targets are at least 48 px, also for swatches and segments.
- Edit and delete: what has its own page (project, folder, part, yarn line) keeps both in the page's ⋮ menu, and
  deleting asks inline above the page (`DeleteQuestion`, an `ask-delete` property); what has none (color, hook)
  opens its form on a tap, and the trash in the form asks inline in the form. The part's form (✎ on the project
  page) deletes too, so a part can go without becoming the active one.
- Logo: the wordmark "Flausch" in Montez, no picture. In Slint use `Wordmark` for the blue-pink-yellow gradient;
  it shows the generated `logo/flausch.svg`. `theme.slint` imports the font. The About
  page credits the font (Apache 2.0). If the pink changes, update `PINK` in `tools/logo.py` and run it. The
  launcher and store icons embroider the wordmark in blue, pink and yellow yarn on bulging white knitted fabric
  (`tools/knit.py`).
- Design window: Pixel 9a size, 412×924 logical px (1080×2424 at density 2.625). The AVD "flausch" uses the
  `pixel_9a` profile, "flausch-tablet" the `pixel_tablet` one (1280×800 logical px).
- Large screens (`Theme.column`, `rail-from`, `wide-from`, after Material 3's window size classes): The lists of the
  main tabs (projects, patterns, yarn, hooks) and the photos fill a grid over the whole width (Material 3 "feed":
  `ListMetrics.columns`/`card-width`, cards at least 320 px; `ProjectList` places its cards itself, so a dragged card
  moves across and down within its status group, and folder cards take drops by x and y). `App` puts the other
  pages in a centered column of at most 640 px (on a phone in landscape sheets keep to it, too; the Yarn/Hooks tabs as well);
  the PDF view, the photo viewer and the project screen from 840 px on take the whole width (`App.full-width`). From 600 px wide and
  480 px high the navigation bar becomes a rail at the left (`MainRail`, on the page's surface), like
  Android's `NavigationSuiteScaffold`: a phone in landscape keeps the bar. The rail (`MainRail` in `app.slint`, like
  Compose's `WideNavigationRail`: 96 px, tabs at the top below its header) has ☰ in its header instead of the top
  bar (`Adaptive.rail`); it expands the rail to 280 px beside the content (`Adaptive.rail-expanded`, not modal):
  ⇤, the tabs with their labels at the same height, then the drawer's pages (`DrawerPages`, shared with the
  drawer). It stays expanded on other tabs until ⇤; wide windows have no drawer (`App.drawer-to-rail`). The rail
  also stays beside the menu's pages and their sub-pages (`Store.menu-page`, `Controller::menu_depth`; glossary, settings, about …): no tab is
  selected then, the page is marked in the expanded rail and has no Back and a centered title like the tabs (sub-pages like the backup have Back), and another
  one takes its place (`Controller::open_page`), so Back returns to the tab. From 840 px the project screen shows two columns that scroll on their own: `ProjectMain` (pattern,
  time, photos) and `ProjectMore` (parts, yarn & hooks, notes). The PDF view puts the large counter beside the page
  in landscape, in the screen's color; on a tablet it is 360 px wide and as large as on the part screen, and the top bar
  spans both (`PdfPage.tablet`), on a phone it takes the whole height. Tests that check where the navigation bar is set a phone size (the test window is wider).
- `Rectangle` already has a (deprecated) `color` property, so name custom color properties differently
  (for example `tint`).
- Layouts ignore `x`/`y`. To center a child vertically in a `HorizontalLayout`, wrap it in
  `VerticalLayout { alignment: center; … }`.
- Use `content-*` instead of the deprecated `Flickable.viewport-*`.
- Callbacks set in Slint `init` fire during `App::new()`, before the Rust handlers are connected.
- `AboutSlint` follows `Palette`, not `Theme`, so `App` sets `Palette.color-scheme` from the appearance setting
  (remembering the system scheme). The Royalty-free license requires this attribution; don't remove it.

## Translations

- Write UI strings in English with `@tr("…")`. Bundled languages are English (source) and German
  (`lang/de/LC_MESSAGES/flausch.po`). The language setting calls `slint::select_bundled_translation`.
- `@tr` without an explicit context uses the **component name as msgctxt**. Update the `.po` file with
  `slint-tr-extractor` (`cargo install slint-tr-extractor`):

  ```sh
  find ui -name '*.slint' -not -path 'ui/material/*' | xargs slint-tr-extractor -o /tmp/flausch.pot
  msgmerge -U lang/de/LC_MESSAGES/flausch.po /tmp/flausch.pot   # then translate the new or fuzzy entries
  ```

  Without gettext installed, merge with Python's `polib` in a venv (`po.merge(pot)`, fill the empty or fuzzy
  entries, drop `po.obsolete_entries()`, save). Plural strings use `@tr("{n} part" | "{n} parts" % count)`.

- Every new string needs a German translation.

## Android gotchas

- **Don't call `AndroidApp::set_window_flags`** from UI callbacks. It deadlocks (ANR) because Slint holds the
  read lock during input dispatch. Keep-screen-on goes through `FlauschHelper.setKeepScreenOn` (`runOnUiThread`).
- **Back is delivered twice** since targetSdk 36 (OnBackInvokedCallback and the native KeyEvent). The
  `Controller::back()` method drops a second Back within 300 ms. Dialogs are closed in Rust. An unhandled Back on
  the project list finishes the activity.
- Slint leaves volume keys unhandled. `FlauschHelper.setVolumeKeys` wraps the window's `Window.Callback` in a
  Proxy that consumes them while enabled and calls `onVolumeKey` on the first key down.
- Tabs of the navigation bar and the counter buttons vibrate on touch down (`Store.tap-feedback` →
  `platform::tap_feedback` → `performHapticFeedback(VIRTUAL_KEY)`, no permission needed) while
  `Settings::haptics` is on (Settings → General); Android's own touch feedback setting applies on top.
- "Remove animations" (accessibility) and an animator duration scale of 0 (developer options) show up as
  `ValueAnimator.areAnimatorsEnabled()` = false (`FlauschHelper.animationsEnabled` → `platform::animations_enabled`).
- The status bar icon color follows `Theme.dark` (`Store.dark-changed` → `platform::set_dark_theme` →
  `FlauschHelper.setLightSystemBars`).
- Text input (new project, rename, part, notes) happens on full-screen `Sheet`s (top bar with Back and a small
  confirm pill), not in dialogs: on a phone a dialog doesn't fit above the keyboard in landscape (only wide windows show a `Sheet` as one). Pages and sheets are inset
  by `safe-area-insets`. `App` copies the on-screen keyboard height into the `Keyboard` global, and a sheet's fields scroll above
  the keyboard (Slint keeps the focused field in view).
- `Field.focus-input()` puts the cursor at the end instead of selecting everything: Gboard's Enter replaces a
  selection, which erased the name when jumping to the next field.
- The cursor should be a blinking bar; Android shows the handle (the drop below it) only after a tap into the
  text and hides it after a few seconds. Slint shows it after any tap, also when a field is focused from code, and
  keeps it. So `Field.focus-input()` calls `Store.hide-text-handles()` → `FlauschHelper.hideTextHandles`, which
  sends the unchanged text through Slint's `SlintAndroidJavaHelper.updateText` (Slint then forgets the tap) and
  calls `SlintInputView.hideCursor()`, at once and again after 150 ms (Slint registers the field with the input
  method only after `init`). A watcher in `FlauschHelper` (every 500 ms while the app is in front) hides the cursor
  handle after 4 s without a change, like Android. The handles are popup windows above the app, and Slint hides them
  only when the cursor leaves its own field; so a `Sheet` that scrolls calls `Store.clip-text-handles`
  (`FlauschHelper.clipTextHandles`), which hides them once the cursor leaves the visible fields. All of it goes through reflection: Slint's classes live in
  `dev.slint.android` since 1.19 (matched by simple name); check it after every Slint update.
- Rust `stderr` shows up in logcat under the tag `RustStdoutStderr`. ANR traces:
  `adb shell dumpsys dropbox --print data_app_anr`.
- Photos: the gallery is the system photo picker (`MediaStore.ACTION_PICK_IMAGES` on Android 13+, or 11/12 with
  the update; else `ACTION_OPEN_DOCUMENT` with `image/*`), the camera is `ACTION_IMAGE_CAPTURE`. cargo-apk can't
  declare a FileProvider, so the camera app writes into an entry of our own in MediaStore (`Pictures/Flausch`, no
  permission needed), which is deleted once the photo is copied; `camera-pending.txt` remembers it in case the app
  dies meanwhile. Java (`FlauschHelper.writePhoto`, `ImageDecoder`) turns the photo upright, scales it to at most
  2048 px and writes a JPEG (it also reads HEIC and WebP); Rust then only checks it. No CAMERA permission: declaring
  it would make `ACTION_IMAGE_CAPTURE` require it.
- After changing the Java helper, check the call signatures in `platform/android.rs` (jni 0.22: names and
  signatures go through `jni_str!` / `jni_sig!`, e.g. `jni_sig!("(Z)V")`; `onDocumentDone` is registered by hand).

## Accessibility (TalkBack)

Slint's Android backend has no accessibility support, so Flausch brings its own bridge:

- `src/a11y.rs` polls the element tree every 300 ms while any accessibility service is on, using
  `i-slint-backend-testing`'s `ElementHandle` API. It is pinned to the exact Slint version (`=1.19.x`); bump both
  together. The walk needs Slint debug info, so `build.rs` sets `with_debug_info` for Android.
- `FlauschHelper` exposes the nodes as virtual views through an `AccessibilityNodeProvider` on the NativeActivity
  content view; hover events (touch exploration) map to nodes. Actions (click, scroll = increment/decrement,
  set text) go back to Rust through `onA11yAction`.
- Android can't draw the focus frame over the native surface, so Java reports focus (`onA11yFocus`) and
  `App` draws it from `Store.a11y-focus` in `Theme.a11y-focus`.
- What the UI needs: `accessible-role` and `accessible-label` on every control (Text and Image nodes are folded
  into the label of the smallest control that contains them). Sheets and menus carry
  `accessible-id: "dialog"` so only they are exposed while they are open. Notices use `accessible-live-region` and are announced.
- Testing: `adb shell input` bypasses touch exploration. On the emulator, real touches go through the console:
  `adb emu event mouse X Y 0 1` (down) / `… 0 0` (up); hold ~1 s to explore, two quick taps to double tap.
  `uiautomator dump` shows the nodes (it pauses TalkBack, which is why the bridge checks
  `AccessibilityManager.isEnabled()` rather than touch exploration).

## Tests

- Unit tests live next to the code (`model.rs`, `storage.rs`, `pdf.rs`).
- `src/tests.rs` tests the controller: the real `App` on `i_slint_backend_testing::init_no_event_loop()`
  (per test thread, no window) with a `tempfile` data dir. It calls `Controller` methods and feeds worker
  results (`pdf_picked`, `pdf_rendered`, `backup_picked`, …) directly, because `invoke_from_event_loop` does
  nothing without an event loop. `mock_elapsed_time` fires timers such as the debounced save.
- `tests/ui.rs` is black-box: `flausch::start`/`stop`, then `ElementHandle::find_by_accessible_label` and
  `invoke_accessible_default_action`/`set_accessible_value`, the same labels TalkBack uses. New UI features
  should get a flow there; they need an `accessible-label` anyway. Call `settle()` after changes so `changed`
  handlers run and `if` elements appear. Elements scrolled out of view are
  not found; enlarge the window (`resize`) for long forms. Two Back presses within 300 ms count as one, so `go_back` waits.
- The element tree API needs Slint debug info, so `build.rs` always enables it.
- Never open a file dialog in tests (`pick_pdf`, `pick_photo`, `import_backup`, `export_backup`); feed
  `photo_picked` instead.

## Testing on the emulator

Develop and test on the emulator. The user's phone holds real data: use it only when the user asks (to install a
finished build or to reproduce a specific bug there). The `issue` skill ends by installing Flausch Dev there. On the phone, don't change device settings, don't touch
Flausch's data, make sure Flausch is in the foreground before sending input, and ask the user to unlock it if
needed.

```sh
make emulator                                   # separate terminal; AVD "flausch"
make apk TARGET=x86_64-linux-android
adb install -r target/debug/apk/flausch-dev.apk
adb shell am start -n io.github.ldrick.flausch.debug/android.app.NativeActivity
adb exec-out screencap -p > /tmp/screen.png     # 1080×2424 physical pixels
adb shell input tap X Y                         # physical pixels (logical px × 2.625 at density 420)
```

The AVD uses Quick Boot (start in about 4 s instead of a cold boot) and the host GPU (`hw.gpu.mode=host`). Don't
start it with `-no-snapshot-save`/`-no-snapshot`. Shut it down with SIGTERM/SIGINT (stopping the process, Ctrl+C) so
it saves the snapshot; a SIGKILL leaves the snapshot empty and the next start is a cold boot.

## Driving the desktop app (MCP)

Most UI changes can be checked on the desktop: `make run-mcp` builds with `--features slint/mcp` and starts
Slint's embedded MCP server at `http://127.0.0.1:8080/mcp` (`MCP_PORT=…` for another port). It lists the element
tree, finds elements by `accessible-label` (the same labels TalkBack and `tests/ui.rs` use), clicks, types,
scrolls and takes screenshots. With `SLINT_BACKEND=headless` it needs no window and renders at the design size
(412×924); `FLAUSCH_DATA_DIR` keeps the real data out of it. Run it in the background and call the tools with curl:

```sh
FLAUSCH_DATA_DIR=$(mktemp -d) SLINT_BACKEND=headless make run-mcp   # background; wait for "MCP server listening"
mcp() { curl -s -X POST http://127.0.0.1:8080/mcp -H 'Content-Type: application/json' \
  -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}"; }
W='{"index":"1","generation":"1"}'   # the window and its root element (from list_windows / get_window_properties)
mcp query_element_descendants "{\"elementHandle\":$W,\"queryStack\":[{\"matchDescendants\":true},{\"matchElementAccessibleLabel\":\"Yarn\"}]}"
mcp click_element '{"elementHandle":{"index":"2","generation":"1"}}'   # handle from the query
mcp take_screenshot "{\"windowHandle\":$W}"                            # base64 PNG in result.content[].data
```

`tools/list` shows all tools. Never build the feature into an APK: on Android the server needs the INTERNET
permission. Android-specific behavior (keyboard, Back, TalkBack, volume keys, PDF rendering) still needs the
emulator. Without MCP, `env -u WAYLAND_DISPLAY` forces X11 under Wayland so `import -window` can take screenshots;
synthetic clicks don't work there.

## Security

Don't let known security problems in; build new code and workflows this way from the start:

- Workflows: top-level `permissions: contents: read`, writes only on the job that needs them; actions pinned to a full
  commit SHA with a `# vX.Y.Z` comment (Dependabot updates them); `persist-credentials: false` on checkout unless the
  job pushes; inputs and event data go through `env:`, never `${{ … }}` inside `run:`; no `pull_request_target`.
- Secrets only as step-level `env` of the step that uses them, never in a job or step that runs build code (cargo
  build scripts and proc macros can read everything); a write token neither. The release key lives in the
  environment `release` (main only).
- Dependencies: `--locked`, cargo-deny clean, the 3-day cooldown (skip it only for a security fix).
- Untrusted input (backups, shared PDFs and photos, intents) is checked and size-limited before use: plain file
  names only, no paths from archives, limits on what is read, copied or decoded; a hostile file must not crash the
  app or stop a worker.
- No new permissions, exported components, network access or `unsafe` outside `platform/android.rs`.
- The CI job `zizmor` checks the workflows and `dependabot.yml` (config `.github/zizmor.yml`; locally
  `pipx run zizmor==<version in ci.yml> --offline --config .github/zizmor.yml .github/`). Fix what it finds; ignore a
  finding only where it is intended, with `# zizmor: ignore[<audit>]` and a comment why.

## Style

- Formatting follows `.editorconfig`: UTF-8, LF, a final newline, 4 spaces (2 for TOML and YAML). Rust uses
  `rustfmt`.
- Only add comments where something needs explaining.
- On Linux, `fontique` loads fontconfig at runtime (`fontconfig-dlopen`). Don't add dependencies that need
  system `-dev` packages or pkg-config. Our `fontique` must stay on the version Slint uses (Dependabot ignores it);
  bump it together with Slint.
- Local plans and notes go in `.scratch/` (gitignored).

## Workflow

`main` is protected by a ruleset: changes only through a pull request (squash merge), the checks `fmt, clippy, test`,
`cargo deny` and `zizmor` must pass, no force push. Release tags `v*` can't be moved or deleted.

- Don't commit unless asked. Never push to `main` directly: every change goes through a pull request.
- One PR per topic. Small follow-ups (review feedback, a related fix) go into the open PR, not a new one.
- Features and bugs get an issue, and their branch is named `<type>/<issue>-<short-name>` (e.g.
  `feat/16-project-status`) with `Closes #<issue>` in the PR body. Small chores need no issue (`<type>/<short-name>`).
- Don't wait for CI: `make check` and `make test` run the same checks locally. Push, answer the user and keep
  working; look at the CI result before a merge or at the next step, and only report it when it is red.
- Run long tasks (APK builds, icon renders, CI) in the background, so the user can ask questions meanwhile.
- PR titles follow [Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`, `docs:`,
  `chore:`, `refactor:`, `test:`, `ci:`), written in English and user-facing for `feat`/`fix`, because they end up
  in the changelog. PRs are squash merged, so the PR title becomes the commit message.
- CI must pass before a merge. Merge only when the user says so.
- Versions are bumped only in the release PR, never in feature PRs. The **Release** workflow keeps it up to date:
  every push to `main` runs `tools/release.py prepare` on top of `main` and force-pushes the PR
  `chore: release vX.Y.Z` (branch `release/next`), opening it once there is a `feat` or `fix` since the last tag.
  The next version follows those commits (breaking → major, `feat` → minor, `fix` → patch); the first release is
  1.0.0. To pick a version, run the workflow by hand (`gh workflow run release.yml -f version=X.Y.Z`); a
  higher version picked like that stays for later pushes while the release PR is open. The PR
  updates `version` and `version_code` in `Cargo.toml`, `Cargo.lock`, the F-Droid recipe, `CHANGELOG.md` and
  drafts the F-Droid changelogs `fastlane/metadata/android/{en-US,de-DE}/changelogs/<versionCode>.txt`.
- In the release PR, rewrite both changelogs for users (short, max. 500 characters, one point per line starting with `•`; the app
  shows them as a list) and translate the German one. Edits to these two files survive later pushes to `main`
  (`prepare --keep`): new features and fixes are appended, and the German one gets `TODO` again. Other edits in the
  PR are overwritten. The German changelog
  starts with `TODO` and `cargo test` fails until it doesn't. These texts are also the changelog in the app
  (☰ → Changelog, all releases up to the running build; `src/changes.rs`, embedded by `build.rs`).
- Merging the release PR runs three jobs: `draft` creates a draft release with the `CHANGELOG.md` section, `build`
  builds the APK with read-only access and no secrets (cargo-apk signs it with a throwaway key, like the F-Droid
  recipe), and `sign` (environment `release`, secrets `RELEASE_KEYSTORE`, base64, and `RELEASE_KEYSTORE_PASSWORD`)
  aligns and signs the unaligned APK exactly as cargo-apk would, attaches it and publishes the release, which
  creates the tag `vX.Y.Z`. `sign` also attests the APK's build provenance (`gh attestation verify flausch-X.Y.Z.apk
  -R ldrick/flausch`). Keep secrets and write tokens out of every step that runs build code. Releases are immutable once published, so nothing can be added or
  swapped later. If the build fails, the release stays a draft: fix it and run
  `gh workflow run release.yml -f attach=X.Y.Z`. F-Droid picks up the tag (see `fdroid/README.md`).
- When the user asks to implement an issue, follow the `issue` skill (`.github/skills/issue/SKILL.md`, linked in
  `.claude/skills`): branch, build with tests, translations and docs, check on the emulator, then install Flausch Dev
  on the user's phone so they can try it; commit and open the PR once they say so.
- When the user asks for a release, follow the `release` skill (`.github/skills/release/SKILL.md`, linked in
  `.claude/skills`): write the changelogs in the release PR, wait for CI, merge after the user agrees.
