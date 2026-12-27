# Voyagex: longform e-ink reader for the jailbroken Kindle Voyage

Voyagex turns a jailbroken **Kindle Voyage** into an offline **e-ink reader for longform magazine articles**. One static **Rust** binary takes the place of Amazon's interface: every morning it fetches new articles over Wi-Fi, sets them in justified, hyphenated pages on the 300 ppi e-paper display, and on request writes an **AI brief** of an article with your own OpenAI API key.

It is also **a base to fork**: a working architecture for your own software on a jailbroken Kindle, with this reader as the first thing built on it. [Make it yours](#fork-it).

<table>
  <tr><th width="25%">Front page</th><th width="25%">Hacker News</th><th width="25%">Article</th><th width="25%">AI brief</th></tr>
  <tr>
    <td><img src="docs/screenshots/kindle-voyage-front-page-newspaper-theme.png" alt="Voyagex front page on a Kindle Voyage: a list of longform articles with how far each is read"></td>
    <td><img src="docs/screenshots/kindle-voyage-hacker-news.png" alt="Hacker News on a Kindle Voyage: its stories as whole articles"></td>
    <td><img src="docs/screenshots/kindle-voyage-article-newspaper-theme.png" alt="A longform article with its lead image on the Kindle Voyage e-ink display"></td>
    <td><img src="docs/screenshots/kindle-voyage-ai-brief.png" alt="AI brief of a magazine article on a Kindle Voyage: thesis and points"></td>
  </tr>
</table>

## Features

- **A daily fetch.** At 06:30 the Kindle wakes itself, fetches what is new, and sleeps again. It keeps the whole article with its lead image, not the RSS excerpt.
- **Magazines & Digests come to you.** Quanta Magazine, Nautilus, Noema, Aeon and n+1, and what [3 Quarks Daily](https://3quarksdaily.com) and [Arts & Letters Daily](https://www.aldaily.com) pick from the rest of the web, the newest first. An article that several of them name is kept once.
- **Aggregators & Archives are there to browse.** The stories and threads of [Hacker News](https://news.ycombinator.com), the great essays of [The Electric Typewriter](https://tetw.org) and the bulletin board texts of [textfiles.com](http://textfiles.com). Open a list and it fills with the articles that can be read, each kept like any other.
- **Whole arXiv papers.** A link to a paper brings its full text with formulas, tables, figures and references, set for the e-ink page instead of shrunk from a PDF.
- **An offline library.** Articles are Markdown files on the Kindle. What you have opened stands first: the begun ones, each at the page you left it, then the finished ones in gray. `Hide` in an article takes it out of the lists; `Articles` in the menu hides or deletes many at once, by source and by what is read; a setting hides the finished ones every Monday morning. The library copies to a computer over USB.
- **Book typography on e-paper.** Knuth and Plass line breaking, TeX hyphenation, five text sizes that the whole interface follows, 16-gray pictures.
- **Seven themes.** Book, Newspaper, Terminal, Classic Mac, Swiss, Art Deco and Comic, each with its own typefaces and sleep screen.
- **AI briefs on request.** Thesis, points, evidence, what is contested, why it matters, and quotes checked word for word against the article.
- **Touch, page keys and frontlight.** The squeeze keys click, the light has a slider.
- **A USB console.** Flash, screenshots, logs and a root shell from the computer with one tool, `cargo vx`.

## Screenshots

The seven themes:

<table>
  <tr><th width="25%">Book</th><th width="25%">Newspaper</th><th width="25%">Terminal</th><th width="25%">Classic Mac</th></tr>
  <tr>
    <td><img src="docs/screenshots/kindle-voyage-front-page-book-theme.png" alt="Front page on a Kindle Voyage, Book theme"></td>
    <td><img src="docs/screenshots/kindle-voyage-front-page-newspaper-theme.png" alt="Front page on a Kindle Voyage, Newspaper theme with a blackletter masthead"></td>
    <td><img src="docs/screenshots/kindle-voyage-front-page-terminal-theme.png" alt="Front page on a Kindle Voyage, Terminal theme with black bands"></td>
    <td><img src="docs/screenshots/kindle-voyage-front-page-classic-mac-theme.png" alt="Front page on a Kindle Voyage, Classic Mac theme with a window and a pixel font"></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/kindle-voyage-article-book-theme.png" alt="Article on a Kindle Voyage, Book theme"></td>
    <td><img src="docs/screenshots/kindle-voyage-article-newspaper-theme.png" alt="Article on a Kindle Voyage, Newspaper theme with a drop capital"></td>
    <td><img src="docs/screenshots/kindle-voyage-article-terminal-theme.png" alt="Article on a Kindle Voyage, Terminal theme in a monospace face"></td>
    <td><img src="docs/screenshots/kindle-voyage-article-classic-mac-theme.png" alt="Article on a Kindle Voyage, Classic Mac theme"></td>
  </tr>
  <tr><th>Swiss</th><th>Art Deco</th><th>Comic</th><th>Sleep screens</th></tr>
  <tr>
    <td><img src="docs/screenshots/kindle-voyage-front-page-swiss-theme.png" alt="Front page on a Kindle Voyage, Swiss theme with a bold sans serif and black bars"></td>
    <td><img src="docs/screenshots/kindle-voyage-front-page-art-deco-theme.png" alt="Front page on a Kindle Voyage, Art Deco theme in a double frame with stepped corners"></td>
    <td><img src="docs/screenshots/kindle-voyage-front-page-comic-theme.png" alt="Front page on a Kindle Voyage, Comic theme with each article in a panel"></td>
    <td><img src="docs/screenshots/kindle-voyage-sleep-screen-art-deco-theme.png" alt="Kindle Voyage sleep screen of the Art Deco theme: a sun with its rays over the sea"></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/kindle-voyage-article-swiss-theme.png" alt="Article on a Kindle Voyage, Swiss theme"></td>
    <td><img src="docs/screenshots/kindle-voyage-article-art-deco-theme.png" alt="Article on a Kindle Voyage, Art Deco theme with a drop capital"></td>
    <td><img src="docs/screenshots/kindle-voyage-article-comic-theme.png" alt="Article on a Kindle Voyage, Comic theme in a hand-lettered face"></td>
    <td><img src="docs/screenshots/kindle-voyage-sleep-screen-comic-theme.png" alt="Kindle Voyage sleep screen of the Comic theme: a burst that snores"></td>
  </tr>
</table>

More screens, in the Newspaper theme:

<table>
  <tr><th width="25%">Aggregators & Archives</th><th width="25%">An archive</th><th width="25%">Old text with its table</th><th width="25%">Menu</th></tr>
  <tr>
    <td><img src="docs/screenshots/kindle-voyage-aggregators-archives.png" alt="Aggregators and archives on a Kindle Voyage: Hacker News, The Electric Typewriter, textfiles.com, and what was opened from them"></td>
    <td><img src="docs/screenshots/kindle-voyage-archive.png" alt="Browsing the sections of textfiles.com on a Kindle Voyage"></td>
    <td><img src="docs/screenshots/kindle-voyage-text-file.png" alt="A plain text file from a bulletin board with an 80-column table on a Kindle Voyage"></td>
    <td><img src="docs/screenshots/kindle-voyage-menu-frontlight.png" alt="Menu with the Kindle's frontlight slider, the text size, clock, battery and Wi-Fi state"></td>
  </tr>
  <tr><th>Articles</th><th>Filter</th><th>Keyboard</th><th>Sleep screen</th></tr>
  <tr>
    <td><img src="docs/screenshots/kindle-voyage-articles.png" alt="Articles ticked to be hidden or deleted on a Kindle Voyage"></td>
    <td><img src="docs/screenshots/kindle-voyage-articles-filter.png" alt="Filter of the articles: unread, finished, hidden or all, and their source"></td>
    <td><img src="docs/screenshots/kindle-voyage-keyboard.png" alt="On-screen keyboard for a Wi-Fi passphrase on a Kindle Voyage"></td>
    <td><img src="docs/screenshots/kindle-voyage-sleep-screen.png" alt="Kindle Voyage sleep screen"></td>
  </tr>
  <tr><th>Settings</th><th>Sources</th><th>Briefs</th><th>Device</th></tr>
  <tr>
    <td><img src="docs/screenshots/kindle-voyage-settings.png" alt="Voyagex settings on a Kindle Voyage"></td>
    <td><img src="docs/screenshots/kindle-voyage-settings-sources.png" alt="Sources page: what the last fetch could not read, and the articles of each source"></td>
    <td><img src="docs/screenshots/kindle-voyage-settings-ai-briefs.png" alt="AI brief settings: OpenAI model, effort and language"></td>
    <td><img src="docs/screenshots/kindle-voyage-settings-device.png" alt="Device page: battery, storage, clock, version, restart, power off, Amazon's interface"></td>
  </tr>
</table>

The pictures show filler text from `fixtures/`, drawn by the code that draws the Kindle's screen.

## Requirements

| | |
|---|---|
| E-reader | Kindle Voyage, firmware 5.13.6 (the only one tested). Other jailbroken Kindles need a [port](#fork-it) |
| Jailbreak | WatchThis and its hotfix: [firmware table](https://kindlemodding.gitbook.io/kindlemodding/jailbreak-software/watchthis-5.12.2.2-5.13.4-5.14.2), [guide](https://kindlemodding.org/jailbreaking/Legacy/WatchThis/). It factory-resets the Kindle |
| Computer | macOS with [rustup](https://rustup.rs), `curl` and `unzip`. Linux is untested |
| AI briefs | an [OpenAI API key](https://platform.openai.com/api-keys), optional |

The build needs no C toolchain, no VM and no Kindle SDK.

## Install

1. Jailbreak the Kindle and install the hotfix.
2. In this repository, fetch and bake the fonts and fetch the hyphenation patterns:
   ```
   scripts/fetchfonts.sh
   cargo vx fonts
   scripts/fetchhyphen.sh
   ```
3. Connect the Kindle as a USB drive, copy Voyagex to it, then eject it:
   ```
   cargo vx install /Volumes/Kindle
   ```
4. On the Kindle, type `;log runme` into the search bar. This installs `/etc/upstart/voyagex.conf` and restarts into Voyagex. Every boot starts it from then on.
5. With the cable still in, push the fonts and set the Kindle up:
   ```
   cargo vx flash
   cargo vx clock
   cargo vx wifi add SSID
   cargo vx key openai     # optional, for briefs
   cargo vx fetch
   ```

The first fetch takes everything the feeds list, about 230 articles in 12 minutes.

## Use

Every screen says at the top where you are, and what is happening where something is.

| Input | Does |
|---|---|
| tap the top, or swipe down from the top edge | the menu: `Fetch now` and `Stop`, light, text size, clock, battery, Wi-Fi, `Articles`, `Settings` |
| tap a word at the right under the title | what it says: `Refresh`, `Stop`, `Show`, `Write brief`, `Try again`, `Join one`, `Join another`, `Look again`, `Filter`, `Hide`, `Unhide`, `Delete`, `Keep` |
| tap `Show` in place of the date on the front page | the page with what has come since |
| tap a section's name at the foot of the front page | switches to it; to its first page where it is open |
| tap an article | opens it where you left it |
| tap the box before an article in `Articles` | ticks it, to be hidden or deleted |
| tap the right two thirds of an article, the left third | next, previous page |
| squeeze the right side, the left side | next, previous page |
| swipe left, swipe right | next, previous page |
| tap `Back` at the left of the foot | what you came from |
| tap `Home` next to it | the front page |
| tap a word at the right of the foot | `Hide`: takes the article out of the lists, `Unhide` takes that back; `Brief`: the article's brief; `Article`: back from the brief; `Lists`: the other lists of Hacker News; `Tick all`: every article of the filter |
| power key | sleep, wake |

| Command | Does |
|---|---|
| `cargo vx fetch` | fetches new articles now |
| `cargo vx export DIR` | copies the library to the computer |
| `cargo vx shot FILE.png` | takes a screenshot of the Kindle |
| `cargo vx log` | prints the log |
| `cargo vx sh COMMAND` | runs a command in the Kindle's shell |

All commands: [architecture.md](architecture.md#flash-and-control).

## Privacy and security

- The USB console is a root shell for whoever holds the cable. Wi-Fi passphrases and the OpenAI key lie on the Kindle as plain files.
- Wi-Fi is on only for a fetch, a brief, an archive, a scan, joining a network or listing the models.
- An open list of Hacker News or The Electric Typewriter downloads the pages it links to, so their sites see a request from you. `Stop` or leaving the list ends that.
- textfiles.com has no HTTPS, so its lists and texts come in the clear, as does a page whose `http` address names a port of its own. Everything else comes over HTTPS.
- An article's text goes to OpenAI only when you tap `Write brief`, with `store` set to `false`.

## Fork it

Voyagex is groundwork: an architecture that works, and one use case on top of it, the author's. Fork it and turn it into whatever you have in mind: your own feed reader, an ebook reader, a dashboard, a calendar, a writing machine, a game. The same goes for the device: it runs on the Voyage today, and can be ported to other jailbroken Kindles.

**Have your coding agent do it.** The repository gives it what it needs to work alone:

- [architecture.md](architecture.md) holds the hardware, the boot and the rules for every change. [design.md](design.md) is the specification of this reader: replace it with yours.
- Every decision and every screen is plain Rust in `crates/funcore`, tested on the computer without a Kindle. The `shot` example renders each screen as a PNG file the agent can look at.
- Over the USB cable the agent flashes, taps, swipes, presses keys, takes screenshots and reads the log: `cargo vx flash`, `tap`, `swipe`, `key`, `shot`, `log`.
- `scripts/gates.sh` tells whether a change holds, and `cargo vx flash` repairs a Kindle whose last build crashes.

| To change | Start at |
|---|---|
| magazines, digests and feeds | `domain/sources.rs`, `domain/reader.rs`; the archives: `domain/archive/` |
| briefs, or the AI provider | `domain/brief.rs` |
| themes and fonts | `ui/themes/`, `gfx/face.rs`, `scripts/fetchfonts.sh` |
| screens | `ui/pages.rs` (what every list holds), `ui/screens/`, `ui/view.rs` |
| the whole app | `ui/view.rs`: it is told what happened and answers with what to do, and `crates/impshell` does it |
| the Kindle model | `crates/impshell`, `input/`, `device/`, and the table of the [device's interfaces](architecture.md#device) to find out anew |

`domain/`, `gfx/`, `input/` and `ui/` lie in `crates/funcore/src/`.

## FAQ

**Is this a finished product?** No. It is a base, with one use case that works on one Kindle Voyage. The rest is for forks.

**Does it run on a Kindle Paperwhite, Oasis or another model?** Not as it is, but it can be made to on a jailbroken one. The Voyage's own parts are the hardware layer: panel size, touch and key devices, frontlight, battery, Wi-Fi driver, boot job. Nobody has ported it yet.

**Can it read other magazines, blogs or RSS feeds?** Yes, with a small change: a source is its name, its kind and the address of its feed. The article is found on most pages without a rule of its own.

**Does it read articles behind a paywall?** No. A page that refuses the Kindle or gives only a teaser is skipped, and `Settings`, `Sources` counts it as not readable.

**Does it read arXiv papers?** Yes, from arXiv's web version of a paper, not from the PDF. A paper that has no web version does not appear.

**Does it open EPUB or PDF ebooks?** Not as it is. Its pages are set from Markdown, so a fork would add a parser for the format. A ready ebook reader for jailbroken Kindles is [KOReader](https://github.com/koreader/koreader).

**Is every article sent to OpenAI?** No. The morning fetch sends nothing there. A brief is written when you tap `Write brief`, and kept. Without a key everything else works.

**May I publish my fork?** Yes, with its source and under the same license, the GPL version 2 or later.

**How do I get Amazon's interface back?** `cargo vx stock`, or `Settings`, `Device`, `Amazon's interface`. To remove the boot hook, copy `device/uninstall.sh` to the Kindle's USB drive as `RUNME.sh` and type `;log runme` into the search bar. The switch back has not been tested yet.

**What if it crashes?** A rescue shell takes over on the same USB console, and `cargo vx flash` repairs it. Other failures and their ways out: [architecture.md](architecture.md#flash-and-control).

## Development

```
scripts/gates.sh                                                    # tests, clippy, format, device build
cargo run --release -p voyagex-funcore --example shot -- DIRECTORY  # every screen in every theme, as PNG files
```

- [architecture.md](architecture.md): the Kindle Voyage's hardware interfaces, the boot, the console, flashing
- [design.md](design.md): the reader's specification

## License

[GNU General Public License, version 2](LICENSE) or, at your option, any later version. The fonts and hyphenation patterns the scripts download come with their own licenses.

Kindle is a trademark of Amazon. Voyagex is not affiliated with Amazon, OpenAI or the magazines.
