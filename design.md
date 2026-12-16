# Design

voyagex makes the Kindle Voyage a reader for longform from five publications. Once a day it fetches what is new over Wi-Fi, like a paper being delivered. Articles are read in pages; a brief of an article is written by an OpenAI model when asked for. Five themes dress one screen tree. Touch comes first, the page keys turn pages.

This document is the implementation spec. The platform under it (boot, console, flashing, device interfaces) is in [architecture.md](architecture.md), and every rule there holds here. Facts marked *checked* were read or run on 2026-12-15; what a first run on the device has to settle is collected under [To verify first](#to-verify-first).

## Sources

| Source | Feed | Takes |
|---|---|---|
| Quanta Magazine | `https://www.quantamagazine.org/feed/` | every item |
| Nautilus | `https://nautil.us/feed/` | every item |
| Noema | `https://www.noemamag.com/feed/` | every item |
| Aeon | `https://aeon.co/feed.rss` | every item |
| n+1 | `https://www.nplusonemag.com/feed/` | every item |

*Checked:* all five feeds answer 200 with RSS 2.0 items (`title`, `link`, `guid`, `pubDate`, `creator`, `description`). The article pages answer 200 with the text in the HTML (1000 to 3400 words in `<p>` elements) and an `og:image` (JPEG; PNG at n+1).

A source is one value of `sources::Source`: its name, its feed, and its extractor (which element of its pages holds the article's body, and what inside the body is dropped: ads, newsletter boxes, related links, captions, pull quotes). The headline, the author and the date are the feed item's; the lead image is the page's `og:image`. A sixth source is a new variant with its extractor and fixture.

## The edition

The Kindle wakes itself at **06:30 local time** (the alarm of `/dev/rtc0`), fetches, and sleeps again. The screen keeps what it showed. The same fetch runs from Settings, `Fetch now`, and from `vx fetch`. If the Kindle was off or without Wi-Fi at 06:30, the fetch runs at the next start or wake that finds the last edition (`state/edition`) older than the last 06:30. A fetch that ends while the front page shows brings its articles onto it; the power key pressed while a fetch runs shows the sleep screen at once, and the Kindle suspends when the fetch is over.

One fetch, in order, one request at a time:

1. Wi-Fi up: join the known network that is in range ([Wi-Fi](#wi-fi)).
2. Clock: one SNTP exchange with `pool.ntp.org` sets the system clock and the RTC.
3. For each feed: `GET` with the `ETag` and `Last-Modified` it last answered with; a 304 ends the feed. Each item whose `guid` is not known becomes an article.
4. For each new article: fetch its page, extract it, fetch its lead image, write the image as it came and as the panel shows it ([Network](#network)), write the article ([Library](#library)).
5. Wi-Fi down: unload the module.

A request that never reached its server, the connection having failed before the request was sent whole, is sent once more: the first request after joining a network fails that way now and then. Any other request that fails is logged with its cause and leaves its article or feed for the next edition. A page that answers without an article in it (a video's, a piece behind a paywall) is remembered and not asked for again. A first fetch takes everything the feeds list.

*Measured on the Kindle:* the first fetch took the feeds' 245 items (200 of them n+1's), kept 213 articles with their images in 11 minutes and 362 MB, and peaked at 134 MB of memory; 32 pages held no article. A fetch that finds nothing new is one request a feed, and the three feeds that send an `ETag` answer it with 304. The alarm wakes the Kindle in the second before its time; it fetches under the sleep screen and suspends again.

Requests send `User-Agent: voyagex/VERSION` and `Accept-Encoding: gzip`, and follow redirects within HTTPS.

## Library

Everything voyagex keeps lies under `voyagex/` on the userstore, as files a person can read. Each is written beside its place and renamed into it.

| Path | Holds |
|---|---|
| `library/SOURCE/DATE-SLUG.md` | an article: front matter, then Markdown |
| `library/SOURCE/DATE-SLUG.jpg` or `.png` | its lead image, as fetched |
| `library/SOURCE/DATE-SLUG.lead.png` | its lead image as the panel shows it: gray, no wider than the panel |
| `library/SOURCE/DATE-SLUG.brief.md` | its brief, once one was asked for |
| `state/index` | one line per article: path, date, source, title, author, words, position, brief or not |
| `state/feeds` | per feed: `ETag`, `Last-Modified`, when it last answered, the `guid`s whose articles are kept |
| `state/edition` | the last fetch that reached a network: when it ended, the articles it kept, the requests that failed |
| `state/settings` | key and value lines |
| `secrets/openai`, `secrets/networks` | the API key; SSID and passphrase pairs |
| `fonts/`, `hyphen/` | baked font strikes and hyphenation patterns ([Typography](#typography)) |

`SOURCE` is the source's short name (`quanta`, `nautilus`, `noema`, `aeon`, `nplusone`), `DATE` the publication date as `yyyy-mm-dd`, `SLUG` the title in lower-case ASCII letters, digits and hyphens, cut at 80 characters.

An article file:

```
---
title: ...
source: aeon
author: ...
published: 2026-12-14
url: https://...
guid: ...
words: 3420
image: 2026-12-14-slug.jpg
---

Paragraphs as Markdown: `##` headings, `>` quotes, `*emphasis*`, `**strong**`, lists. Links keep their text and lose their address.
```

`state/index` is a cache of the files: at each start it takes in the article files it does not know and drops the entries whose files are gone. The position in an article is a paragraph and a character in it, so that it holds across themes and text sizes; the index keeps it when the article is left, when the Kindle sleeps and when the session ends. An article is read once its last page has shown.

Nothing is ever deleted. The secrets are plain files; whoever holds the cable reads them through the console.

**Export.** `vx export DIR` copies the whole library to the computer, every article with its image and brief, skipping files that are there with the same size and checksum. *Measured:* 644 files of 364 MB take 5 min 20 s, a second run with nothing to copy 35 s.

## Briefs

A brief is made when the reader taps `Brief` on an article, and kept. It needs the OpenAI key and Wi-Fi; the request brings Wi-Fi up and takes it down again. The network does one thing at a time: while a fetch runs, the brief's page says so and asks for nothing.

*Checked against the API documentation:* `POST https://api.openai.com/v1/responses` with `Authorization: Bearer KEY`; body fields `model`, `instructions`, `input`, `reasoning: {effort}`, `max_output_tokens`, `store`, and `text: {format: {type: "json_schema", name, strict: true, schema}}` for an answer held to a schema, whose objects name every field in `required` and set `additionalProperties: false`. The answer's text is the `output_text` part of the `message` item in `output`, wherever it stands in that array; `status` is `incomplete` with `incomplete_details.reason` `max_output_tokens` where the limit cut it; `usage` holds `input_tokens`, `output_tokens` and `output_tokens_details.reasoning_tokens`. `GET /v1/models` lists `data[].id`. *Seen on the Kindle:* a refused request answers with its status and `error`, an object with a `message` or the message itself; a restricted key needs the scope `api.model.read` for the list and writes briefs without it.

The request:

| Field | Value |
|---|---|
| `model` | the setting; default `gpt-6.1-terra` |
| `reasoning.effort` | the setting; default `high` |
| `instructions` | the brief's prompt (a constant of `domain::brief`) with the language of the setting |
| `input` | the article: title, author, source, date, then its text |
| `text.format` | the schema below, strict |
| `max_output_tokens` | 25000, what the reasoning guide recommends reserving for reasoning and output |
| `store` | `false` |

The schema, one object:

| Field | Holds |
|---|---|
| `thesis` | the piece's claim in one sentence |
| `points` | the argument in four to six points |
| `evidence` | the facts, numbers and studies it rests on |
| `contested` | what is disputed, weak or left out |
| `matters` | why it matters, in two sentences |
| `quotes` | two or three passages, word for word |

The prompt asks for an analyst's brief for a reader who may not read the piece: plain declarative sentences, no praise, nothing that is not in the text. funcore drops a quote that does not occur in the article's text letter for letter, and writes the brief as Markdown with the model, the effort and the token counts of `usage` in its last line. OpenAI has 600 s to begin its answer, the time after which its own clients give a request up. A request that fails shows its cause on the brief's page with `Try again`: no key, no network, no answer, the HTTP status with the API's message, an answer cut by the limit, a refusal. A request that ends under the sleep screen lets the Kindle suspend; the wake shows the article, or why its brief is not there.

*Measured on the Kindle:* the brief of a piece of 400 words is on the panel about 26 s after the tap, Wi-Fi up and down included; the brief of one of 915 words took 1425 tokens in and 689 out, 158 of them thinking, and fills five pages.

**Models.** A tap on `Model` in Settings asks for the list and shows the ids that read `gpt-MAJOR[.MINOR]-NAME` with `MAJOR` 6 or more, newest version first; where the list does not come, the page says why and the model stays. Effort is one of `low`, `medium`, `high`, `xhigh`, `max`, the values the default model's page lists besides `none`; a model that refuses one answers with an error, which the brief's page shows. The brief's language is `English` or `German`, English by default.

## Screens

One tree, the same in every theme:

```
Front page
├── Article
│   └── Brief
└── Settings
    ├── Theme            Book, Newspaper, Terminal, Night, Classic Mac
    ├── Text size        five sizes
    ├── Wi-Fi            known networks; Join another (scan, keyboard); Forget
    ├── Briefs           model, effort, language
    ├── Edition          last fetch and what it brought; Fetch now
    ├── Sources          per source: articles kept, last fetch
    ├── Device           battery, storage, clock, version
    └── Power            Sleep, Restart, Power off, Kindle (Amazon's interface from then on)
Quick panel              over any screen
Keyboard                 over Wi-Fi's Join
```

**Front page.** One list of every article, newest first, in pages. A line holds the source and date, the title, the author and the word count, and its marks: unread, begun (with how far), read, has a brief. A tap opens the article at its position. The top band holds the name of the paper in the theme's manner, the date and the word `Settings`, and a tap on the band opens them; the bottom band holds the page of the list and the count of unread pieces.

**Article.** The first page carries the lead image at the column's width, the headline, the author, the source and the date; the text follows in pages. The top band holds the source and the word `Back`, and a tap on the band goes back to the front page, as a turn past the last page does. The bottom band holds `Brief`, the page of the article and `Text size`, each tap on which sets the next of the five sizes.

**Brief.** The brief in pages of its own, in this order: thesis, points, evidence, contested, why it matters, quotes. Its top band goes back to the article, as a turn past its last page does. Where none is kept, the page says what a tap on `Write the brief` will send where, and writes it; while the request runs, the page says so.

**Settings.** Pages of rows, each row with what stands for it now or, for a choice, a mark on the one taken. A tap on the top band or a swipe up goes one page back, from the first to the front page. A choice is kept and shown at once; a theme's strikes are read from the userstore when it is chosen. What a page has the network do (a scan, the joining of a network, the list of models, a fetch) it says over its rows while that runs, and why it failed where it did; one piece of work runs at a time. `Forget` is on the page of a known network. Power's `Kindle` leads to a page that says what it does before it does it.

**Join another.** A scan, then the networks by strength. An open one is joined at once, one with a passphrase asks for it on the keyboard. The Kindle joins that network and no other, and knows it from then on if the network gave it an address; a refusal shows after 30 s.

**Quick panel.** A swipe down that begins within 9 mm of the top edge opens it over any screen: the frontlight slider, the clock, the battery with whether a cable is plugged in, and Wi-Fi's state with what it does. The slider's position f from 0 to 1 sets the brightness to 4095·f², so that even steps of the finger look like even steps of light. The level is kept. A swipe up or a tap below the panel closes it.

**Keyboard.** QWERTY in four rows with shift for one letter, a second layer of digits and signs with a third of rarer signs behind it, delete, space and `join`, drawn in the theme's manner. It is the only place where anything is typed, and only a Wi-Fi passphrase is.

**Sleep.** A short press of the power key, `Sleep` in Settings or, off the cable, 600 s without input (the idle time of Amazon's own power daemon) put the Kindle to sleep: the screen shows the theme's art, the light goes out, the alarm is set for the next edition, the Kindle suspends. The power key wakes it to the screen it left. The art is a full-screen picture each theme paints itself, with no content of the library in it. On the cable the Kindle does not sleep by itself, so that it charges with the console in reach. Where the kernel refuses the suspend, as it does on a computer's USB port, the Kindle dozes: the sleep screen stays and the light is out, the power key or the edition's time wakes it, and every 600 s it tries to suspend again.

## Input

| Input | On the front page | In an article or brief | Elsewhere |
|---|---|---|---|
| tap | opens the line's article; top band: Settings | right two thirds: next page; left third: previous page; top band: back; a word of the bottom band: what it says | activates what it hits; top band: back |
| swipe left, swipe right | next, previous page of the list | next, previous page; past the last page: back to where the text was opened from | |
| swipe down from the top edge | the quick panel | the quick panel | the quick panel |
| swipe up | | back to the front page; from a brief, to its article | closes the panel or the keyboard, goes a page of the settings back |
| page keys: right side, left side | next, previous page of the list | next, previous page; past the last page: back to where the text was opened from | |
| power key, short | sleep | sleep | sleep |

- A touch is the first contact of the panel's protocol B; further fingers are ignored.
- A touch that ends within 9 mm (106 px at 300 px per inch) of where it began is a tap; one that travels further is a swipe along the axis it travelled most. Nothing that is tapped is smaller than 9 mm.
- A tap that ends within 16 px of the left or right edge is dropped: a squeeze of a page key shows up as a touch that begins up to 35 px from the edge and ends within 5 px of it (measured). What a finger does while a page key is down is the squeeze's too, wherever it ends.
- The power key acts when it is let go.
- The press of the power key that woke the Kindle is no request to sleep: it is the one whose event time is not later than the moment the write to `/sys/power/state` returned (*checked* on two wakes).

## Themes

A theme is a `Look`: for each element one style value (faces and sizes, rules, margins, how a list line and a band are built, black on white or white on black) and its sleep art. Screens ask the look and never a theme's name.

| Theme | Text | Headlines and chrome | Manner |
|---|---|---|---|
| Book | a book serif, justified and hyphenated | the same serif, small capitals for labels | wide margins, hairline rules, almost no chrome |
| Newspaper | a newspaper serif, justified and hyphenated | a high-contrast display serif; a blackletter masthead with the date line | rules between items, a denser front page, a drop capital |
| Terminal | a monospace, ragged right | the same, inverse bands, box-drawing lines | a fixed grid, `>` before the chosen line |
| Night | as Book | as Book | white on black |
| Classic Mac | a bitmap face of the 1980s desktop, ragged right, at whole multiples of its pixels | a bitmap system face; title bars with stripes, a menu bar, 1-bit patterns | windows with close boxes for Back, rounded buttons |

The faces are open-licensed fonts fetched by `scripts/fetchfonts.sh` from their projects' repositories, each with its license file; a face without an open license is not used. All are under the SIL Open Font License 1.1: Literata (Book, Night); Newsreader, Playfair Display and UnifrakturCook (Newspaper); IBM Plex Mono (Terminal); Ark Pixel at 10 and 12 px and Jersey 10 (Classic Mac). The art and every icon are drawn by the theme's own code and copy no existing artwork.

## Typography

- **Faces.** `vx fonts` rasterizes each face at each size a look uses into a strike: per glyph its advance, its offset and a 4-bit coverage bitmap (the panel shows 16 grays), plus the kerning pairs. The strikes are files in `fonts/`; funcore reads the format and never an outline. The rasterizer is a dependency of the host tool alone.
- **Sizes.** Text sets at 9, 10, 11, 12 or 14 pt, 10 by default; at 300 px per inch a point is 300/72 px. A face drawn on squares is set only where a square is a whole number of pixels (a pixel of a 72 px per inch screen is 4.17 of the panel's): Classic Mac's five sizes are Ark Pixel 12 at 3, Ark Pixel 10 at 4, 12 at 4, 10 at 5 and 12 at 5 pixels a square, with strong text set twice a square apart and emphasis underlined, as that desktop did. Headlines, list titles, labels and mastheads have one size each in a look and do not follow the text size.
- **Lines.** Justified themes break paragraphs by total fit (Knuth and Plass, with plain TeX's penalties and tolerance) with Liang's hyphenation from the TeX patterns for American English in `hyphen/`, fetched by `scripts/fetchhyphen.sh`; ragged themes break first-fit without hyphens. Newspaper's drop capital stands two lines high.
- **Pages.** An article is laid out for the look and size when it opens, into pages of whole lines: no heading as a page's last line, no single line of a paragraph alone at a page's top or foot where the paragraph has more than three. Where the picture and the headline leave the first page no room for a line, the text begins on the second. *Measured:* opening an article of 10000 words takes 0.45 s of processor time on the Kindle; one with its lead picture is on the panel 1.0 s after the tap, a turned page 0.8 s after.
- **Characters.** Latin with the typographic punctuation, dashes, quotes and accents the five sources print. A character no strike holds shows as a box.

## The panel

funcore paints into a picture of 1072x1448 gray bytes and returns what changed and how it is to be shown; impshell copies those rows into the framebuffer and sends the update.

| What changed | Waveform | Update |
|---|---|---|
| a page of text | `REAGL`, which KOReader uses for page turns on this Kindle; `GL16` in Night | the page's area |
| a page with a picture, a new screen, the sleep art, the wake | `GC16` | full |
| the quick panel as it comes and goes | `GC16` | full, its area |
| a page of the settings, what is typed | as a page of text | the page's area; the line typed into, with the keys where their layer changes |
| the slider | `DU` | its area |

A page turn is a partial update, which leaves a trace of the page before; the sixth in a row is a full `GC16`, which clears it. Six is KOReader's default, to be judged by looking at the panel ([To verify first](#to-verify-first)).

## Wi-Fi

voyagex drives Amazon's own tools, which are on the root filesystem: the driver module with the arguments Amazon's job gives it, `wpa_supplicant` (driver `nl80211`, as Amazon's job starts it) with a configuration written from `secrets/networks`, and `udhcpc` with `device/dhcp.sh`, which sets the address, the route and `/var/run/resolv.conf` (where `/etc/resolv.conf` points). The driver is ready once `wlan0` shows a hardware address of its own, the test of Amazon's scripts; voyagex waits 20 s for that, as they do. impshell talks to `wpa_supplicant` over its control socket: it attaches and waits up to 30 s for the event that says the link stands. For a scan it starts the supplicant without a network, asks for `SCAN` and then every 100 ms for `SCAN_RESULTS` until they list one, up to 30 s, for this supplicant has no event for a scan's end (its binary holds none); a scan takes about 6 s. funcore owns the configuration's text and the control messages. *Checked:* the Kindle joins a WPA2 network and takes a lease this way.

Leaving kills `wpa_supplicant`, takes `wlan0` down, unloads the module and then waits 1 s before anything else may use the network: the unload returns while the kernel still probes the emptied slot, and the driver must not be loaded into that ([architecture.md](architecture.md), Device).

Wi-Fi is up only during a fetch and a brief's request. Networks are added from the computer with `vx wifi add SSID` (the passphrase is asked for there) or on the Kindle through `Join another`: a scan, a choice, the keyboard.

## Network

- **TLS:** rustls with the pure-Rust `rustls-rustcrypto` provider and the `webpki-roots` trust anchors, so that the build still needs no C toolchain. *Measured on the Kindle:* Wi-Fi up, the clock, ten requests over TLS and Wi-Fi down take about 9 s; an article's page and image, fetched, decoded and written, 2.7 s.
- **HTTP:** funcore builds requests and reads responses (status, headers, chunked bodies, redirects); impshell owns the socket and the TLS session. HTTP/1.1, one connection per request. An address is followed through at most 5 redirects, and a server that neither takes nor sends anything for 30 s is given up.
- **Names:** the C library's resolver, by the address DHCP wrote.
- **Bodies:** funcore's own inflate for gzip bodies and PNG, its own JPEG decoder (baseline and progressive, the gray alone) and PNG decoder (every colour type and depth, interlaced or not), its own readers of RSS, HTML and JSON.
- **Pictures:** a lead image is decoded once, when it is fetched: a JPEG at the smallest of an eighth, a quarter, a half or the whole of its size that is as wide as the panel, then scaled to the panel's width by the mean of the samples each pixel covers, and kept as a gray PNG beside the file it came from. An image that is neither JPEG nor PNG is not kept. An article's first page scales the kept picture to its column, or to what the page leaves above the headline, and takes it to the panel's 16 grays by Bayer's ordered dither of 8 by 8.

## Power and time

- The CPU governor is `ondemand`, the mode Amazon's own configuration names; voyagex writes it at start.
- The Kindle suspends when it sleeps; nothing runs between a sleep and a wake but the alarm for the next edition.
- Below 4 % or 3460 mV, the limits of Amazon's boot, and off the cable, voyagex shows a low-battery picture and powers off. It looks at the battery at start, at each wake and after each input.
- The clocks hold UTC. Local time follows a POSIX TZ rule in `state/settings` (`CET-1CEST,M3.5.0,M10.5.0/3` for Central Europe), which `vx clock` reads from the computer's zone file and stores while it sets the Kindle's clocks.

## Console and vx

The console gains the requests the app answers itself; each is a `Request` variant with its line in funcore.

| Request | Does |
|---|---|
| `fetch` | starts an edition's fetch |
| `tap X Y`, `swipe X1 Y1 X2 Y2`, `key next\|previous\|power` | feeds the interface an input, as the panel or a key would |

| Command | Does |
|---|---|
| `vx shot FILE.png` | reads the framebuffer and writes it as a PNG |
| `vx tap`, `vx swipe`, `vx key`, `vx fetch` | send the requests above |
| `vx wifi add SSID`, `vx wifi list`, `vx wifi forget SSID` | edit `secrets/networks` |
| `vx key openai` | asks for the API key and stores it |
| `vx clock` | sets the Kindle's clocks and time zone rule to the computer's |
| `vx fonts` | bakes the strikes from the fetched fonts |
| `vx export DIR` | copies the library to the computer |
| `vx flash` | as now, and makes the Kindle's `fonts/` and `hyphen/` hold the computer's files and no others |

`vx shot` with the input requests lets a change to the interface be driven and looked at from the computer.

## Code

funcore's modules stand in layers, each importing only lower ones:

| Layer | Modules |
|---|---|
| `base` | `lines` (key and value files), `text` (slugs, word counts), `time` (dates, the TZ rule) |
| `codec` | `bytes`, `checksum` (CRC-32, Adler-32, `cksum`), `inflate`, `jpeg`, `png`, `base64` |
| `gfx` | `picture` (the gray picture and its damage), `font` (strikes), `face` (the faces, their sizes and loaded strikes), `dither`, `scale` |
| `text` | `hyphen` (Liang), `breaks` (total fit, first fit), `set` (a paragraph into lines of runs), `pages` |
| `format` | `json`, `html`, `rss`, `markdown` |
| `net` | `http`, `sntp`, `wpa` (configuration and control messages), `dhcp` (the lease `dhcp.sh` reports) |
| `input` | `evdev`, `touch` (protocol B to taps and swipes), `keys` |
| `domain` | `sources`, `reader` (the extractors), `library` (article files, the index), `work` (the steps and outcomes of work on the network), `edition` (a fetch), `brief` (the prompt, the schema, the checks, a request, the models), `networks` (a scan, the joining of a network), `settings`, `power` |
| `ui` | `look` and `themes/`, `elements`, `screens/`, `keyboard`, `job` (the work the interface has run), `settings` (the pages' rows and what they ask for), `view` (composition) |
| `console`, `session` | as now |

The interface and each piece of work on the network are state machines in funcore that return their next step as an enum (`work::Step`: join, scan, sync the clock, get this URL, post this body, write this file, leave); impshell does the step and hands back its outcome. The interface asks for a `job::Job` (a fetch, a brief, a scan, a join, the models), which names the files its work begins with and makes that `work::Work`; the worker runs it inside `work::Twice`, which sends an unsent request once more.

impshell: `sys`; `display`, `input`, `power` (suspend, alarm, battery, frontlight, governor), `storage`; `wifi`, `net` (sockets, TLS); `console`; `app` (the main loop and its threads); `main`. Threads: the main loop with the interface; one per input device; the console; one worker that runs a job, so that the interface never waits on the network.

Tests: every funcore module below `ui` has host tests of its formats, decisions and state machines; each extractor has a fixture page reduced to the source's structure, with no article's text in it; the picture decoders read files written by `scripts/testpictures.py`, each beside the gray another decoder or the script's own arithmetic gives it. The interface is checked by rendering screens to PNG on the host (`cargo run -p voyagex-funcore --example shot`) and on the device with `vx shot`.

## Build order

Each step ends in something the device shows or does.

1. `gfx`, strikes and `vx fonts`, `vx shot`: text in every face on the panel, seen from the computer.
2. `touch`, the input requests, `power`: taps and swipes logged, sleep and wake by the power key and by an alarm.
3. `breaks`, `hyphen`, `pages`, the looks, front page and article over fixture articles in `library/`: the reader, offline, in five themes.
4. Wi-Fi, TLS, HTTP, SNTP, `vx wifi`, `vx clock`: a feed fetched on the device.
5. `rss`, `html`, the extractors, `jpeg`, `png`, `edition`: a real edition, at 06:30 and on request.
6. `json`, `brief`, `vx key`: briefs.
7. Settings, the quick panel, the keyboard and `Join another`, `vx export`.

## To verify first

- **Waveforms.** How the `REAGL` page turns look on the panel, and whether a full update every six of them is the right count.
