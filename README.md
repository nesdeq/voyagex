# Voyagex: longform e-ink reader for the jailbroken Kindle Voyage

Voyagex turns a jailbroken **Kindle Voyage** into an offline **e-ink reader for longform magazine articles**. One static **Rust** binary takes the place of Amazon's interface: every morning it fetches new articles over Wi-Fi, sets them in justified, hyphenated pages on the 300 ppi e-paper display, and on request writes an **AI brief** of an article with your own OpenAI API key.

It is also **a base to fork**: a working architecture for your own software on a jailbroken Kindle, with this reader as the first thing built on it. [Make it yours](#fork-it).

<p align="center">
  <img src="docs/screenshots/kindle-voyage-front-page-classic-mac.png" width="32%" alt="Voyagex front page on a Kindle Voyage: a list of longform articles in the Classic Mac theme">
  <img src="docs/screenshots/kindle-voyage-article-book-theme.png" width="32%" alt="A longform article with its lead image on the Kindle Voyage e-ink display, Book theme">
  <img src="docs/screenshots/kindle-voyage-ai-brief.png" width="32%" alt="AI brief of a magazine article on a Kindle Voyage: thesis and points, Newspaper theme">
</p>

## Features

- **A daily edition.** At 06:30 the Kindle wakes itself, fetches what is new from Quanta Magazine, Nautilus, Noema, Aeon and n+1, and sleeps again. It keeps the whole article with its lead image, not the RSS excerpt.
- **An offline library.** Articles are Markdown files on the Kindle. Nothing is deleted, and the library copies to a computer over USB.
- **Book typography on e-paper.** Knuth and Plass line breaking, TeX hyphenation, five text sizes, 16-gray pictures.
- **Five themes.** Book, Newspaper, Terminal, Night (white on black) and Classic Mac.
- **AI briefs on request.** Thesis, points, evidence, what is contested, why it matters, and quotes checked word for word against the article.
- **Touch, page keys and frontlight.** The squeeze keys click, the light has a slider, each theme has its sleep screen.
- **A USB console.** Flash, screenshots, logs and a root shell from the computer with one tool, `cargo vx`.

## Screenshots

| Book | Newspaper | Terminal | Night | Classic Mac |
|---|---|---|---|---|
| ![Kindle Voyage article page, Book theme](docs/screenshots/kindle-voyage-article-book-theme.png) | ![Kindle Voyage article page, Newspaper theme with a drop capital](docs/screenshots/kindle-voyage-article-newspaper-theme.png) | ![Kindle Voyage article page, Terminal theme in a monospace face](docs/screenshots/kindle-voyage-article-terminal-theme.png) | ![Kindle Voyage article page in dark mode, Night theme](docs/screenshots/kindle-voyage-article-night-theme.png) | ![Kindle Voyage article page, Classic Mac theme with a window and a pixel font](docs/screenshots/kindle-voyage-article-classic-mac-theme.png) |

| Quick panel | Settings | Keyboard | Sleep screen |
|---|---|---|---|
| ![Quick panel with the Kindle's frontlight slider, clock, battery and Wi-Fi state](docs/screenshots/kindle-voyage-quick-panel-frontlight.png) | ![Voyagex settings on a Kindle Voyage](docs/screenshots/kindle-voyage-settings.png) | ![On-screen keyboard for a Wi-Fi passphrase on a Kindle Voyage](docs/screenshots/kindle-voyage-keyboard.png) | ![Kindle Voyage sleep screen in the Classic Mac theme](docs/screenshots/kindle-voyage-sleep-screen.png) |

<details>
<summary>Every page of the settings</summary>

| Theme | Text size | Briefs | Edition |
|---|---|---|---|
| ![Theme setting: Book, Newspaper, Terminal, Night, Classic Mac](docs/screenshots/kindle-voyage-settings-theme.png) | ![Text size setting from 9 to 14 points](docs/screenshots/kindle-voyage-settings-text-size.png) | ![AI brief settings: OpenAI model, effort and language](docs/screenshots/kindle-voyage-settings-ai-briefs.png) | ![Edition page: the last fetch, articles kept, fetch now](docs/screenshots/kindle-voyage-settings-edition.png) |

| Sources | Device | Power |
|---|---|---|
| ![Sources page: articles kept from each magazine](docs/screenshots/kindle-voyage-settings-sources.png) | ![Device page: battery, storage, clock, version](docs/screenshots/kindle-voyage-settings-device.png) | ![Power page: sleep, restart, power off, Amazon's interface](docs/screenshots/kindle-voyage-settings-power.png) |

</details>

The article and brief pages show filler text from `fixtures/`.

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

The first fetch takes everything the feeds list, about 200 articles in 11 minutes.

## Use

| Input | Does |
|---|---|
| tap an article | opens it where you left it |
| tap the right two thirds, the left third | next, previous page |
| squeeze the right side, the left side | next, previous page |
| swipe left, swipe right | next, previous page |
| tap the top band | what it says: `Settings` on the front page, `Back` elsewhere |
| tap `Brief` or `Text size` at the foot of an article | opens or writes the brief, sets the next size |
| swipe down from the top edge | light, clock, battery, Wi-Fi |
| swipe up | back |
| power key | sleep, wake |

| Command | Does |
|---|---|
| `cargo vx fetch` | fetches the edition now |
| `cargo vx export DIR` | copies the library to the computer |
| `cargo vx shot FILE.png` | takes a screenshot of the Kindle |
| `cargo vx log` | prints the log |
| `cargo vx sh COMMAND` | runs a command in the Kindle's shell |

All commands: [architecture.md](architecture.md#flash-and-control).

## Privacy and security

- The USB console is a root shell for whoever holds the cable. Wi-Fi passphrases and the OpenAI key lie on the Kindle as plain files.
- Wi-Fi is on only for a fetch, a brief, a scan, joining a network or listing the models.
- An article's text goes to OpenAI only when you tap `Write the brief`, with `store` set to `false`.

## Fork it

Voyagex is groundwork: an architecture that works, and one use case on top of it, the author's. Fork it and turn it into whatever you have in mind: your own feed reader, an ebook reader, a dashboard, a calendar, a writing machine, a game. The same goes for the device: it runs on the Voyage today, and can be ported to other jailbroken Kindles.

**Have your coding agent do it.** The repository gives it what it needs to work alone:

- [architecture.md](architecture.md) holds the hardware, the boot and the rules for every change. [design.md](design.md) is the specification of this reader: replace it with yours.
- Every decision and every screen is plain Rust in `crates/funcore`, tested on the computer without a Kindle. The `shot` example renders each screen as a PNG file the agent can look at.
- Over the USB cable the agent flashes, taps, swipes, presses keys, takes screenshots and reads the log: `cargo vx flash`, `tap`, `swipe`, `key`, `shot`, `log`.
- `scripts/gates.sh` tells whether a change holds, and `cargo vx flash` repairs a Kindle whose last build crashes.

| To change | Start at |
|---|---|
| magazines and feeds | `domain/sources.rs`, `domain/reader.rs` |
| briefs, or the AI provider | `domain/brief.rs` |
| themes and fonts | `ui/themes/`, `gfx/face.rs`, `scripts/fetchfonts.sh` |
| screens | `ui/screens/`, `ui/view.rs` |
| the whole app | `ui/view.rs`: it is told what happened and answers with what to do, and `crates/impshell` does it |
| the Kindle model | `crates/impshell`, `input/`, `device/`, and the table of the [device's interfaces](architecture.md#device) to find out anew |

`domain/`, `gfx/`, `input/` and `ui/` lie in `crates/funcore/src/`.

## FAQ

**Is this a finished product?** No. It is a base, with one use case that works on one Kindle Voyage. The rest is for forks.

**Does it run on a Kindle Paperwhite, Oasis or another model?** Not as it is, but it can be made to on a jailbroken one. The Voyage's own parts are the hardware layer: panel size, touch and key devices, frontlight, battery, Wi-Fi driver, boot job. Nobody has ported it yet.

**Can it read other magazines, blogs or RSS feeds?** Yes, with a small change: a source is the address of its feed and a rule for where its pages hold the article.

**Does it open EPUB or PDF ebooks?** Not as it is. Its pages are set from Markdown, so a fork would add a parser for the format. A ready ebook reader for jailbroken Kindles is [KOReader](https://github.com/koreader/koreader).

**Is every article sent to OpenAI?** No. The morning fetch sends nothing there. A brief is written when you tap `Write the brief`, and kept. Without a key everything else works.

**May I publish my fork?** Yes, with its source and under the same license, the GPL version 2 or later.

**How do I get Amazon's interface back?** `cargo vx stock`, or `Settings`, `Power`, `Kindle`. To remove the boot hook, copy `device/uninstall.sh` to the Kindle's USB drive as `RUNME.sh` and type `;log runme` into the search bar. The switch back has not been tested yet.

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
