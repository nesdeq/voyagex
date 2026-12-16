# Design

voyagex makes the Kindle Voyage a reader for longform from five magazines, two digests of what others publish, and three archives to browse. Once a day it fetches what is new over Wi-Fi, like a paper being delivered. Articles are read in pages; a brief of an article is written by an OpenAI model when asked for. Four themes dress one screen tree. Touch comes first, the page keys turn pages.

This document is the implementation spec. The platform under it (boot, console, flashing, device interfaces) is in [architecture.md](architecture.md), and every rule there holds here. Facts marked *checked* were read or run on 2026-12-15; what a first run on the device has to settle is collected under [To verify first](#to-verify-first).

## Sources

| Kind | Source | Feed or first list | Takes |
|---|---|---|---|
| Magazine | Quanta Magazine | `https://www.quantamagazine.org/feed/` | every item |
| Magazine | Nautilus | `https://nautil.us/feed/` | every item |
| Magazine | Noema | `https://www.noemamag.com/feed/` | every item |
| Magazine | Aeon | `https://aeon.co/feed.rss` | every item |
| Magazine | n+1 | `https://www.nplusonemag.com/feed/` | every item but notices: `/online-only/events/`, `/online-only/announcements/` |
| Digest | 3 Quarks Daily | `https://3quarksdaily.com/feed` | its own essays (category `Monday Magazine`), and of every other item the article its last link, `here`, leads to |
| Digest | Arts & Letters Daily | `https://www.aldaily.com/feed/` | the article each item links to |
| Archive | Hacker News | `https://news.ycombinator.com/` | what the reader picks: the article a story links to, or the thread of a story that is one |
| Archive | The Electric Typewriter | `https://tetw.org/menu` | what the reader picks |
| Archive | textfiles.com | `http://textfiles.com/directory.html` | what the reader picks |

A source is one value of `sources::Source`: its kind, its name, its feed, and where an item of the feed has its article. The kinds differ in how their articles come:

- A **magazine's** articles are its own, and all of them come. The headline, the author and the date are the feed item's.
- A **digest** points to articles of others; each is a *pick*. The article comes from the page of whoever published it, and is told by that page: its headline (Arts & Letters Daily's titles are what it says of an article), its author, its publication and its date. 3 Quarks Daily names the author and the publication in an item's first paragraph, `A. Writer in Time:`, which fills in what the page leaves out.
- An **archive** is browsed and delivers nothing by itself ([Screens](#screens)). Its lists are read by a parser of its own, under `domain/archive/`, into lines that are a piece or a further list, each with what the list tells: title, author, date, length, a description.

A source of a kind that is there is a new variant of `Source`.

**One article, one file.** An article is told by its address without the scheme, the `www.`, a closing slash and `utm_` trackers; a pick's by the address its page names as canonical. A pick whose article the library holds is not asked for again, nor is one whose page turns out to name a kept article. The article is then marked as picked, `via` the digest or the archive. It stands in one section of the front page: `Aggregators & Archives` where one of the archives brought it and no digest picked it, else `Magazines & Digests`. An article of one of the magazines is filed under that magazine, whoever picked it.

**A pick that does not come.** A page that refuses (a status from 400 to 499 but 408 and 429), that holds no article, or that says it has more than twice the words it gives (`wordcount` in its data) is remembered and not asked for again; the edition counts it as not readable. No teaser is kept, and nothing that refuses a program is worked around. *Seen:* of 32 publications the three sources point to, 25 answered a computer's request with the article, one with its beginning, and six refused; two of the six (Commonweal, Los Angeles Review of Books) answered the Kindle, The New York Times and The Wall Street Journal refused it too. *Measured on the Kindle:* of the two digests' first 30 items 19 became articles, 3 were in the library, and 8 gave none (two refusals, a teaser, films, a poem, pictures), in under a minute and 13 MB.

**Extraction.** For the pages of the five magazines `reader` knows the class of the element that holds the body and what inside it is dropped. On any other page the body is the innermost element that holds three quarters of the page's words in paragraphs (*measured:* 79 to 100 in a hundred on 27 pages of as many publications), and an article has at least 100 words (picture posts had up to 10, the shortest article 786). Dropped everywhere are pictures, asides, forms, tables and navigation; on pages at large also pull quotes, calls to subscribe, related links, authors' notes and what a page holds a second time for print. *Measured:* on 24 such pages 96 to 100 in a hundred of the text is what `trafilatura` finds. The lead image is the page's `og:image`.

**Author.** The first of these that names somebody: the feed or the list, the page's linked data, its `author` meta, a link under `/author/` or `/authors/` whose address ends in the name it shows, a block `By NAME` among the text's first five, the publication where the page names that as the author. Where none does, the reader is told `No byline`.

**Threads.** A thread of Hacker News is its first post, then every comment after the name of who wrote it, an answer as a quote.

**Plain text.** A page of type `text/plain`, and every text of textfiles.com, is read as written for a screen of fixed columns (code page 437 where it is not UTF-8). Lines that stand together are a paragraph where four in five of their breaks are only the line's length, three in four of their characters are letters and no more than one in five is set in columns; a line that stands in begins the next. Anything else, a table, a poem or a drawing, keeps its lines between Markdown fences, as does an article's `pre`.

## The edition

The Kindle wakes itself at **06:30 local time** (the alarm of `/dev/rtc0`), fetches, and sleeps again. The screen keeps what it showed. A Kindle that is awake at 06:30 fetches beside what is read, and tries again 600 s later while other work has the network. The same fetch runs from `Fetch now` in Settings, `Sources`, and from `vx fetch`. If the Kindle was off or without Wi-Fi at 06:30, the fetch runs at the next start or wake that finds the last edition (`state/edition`) older than the last 06:30. A fetch that ends while the front page shows brings its articles onto it, and one that brought any takes `Magazines & Digests` to its first page; the power key pressed while a fetch runs shows the sleep screen at once, and the Kindle suspends when the fetch is over.

One fetch, in order, one request at a time:

1. Wi-Fi up: join the known network that is in range ([Wi-Fi](#wi-fi)).
2. Clock: one SNTP exchange with `pool.ntp.org` sets the system clock and the RTC.
3. For each feed, the magazines' first: `GET` with the `ETag` and `Last-Modified` it last answered with; a 304 ends the feed. Each item whose `guid` is not known is an article to come.
4. For each article the library does not hold: fetch its page, extract it, fetch its lead image, write the image as it came and as the panel shows it ([Network](#network)), write the article ([Library](#library)).
5. Wi-Fi down: unload the module.

A request that never reached its server, the connection having failed before the request was sent whole, is sent once more: the first request after joining a network fails that way now and then. Any other request that fails is logged with its cause and leaves its article or feed for the next edition. A page that answers without an article in it (a video's, a piece behind a paywall) is remembered and not asked for again. A first fetch takes everything the feeds list.

*Measured on the Kindle:* the first fetch took the feeds' 245 items (200 of them n+1's), kept 213 articles with their images in 11 minutes and 362 MB, and peaked at 134 MB of memory; 32 pages held no article. A fetch that finds nothing new is one request a feed, and the three feeds that send an `ETag` answer it with 304. The alarm wakes the Kindle in the second before its time; it fetches under the sleep screen and suspends again.

Every request, whatever asks for it, is built by `http::request` and sends `User-Agent: Mozilla/5.0 (compatible; voyagex/VERSION)`, `Accept` (pages, feeds, text, JPEG and PNG), `Accept-Language: en,*;q=0.5` and `Accept-Encoding: gzip`. Redirects are followed, but never out of HTTPS.

## Library

Everything voyagex keeps lies under `voyagex/` on the userstore, as files a person can read. Each is written beside its place and renamed into it.

| Path | Holds |
|---|---|
| `library/SOURCE/DATE-SLUG.md` | an article: front matter, then Markdown |
| `library/SOURCE/DATE-SLUG.jpg`, `.png` or `.webp` | its lead image, as fetched |
| `library/SOURCE/DATE-SLUG.lead.png` | its lead image as the panel shows it: gray, no wider than the panel |
| `library/SOURCE/DATE-SLUG.brief.md` | its brief, once one was asked for |
| `state/index` | one line per article: path, date, source, title, author, words, position, brief or not, publication, key, when it was last opened (seconds of UTC, 0 for never) |
| `state/feeds` | per feed: `ETag`, `Last-Modified`, when it last answered, the `guid`s that are dealt with, its picks: the key of the article and that of the address the source gives for it |
| `state/edition` | the last fetch that reached a network: when it ended, the articles it kept, the requests that failed, the picks that are not readable |
| `state/archive/NAME` | a list of an archive that was looked at: a line each, with its group, title, author, address, `shelf` where it leads to a further list, date, length and description |
| `state/settings` | key and value lines |
| `secrets/openai`, `secrets/networks` | the API key; SSID and passphrase pairs |
| `fonts/`, `hyphen/` | baked font strikes and hyphenation patterns ([Typography](#typography)) |

`SOURCE` is the source's short name (`quanta`, `nautilus`, `noema`, `aeon`, `nplusone`, `3quarks`, `aldaily`, `tetw`, `textfiles`, `hackernews`), `DATE` the day the article came as `yyyy-mm-dd`: for a magazine the day it was published, for a digest the day of the pick, for an archive the day it was asked for. `SLUG` is the title in lower-case ASCII letters, digits and hyphens, cut at 80 characters.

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
publication: ...          only where it is not the source
image: 2026-12-14-slug.jpg
---

Paragraphs as Markdown: `##` headings, `>` quotes, `*emphasis*`, `**strong**`, lists, and between fences what keeps its own lines. Links keep their text and lose their address.
```

`state/index` is a cache of the files: at each start it takes in the article files it does not know, or whose key it does not, and drops the entries whose files are gone. The position in an article is a paragraph and a character in it, so that it holds across themes and text sizes; the index keeps it when the article is left, when the Kindle sleeps and when the session ends. An article is read once its last page has shown.

Nothing is ever deleted. The secrets are plain files; whoever holds the cable reads them through the console.

**Export.** `vx export DIR` copies the whole library to the computer, every article with its image and brief, skipping files that are there with the same size and checksum. *Measured:* 644 files of 364 MB take 5 min 20 s, a second run with nothing to copy 35 s.

## Briefs

A brief is made when the reader taps `Brief` on an article, and kept. It needs the OpenAI key and Wi-Fi; the request brings Wi-Fi up and takes it down again. The network does one thing at a time: while a fetch runs, the brief's page says so and asks for nothing. A brief that ends under the settings or the sleep screen is found by the reader once these are left.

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
├── Magazines & Digests     Continue reading, Latest
│   └── Article
│       └── Brief
└── Aggregators & Archives  Hacker News, The Electric Typewriter, textfiles.com; what was opened from them
    └── List                pieces and further lists
        └── Article
Menu                        over any screen: light, text size, the Kindle's state
└── Settings
    ├── Theme               Book, Newspaper, Terminal, Classic Mac
    ├── Sources             the last fetch, Fetch now; per source its articles
    ├── Briefs              model, effort, language
    ├── Wi-Fi               known networks; Join another (scan, keyboard); Forget
    └── Device              battery, storage, clock, version; Restart, Power off, Amazon's interface
```

Two things decide the tree. What comes by itself and what is looked for are two sections, one tap apart, and nothing stands in both. What is used often lies under the thumbs at the foot, what is used seldom at the top.

**The same everywhere.** The top band says where the reader is, and a tap on it opens the menu. The foot (`elements::Foot`) has `Back` on the left, the page in the middle and on the right the one thing the screen does, if it does one; the front page has its two sections there. `Back` leads to what the screen was opened over, as it was left: `View` keeps the open screens in a stack with the front page under all. An article looks the same in every list, painted by one function (`listing::article` into `menu::paint`):

| Line | Holds |
|---|---|
| first | publication and date; at the right how far it is read: `Unread`, `37 %` or `Finished` |
| title | in gray once the article is finished |
| last | author or `No byline`, word count, `brief` where there is one, who picked it (`via 3QD`); it breaks between two facts, and none is left out |
| rule | a bar as long as the part that is read |

**Front page.** The name of the paper in the theme's manner with the date, the rows of the section that is open, and at the foot both sections, each half the panel wide and at least 9 mm high, the open one inverted. Each keeps the page it was left at; a tap on the open one leads to its first page. Which is open is kept. The page's number stands beside the name of the last group on it, and a page that begins within a group names it again.

- `Magazines & Digests` has the article that was opened last and is not finished under `Continue reading`, then every other under `Latest`, by the date its row shows, the newest first; one without a date by the day it came.
- `Aggregators & Archives` has the three archives, each with a line of what it holds, then under `Opened from here, latest first` what the library keeps from them.

**Archives.** The Electric Typewriter's lists go by subject, author or publication; those of textfiles.com by section, with what the site says of each text. Hacker News opens at its top stories, each with its points and comments; `Lists` at the foot leads to the best ones, yesterday's front page, `Ask HN` and `Show HN`. A list's lines stand under the names of their groups, and `Back` leads to the list before at the page it was left at. A list is asked of the archive the first time and kept, `Refresh` asks anew, and one of Hacker News is asked for each time it is opened, the kept one standing in until the new one is there. What is no text is not listed: pictures, films, packed files, PDFs, advertisements for jobs.

A piece that is not in the library says `Online`; a tap fetches it, which its line tells with `Loading`, and opens it once it is there. One the library holds looks as in every list and is opened at once. Where a piece does not come its line says `Not readable`, and why.

**Article.** The first page carries the lead image at the column's width, the headline, the author, the date, the word count and who picked it; the text follows in pages. The top band holds the publication on the first page and the title on the others. The foot's word is `Brief`, and the rule over it a bar as long as the part that is read. A turn past the last page goes back.

**Brief.** The brief in pages of its own, `Brief` in the top band of each, in this order: thesis, points, evidence, contested, why it matters, quotes. A turn past its last page goes back to the article. Where none is kept, the page says what is sent where, and the foot's word is `Write brief`, or `Try again` after one that failed, with why; while the request runs, the page says so.

**Menu.** A tap on the top band of any screen, or a swipe down that begins within 9 mm of the top edge, opens it over the top of the screen: the frontlight, the text size, the clock, the battery with whether a cable is plugged in, Wi-Fi's state with what it does, and the way to the settings. The light's position f from 0 to 1 sets the brightness to 4095·f², so that even steps of the finger look like even steps of light. The text size has a step for each of the five, which a tap sets at once under the open menu. Both are kept. A swipe up or a tap below the menu closes it.

**Settings.** Pages of rows, each row with what stands for it now or, for a choice, a mark on the one taken. They open over what is shown, and `Back` from their first page leads to it. A choice is kept and shown at once; the strikes of a theme at a text size are read from the userstore when either is chosen. `Sources` says when the last fetch was, what it brought and what it could not read; a source that did not answer the last fetch says since when, and a tap on one shows its articles. What a page has the network do (a scan, the joining of a network, the list of models, a fetch) it says over its rows while that runs, and why it failed where it did; one piece of work runs at a time. `Forget` is on the page of a known network. `Amazon's interface` leads to a page that says what it does before it does it.

**Join another.** A scan, then the networks by strength. An open one is joined at once, one with a passphrase asks for it on the keyboard. The Kindle joins that network and no other, and knows it from then on if the network gave it an address; a refusal shows after 30 s.

**Keyboard.** QWERTY in four rows with shift for one letter, a second layer of digits and signs with a third of rarer signs behind it, delete, space and `join`, drawn in the theme's manner. It is the only place where anything is typed, and only a Wi-Fi passphrase is.

**Sleep.** A short press of the power key or, off the cable, 600 s without input (the idle time of Amazon's own power daemon) put the Kindle to sleep: the screen shows the theme's art, the light goes out, the alarm is set for the next edition, the Kindle suspends. The power key wakes it to the screen it left. The art is a full-screen picture each theme paints itself, with no content of the library in it. On the cable the Kindle does not sleep by itself, so that it charges with the console in reach. Where the kernel refuses the suspend, as it does on a computer's USB port, the Kindle dozes: the sleep screen stays and the light is out, the power key or the edition's time wakes it, and every 600 s it tries to suspend again.

## Input

| Input | In a list | In an article or brief | In the menu |
|---|---|---|---|
| tap | top band: the menu; foot: what its words say; a row: what it stands for | top band: the menu; foot: what its words say; right two thirds: next page; left third: previous page | sets the light or the text size, opens the settings; below it: closes it |
| swipe left, swipe right | next, previous page | next, previous page; past the last page: back | along the light or the text size: sets it |
| swipe down from the top edge | the menu | the menu | |
| swipe up | | | closes it |
| page keys: right side, left side | next, previous page | next, previous page; past the last page: back | |
| power key, short | sleep | sleep | sleep |

- A touch is the first contact of the panel's protocol B; further fingers are ignored.
- A touch that ends within 9 mm (106 px at 300 px per inch) of where it began is a tap; one that travels further is a swipe along the axis it travelled most. Nothing that is tapped is smaller than 9 mm.
- A tap that ends within 16 px of the left or right edge is dropped: a squeeze of a page key shows up as a touch that begins up to 35 px from the edge and ends within 5 px of it (measured). What a finger does while a page key is down is the squeeze's too, wherever it ends.
- The power key acts when it is let go.
- The press of the power key that woke the Kindle is no request to sleep: it is the one whose event time is not later than the moment the write to `/sys/power/state` returned (*checked* on two wakes).

## Themes

A theme is a `Look`: for each element one style value (faces and sizes, rules, margins, how a list line and a band are built, the ink and the ground) and its sleep art. Screens ask the look and never a theme's name.

| Theme | Text | Headlines and chrome | Manner |
|---|---|---|---|
| Book | a book serif, justified and hyphenated | the same serif | wide margins, hairline rules, almost no chrome |
| Newspaper | a newspaper serif, justified and hyphenated | a high-contrast display serif; a blackletter masthead with the date line | rules between items, a denser front page, a drop capital |
| Terminal | a monospace, ragged right | the same, inverse bands | a fixed grid |
| Classic Mac | a bitmap face of the 1980s desktop, ragged right, at whole multiples of its pixels | a bitmap system face; title bars with stripes, a menu bar, 1-bit patterns | windows on a desktop, rounded buttons |

The faces are open-licensed fonts fetched by `scripts/fetchfonts.sh` from their projects' repositories, each with its license file; a face without an open license is not used. All are under the SIL Open Font License 1.1: Literata (Book); Newsreader, Playfair Display and UnifrakturCook (Newspaper); IBM Plex Mono (Terminal, and fixed lines in the first three); Ark Pixel at 10 and 12 px, its monospaced cut for fixed lines, and Jersey 10 (Classic Mac). The art and every icon are drawn by the theme's own code and copy no existing artwork.

## Typography

- **Faces.** `vx fonts` rasterizes each face at each size a look uses into a strike: per glyph its advance, its offset and a 4-bit coverage bitmap (the panel shows 16 grays), plus the kerning pairs. The strikes are files in `fonts/`; funcore reads the format and never an outline. The rasterizer is a dependency of the host tool alone.
- **Sizes.** Text sets at 7, 8, 9, 10 or 11 pt, which the reader knows as Smallest, Small, Medium, Large and Largest; Medium is the default. At 300 px per inch a point is 300/72 px. Headlines, list titles and labels grow and shrink with the text, in every screen, and the margins of Book and Newspaper narrow as it grows; the masthead alone keeps its size, and is the front page's alone. A face drawn on squares is set only where a square is a whole number of pixels: Classic Mac's five sizes are Ark Pixel 12 at 2, Ark Pixel 10 at 3, 12 at 3, 10 at 4 and 12 at 4 pixels a square, with strong text set twice a square apart and emphasis underlined, as that desktop did. Only the strikes of the look and size in use are loaded.
- **Fixed lines** are set in the largest of three monospaced sizes, no larger than the text, that the article's widest line fits the screen in, up to 80 columns; they may run into the margins, and a line wider still goes on in the next.
- **Spacing.** A line of chrome is as high as five quarters of its em, for every face alike: the faces' own measures range from 0.74 to 1.18 em for the same letters.
- **Lines.** Justified themes break paragraphs by total fit (Knuth and Plass, with plain TeX's penalties and tolerance, but no greatest badness, so that of very loose lines the least loose is taken) with Liang's hyphenation from the TeX patterns for American English in `hyphen/`, fetched by `scripts/fetchhyphen.sh`; ragged themes break first-fit without hyphens. Newspaper's drop capital stands two lines high.
- **Pages.** An article is laid out for the look and size when it opens, into pages of whole lines: no heading as a page's last line, no single line of a paragraph alone at a page's top or foot where the paragraph has more than three. Where the picture and the headline leave the first page no room for a line, or for the two beside a drop capital, the text begins on the second. *Measured:* opening an article of 10000 words takes 0.45 s of processor time on the Kindle; one with its lead picture is on the panel 1.0 s after the tap, a turned page 0.8 s after.
- **Characters.** Latin with its accents, Vietnamese's too, Greek, the typographic punctuation, raised and lowered figures, arrows, the signs of formulas, box lines and blocks, each where the face has it; Latin and the punctuation are kerned. A character no strike holds shows as a box. A page that is not UTF-8 is read as Windows-1252, as old pages are written.

## The panel

funcore paints into a picture of 1072x1448 gray bytes and returns what changed and how it is to be shown; impshell copies those rows into the framebuffer and sends the update.

| What changed | Waveform | Update |
|---|---|---|
| a page of text | `REAGL`, which KOReader uses for page turns on this Kindle | the page's area |
| a page with a picture, a new screen, the sleep art, the wake | `GC16` | full |
| the menu as it comes and goes | `GC16` | full, its area |
| the other section, a page of a list or of the settings, what is typed | as a page of text | the page's area; the line typed into, with the keys where their layer changes |
| the slider | `DU` | its area |

A page turn is a partial update, which leaves a trace of the page before; the sixth in a row is a full `GC16`, which clears it. Six is KOReader's default, to be judged by looking at the panel ([To verify first](#to-verify-first)).

## Wi-Fi

voyagex drives Amazon's own tools, which are on the root filesystem: the driver module with the arguments Amazon's job gives it, `wpa_supplicant` (driver `nl80211`, as Amazon's job starts it) with a configuration written from `secrets/networks`, and `udhcpc` with `device/dhcp.sh`, which sets the address, the route and `/var/run/resolv.conf` (where `/etc/resolv.conf` points). The driver is ready once `wlan0` shows a hardware address of its own, the test of Amazon's scripts; voyagex waits 20 s for that, as they do. impshell talks to `wpa_supplicant` over its control socket: it attaches and waits up to 30 s for the event that says the link stands. For a scan it starts the supplicant without a network, asks for `SCAN` and then every 100 ms for `SCAN_RESULTS` until they list one, up to 30 s, for this supplicant has no event for a scan's end (its binary holds none); a scan takes about 6 s. funcore owns the configuration's text and the control messages. *Checked:* the Kindle joins a WPA2 network and takes a lease this way.

Leaving kills `wpa_supplicant`, takes `wlan0` down, unloads the module and then waits 1 s before anything else may use the network: the unload returns while the kernel still probes the emptied slot, and the driver must not be loaded into that ([architecture.md](architecture.md), Device).

Wi-Fi is up only while something is asked of the network: a fetch, a brief, a list or a piece of an archive, a scan, the joining of a network, the list of models. Networks are added from the computer with `vx wifi add SSID` (the passphrase is asked for there) or on the Kindle through `Join another`: a scan, a choice, the keyboard.

## Network

- **TLS:** rustls with the pure-Rust `rustls-rustcrypto` provider and the `webpki-roots` trust anchors, so that the build still needs no C toolchain. *Measured on the Kindle:* Wi-Fi up, the clock, ten requests over TLS and Wi-Fi down take about 9 s; an article's page and image, fetched, decoded and written, 2.7 s.
- **HTTP:** funcore builds requests and reads responses (status, headers, chunked bodies, redirects); impshell owns the socket and the TLS session. HTTP/1.1, one connection per request. An address is followed through at most 5 redirects, and a server that neither takes nor sends anything for 30 s, or sends 32 MiB, is given up. An address a digest or an archive gives as `http` is asked for over HTTPS, but for those of textfiles.com, which answers on port 80 alone (*checked* 2026-12-16).
- **Names:** the C library's resolver, by the address DHCP wrote.
- **Bodies:** funcore's own inflate for gzip bodies and PNG, its own JPEG decoder (baseline and progressive, the gray alone), PNG decoder (every colour type and depth, interlaced or not) and WebP decoder (the lossy kind, RFC 6386, the gray alone), its own readers of RSS, HTML, JSON and plain text.
- **Pictures:** a lead image is decoded once, when it is fetched: a JPEG at the smallest of an eighth, a quarter, a half or the whole of its size that is as wide as the panel, then scaled to the panel's width by the mean of the samples each pixel covers, and kept as a gray PNG beside the file it came from. An image of another kind is not kept; *seen:* of the first 239 articles two had one, both lossy WebP, one of them under a `.jpg` address. An article's first page scales the kept picture to its column, or to what the page leaves above the headline, and takes it to the panel's 16 grays by Bayer's ordered dither of 8 by 8.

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
| `codec` | `bytes`, `checksum` (CRC-32, Adler-32, `cksum`), `inflate`, `jpeg`, `png`, `webp`, `base64` |
| `gfx` | `picture` (the gray picture and its damage), `font` (strikes), `face` (the faces, their sizes and loaded strikes), `dither`, `scale` |
| `text` | `hyphen` (Liang), `breaks` (total fit, first fit), `set` (a paragraph into lines of runs), `pages` |
| `format` | `json`, `html`, `rss`, `markdown`, `plain` (files of plain text into Markdown) |
| `net` | `http`, `sntp`, `wpa` (configuration and control messages), `dhcp` (the lease `dhcp.sh` reports) |
| `input` | `evdev`, `touch` (protocol B to taps and swipes), `keys` |
| `domain` | `sources`, `reader` (the extractors), `library` (article files, the index), `work` (the steps and outcomes of work on the network), `archive` (the archives' lists, the request for one, and under it a parser for each archive), `edition` (a fetch of every feed or of one piece), `brief` (the prompt, the schema, the checks, a request, the models), `networks` (a scan, the joining of a network), `settings`, `power` |
| `ui` | `look` and `themes/`, `elements`, `screens/`, `keyboard`, `job` (the work the interface has run), `pages` (the pages of rows: the front page, the archives' lists, the settings, and what their rows ask for), `view` (composition) |
| `console`, `session` | as now |

The interface and each piece of work on the network are state machines in funcore that return their next step as an enum (`work::Step`: join, scan, sync the clock, get this URL, post this body, write this file, leave); impshell does the step and hands back its outcome. The interface asks for a `job::Job` (a fetch, a brief, a scan, a join, the models, a shelf, a piece), which names the files its work begins with and makes that `work::Work`; the worker runs it inside `work::Twice`, which sends an unsent request once more.

impshell: `sys`; `display`, `input`, `power` (suspend, alarm, battery, frontlight, governor), `storage`; `wifi`, `net` (sockets, TLS); `console`; `app` (the main loop and its threads); `main`. Threads: the main loop with the interface; one per input device; the console; one worker that runs a job, so that the interface never waits on the network.

Tests: every funcore module below `ui` has host tests of its formats, decisions and state machines; each extractor has a fixture page reduced to the source's structure, with no article's text in it; the picture decoders read files written by `scripts/testpictures.py`, each beside the gray another decoder or the script's own arithmetic gives it. The interface is checked by rendering screens to PNG on the host (`cargo run -p voyagex-funcore --example shot`) and on the device with `vx shot`.

## Build order

Each step ends in something the device shows or does.

1. `gfx`, strikes and `vx fonts`, `vx shot`: text in every face on the panel, seen from the computer.
2. `touch`, the input requests, `power`: taps and swipes logged, sleep and wake by the power key and by an alarm.
3. `breaks`, `hyphen`, `pages`, the looks, front page and article over fixture articles in `library/`: the reader, offline, in four themes.
4. Wi-Fi, TLS, HTTP, SNTP, `vx wifi`, `vx clock`: a feed fetched on the device.
5. `rss`, `html`, the extractors, `jpeg`, `png`, `edition`: a real edition, at 06:30 and on request.
6. `json`, `brief`, `vx key`: briefs.
7. The menu, the settings, the keyboard and `Join another`, `vx export`.

## To verify first

- **Waveforms.** How the `REAGL` page turns look on the panel, and whether a full update every six of them is the right count.
