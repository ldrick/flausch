<img src="logo/flausch.svg" width="200" alt="">

# Flausch

Row counter and pattern viewer for crocheting – simple, offline, free. *Flausch* is German for fluff (from
*flauschig*, fluffy), pronounced /flaʊʃ/: "fl", then "ow" as in *now*, then "sh".

## Features

**Projects and parts**

- Split a project into parts (e.g. head, ears, body), each with its own row counter and an optional row goal
- Row reminders per part ("row 12: insert safety eyes", "increase every 6 rows"), shown at the counter
- An optional stopwatch for each project, with a planned time
- Parts made several times (e.g. 4 legs) count each piece
- Project status (planned, in progress, paused, finished) and notes
- Photos of your progress and the finished piece, from the camera or the gallery
- Folders to organize your projects
- The project list shows the pattern cover, the current part and the total progress
- Search by project or part name, continue where you left off with one tap

**Patterns**

- Import PDF patterns; they are copied into the app and rendered on your device
- A pattern library with the PDF and the parts of every pattern, also for later; make a pattern again with fresh counters
- Count rows right in the pattern, switch parts there or enlarge the counter; each part remembers its place in the PDF
- Swipe to turn pages, zoom in with a double tap
- A movable reading line marks your row and remembers its position on every page
- Abbreviation table German / US / UK English (UK terms are one stitch taller), also from the pattern

**Made for crocheting**

- Large buttons for one-handed use that vibrate gently when tapped, counting with the volume keys, the screen stays on while you work
- Yarn stash: each yarn once with brand, fiber and skein size, hook sizes and notes, then its colors (name, number, swatch, notes) and the skeins left; search and brand filter
- Crochet hooks by size, with the US size added
- Yarn and hooks per project; it is planned from the stash (in skeins, grams or ounces) and used up when the project is finished
- Backup and restore of all data as a ZIP file, e.g. when you switch phones
- Light and dark mode, English and German, works with TalkBack
- Made for tablets, too: a navigation rail, the project in two columns and the counter beside the pattern in landscape

Flausch runs on Android 10 and newer. Website: [ldrick.github.io/flausch](https://ldrick.github.io/flausch/).

## Privacy

Flausch requests no permissions, has no internet access and collects no data. No account, no ads, no tracking.
Projects and PDFs stay on your device; only Android's own device backup (to your Google account, if you turned it
on) can include them, like the data of other apps.

## Install

Download the APK of the [latest release](https://github.com/ldrick/flausch/releases/latest) and open it on your
phone (allow installing from your browser or file manager once). To get updates automatically, add
`https://github.com/ldrick/flausch` to [Obtainium](https://github.com/ImranR98/Obtainium).

Flausch is coming to [F-Droid](https://f-droid.org): F-Droid only includes apps that have been maintained for more
than three months, so it will be submitted again in early 2027. The F-Droid build will be signed with the same key as
the GitHub releases, so you can switch to it later without losing your data.

## Support

I make Flausch on my own, in my spare time. If it helps you, you can buy me a coffee via
[GitHub Sponsors](https://github.com/sponsors/ldrick) or [Liberapay](https://liberapay.com/ldrick). Bugs and ideas
are welcome as [issues](https://github.com/ldrick/flausch/issues).

## Contributing

Flausch is written in Rust with the [Slint](https://slint.dev) UI toolkit. See [CONTRIBUTING.md](CONTRIBUTING.md)
for building and testing, and [`AGENTS.md`](AGENTS.md) for the architecture and conventions.

## License

Flausch is free software under the GNU General Public License v3.0 or later, see [LICENSE](LICENSE).

Slint is used under its Royalty-free License 2.0 (mobile apps allowed; requires an attribution, e.g. the
"Made with Slint" badge in the app or on its web page) – alternatively GPLv3.
