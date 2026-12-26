# Changelog

All notable changes to Flausch. The format follows [Keep a Changelog](https://keepachangelog.com), versions
follow [Semantic Versioning](https://semver.org). This file is written by `tools/release.py`.

## [2.2.0](https://github.com/ldrick/flausch/releases/tag/v2.2.0) - 2026-12-26

### Features

- Tablet layout with a navigation rail, grids and two columns ([#124](https://github.com/ldrick/flausch/pull/124))

## [2.1.0](https://github.com/ldrick/flausch/releases/tag/v2.1.0) - 2026-12-11

### Features

- Remember the place in the PDF per part ([#115](https://github.com/ldrick/flausch/pull/115))
- I18n ([#114](https://github.com/ldrick/flausch/pull/114))
- Row reminders for parts ([#113](https://github.com/ldrick/flausch/pull/113))
- Tabs for yarn and hooks ([#111](https://github.com/ldrick/flausch/pull/111))
- Simpler navigation bar with a materials tab ([#109](https://github.com/ldrick/flausch/pull/109))
- Pattern library and make a pattern again ([#107](https://github.com/ldrick/flausch/pull/107))
- Time tracking per project ([#90](https://github.com/ldrick/flausch/pull/90))

### Bug fixes

- Limits for shared files, picked files and backups ([#95](https://github.com/ldrick/flausch/pull/95))

## [2.0.0](https://github.com/ldrick/flausch/releases/tag/v2.0.0) - 2026-12-05

### Features

- Sensible limits for every input, and the row counter stops at the goal ([#85](https://github.com/ldrick/flausch/pull/85))
- No dialog windows, and the project page, counter and PDF view in the Material 3 look ([#82](https://github.com/ldrick/flausch/pull/82))
- Yarn, hooks, glossary and settings in the Material 3 look ([#79](https://github.com/ldrick/flausch/pull/79))
- Clearer project list ([#77](https://github.com/ldrick/flausch/pull/77))
- Refresh the logo and app colors ([#76](https://github.com/ldrick/flausch/pull/76))
- Clearer project page ([#73](https://github.com/ldrick/flausch/pull/73))
- Photos of your projects from the camera or the gallery ([#68](https://github.com/ldrick/flausch/pull/68))
- Search opens as a pill with a circular reveal, no lingering cursor handle ([#62](https://github.com/ldrick/flausch/pull/62))
- New folder and sort in a ⋮ menu of the project list ([#60](https://github.com/ldrick/flausch/pull/60))
- The project screen shows the first page of the pattern ([#59](https://github.com/ldrick/flausch/pull/59))
- Material icons, motion and haptic feedback ([#52](https://github.com/ldrick/flausch/pull/52))
- About pages in the drawer and a clear button for notes ([#47](https://github.com/ldrick/flausch/pull/47))
- Yarn is planned for projects and only used up when they are finished ([#46](https://github.com/ldrick/flausch/pull/46))
- Navigation bar and top bar with search ([#44](https://github.com/ldrick/flausch/pull/44))
- Softer Material 3 look ([#42](https://github.com/ldrick/flausch/pull/42))
- Yarn stash with yarn lines, colors, search and brand suggestions ([#40](https://github.com/ldrick/flausch/pull/40))
- Yarn and hooks per project ([#38](https://github.com/ldrick/flausch/pull/38))
- Tidier menu and settings ([#37](https://github.com/ldrick/flausch/pull/37))
- Crochet hooks ([#36](https://github.com/ldrick/flausch/pull/36))
- Yarn stash ([#34](https://github.com/ldrick/flausch/pull/34))
- Abbreviation table German / US / UK English ([#31](https://github.com/ldrick/flausch/pull/31))
- Folders for projects ([#30](https://github.com/ldrick/flausch/pull/30))
- Project website, linked in the settings ([#26](https://github.com/ldrick/flausch/pull/26))

### Bug fixes

- Yarn details wrap instead of being cut off ([#87](https://github.com/ldrick/flausch/pull/87))
- About page laid out like the donate page ([#64](https://github.com/ldrick/flausch/pull/64))
- New projects start as planned ([#58](https://github.com/ldrick/flausch/pull/58))
- Keep data from a newer version instead of overwriting it ([#57](https://github.com/ldrick/flausch/pull/57))

## [1.0.1](https://github.com/ldrick/flausch/releases/tag/v1.0.1) - 2026-11-18

Maintenance release.

## [1.0.0](https://github.com/ldrick/flausch/releases/tag/v1.0.0) - 2026-11-18

### Features

- New logo, "Flausch" lettering embroidered on knit
- Embroidered app icon with cat ears
- New pink color palette and knitted app icon
- Arrange projects by hand with drag and drop
- Sort the project list
- Changelog as a list, made with love in the Black Forest
- Donate page with GitHub Sponsors and Liberapay
- About pages with the changelog instead of a dialog on start
- Swipe left or right to turn the page in the PDF view
- Filter, group and search the project list by status
- Tapping a part opens the pattern; edit parts from the project
- Parts made several times, e.g. 4 legs
- Release workflow with release PR, changelog and What's new in the app
- Project status and notes, second counter, volume keys, open PDFs from other apps
- TalkBack support, F-Droid metadata and headless UI tests
- Export and import all data as a ZIP backup
- Movable reading line in the PDF view
- Project parts with own row counters, PDF covers and new logo
- Crochet MVP with projects, row counter and PDF patterns

### Bug fixes

- Usable in landscape: pages instead of dialogs ([#24](https://github.com/ldrick/flausch/pull/24))
- Smooth page turns and double tap zoom in the pattern view
- Make the text cursor visible in dark mode
- Show the field label above a filled-in value
- Reinitialize platform state when the activity is relaunched in a live process
