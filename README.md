# magpie

[简体中文](README.zh-CN.md) · [Feature tour](https://dfine.tech/magpie/)

magpie is an open-source desktop search tool and app launcher. Press `Alt+Space` and type: it finds your files, apps, starred GitHub repositories, bookmarks, browser history and anything you copied. Indexing and search run on your computer.

<p align="center">
  <a href="https://github.com/newdee/magpie/releases/download/v0.6.14/magpie-demo.mp4">
    <img src="docs/img/magpie-demo.gif" width="640" alt="Demo of magpie search, OCR for images and videos, and search box commands"></a>
  <br>
  <sub><a href="https://github.com/newdee/magpie/releases/download/v0.6.14/magpie-demo.mp4">Full demo with sound</a> · 60s · 2.3 MB</sub>
</p>

## What it searches

`Tab` switches between the tabs. `Shift+Tab` changes the scope or sort inside a tab.

| Tab | What you find | Highlights |
|---|---|---|
| **Local** | Files in the folders you add, installed apps | Full text, images by description, video scenes, OCR, Recycle Bin |
| **Stars** | Repositories you starred on GitHub | Full README search |
| **Web** | Bookmarks and history from your browsers | Chromium and Firefox families, all profiles |
| **Clipboard** | Text and images you copied | Secrets masked, images searchable by description |

The search box also runs commands: arithmetic, unit and time-zone conversion, dates, JSON, hashes, timers, volume, system settings and more. See [Commands in the search box](#commands-in-the-search-box).

## Install

Download from [GitHub Releases](https://github.com/newdee/magpie/releases):

- **Windows:** NSIS installer.
- **macOS:** DMG for Apple Silicon. Signed with a Developer ID and notarized since v0.1.24. Folder permissions carry over when you update.
- **Linux:** AppImage, DEB or RPM. Needs Ubuntu 22.04 or later, or another distribution with glibc 2.35 or later. Microsoft's ONNX Runtime is included.

On macOS you can also use Homebrew. Homebrew 6 asks you to trust a third-party tap the first time:

```sh
brew tap newdee/tap
brew trust --tap newdee/tap
brew install --cask newdee/tap/magpie
```

Upgrade with `brew upgrade newdee/tap/magpie`, or all casks with `brew upgrade --greedy`. Do not use `brew upgrade magpie`: Homebrew has a different app under that name and can replace this one with it. magpie can also update itself.

## First steps

1. Open magpie from the tray or menu bar, or press `Alt+Space`.
2. Add the folders you want to search under Settings → Local Files.
3. Optional: connect GitHub for Stars, and turn on clipboard history for Clipboard.
4. Select a result with the arrow keys. Press `→` to preview it, `Enter` for its default action, `Ctrl+K` for more actions.

**Semantic search.** On first launch, magpie asks whether to turn it on.

- On: the text model (about 500 MB) downloads once. Keyword search works during the download. The image model (about 200 MB) downloads when the first image, video or copied image is indexed.
- Off: keyword matching only, and videos are listed by filename.
- Change it under Settings → General. To free memory (about 0.8 GB on Windows), pause the models there or from the tray. Keyword search continues until you resume or restart.
- Installs from before this option existed keep semantic search on when they upgrade.

<p align="center"><img src="docs/img/palette-local.png" width="760" alt="Local search showing an app and highlighted text matches"></p>

<table>
  <tr>
    <td><img src="docs/img/palette-stars.png" alt="searching GitHub stars"><br><sub>GitHub stars with full-README search, sorted and dated</sub></td>
    <td><img src="docs/img/web-badges.png" alt="bookmarks and history searched together"><br><sub>Bookmarks and browser history in one Web tab</sub></td>
  </tr>
  <tr>
    <td><img src="docs/img/clipboard.png" alt="clipboard history"><br><sub>Clipboard history: copy back, multi-select, delete</sub></td>
    <td><img src="docs/img/image-similarity.png" alt="image-to-image search with similarity percentages"><br><sub>Drop in an image and similar files rank with percentages</sub></td>
  </tr></table>

## Local files

magpie scans only the folders you add. Filenames are always searchable. What else it reads depends on the file type.

| Type | What is searchable |
|---|---|
| Text and code | Full text of about 80 formats, up to the size limit (4, 16 or 64 MB, or unlimited). |
| Word, Excel, PowerPoint | Full text of `docx`, `xlsx`, `pptx`. |
| PDF | Full text, parsed with [pdf-inspector](https://github.com/firecrawl/pdf-inspector). Scanned pages need OCR and its Scanned PDFs option. |
| ZIP | The names of the files inside. Works for password-protected archives whose names are visible, and for Chinese names from Windows' ZIP tool. The preview lists the contents and scrolls to the match. |
| Images | Describe the picture ("sunset over the sea", in many languages), or drop, paste or pick an image to find similar ones. Uses SigLIP 2. |
| Videos | Scenes, when shot search is on. See [Videos](#videos). |
| Text in images and videos | Chinese and English, when OCR is on. See [OCR](#ocr). |
| Anything else | Filename only. |

### Scopes and filters

`Shift+Tab` or the scope buttons cycle through: all, text, images, videos, folders, Recycle Bin (Trash on macOS).

Add filters to the keywords:

| Filter | Examples |
|---|---|
| Extension | `ext:pdf`, `.md` |
| Size | `>10mb`, `<500kb` |
| Modified within | `7d`, `2w`, `3m`, `1y` |
| Folder | `in:projects` |

For example, `invoice ext:pdf 30d` finds PDF invoices changed in the last 30 days.

The **Folders** scope lists folders that contain indexed files, with their file counts. The preview shows the newest files and `Enter` opens the folder. Names match by prefix, word start, initials, substring or pinyin. Every word of a multiword query must match.

### Recycle Bin

The Recycle Bin scope finds deleted files and folders by name or by the folder they came from. Each row shows the original location, deletion time, type and size. The bin is read when you search it, never indexed.

- `Enter` puts the item back. If the name is taken, it comes back as "name (2)", and the notice says where it went.
- `Ctrl+K` can put it back into another folder, show the bin, copy the original path, or delete it permanently (press `Enter` twice).
- In the "all" scope, the last row says how many bin items also match. `Enter` on it opens the bin scope.

<details>
<summary>macOS details</summary>

- Reading the Trash needs Full Disk Access. The scope shows how to allow it.
- Items that magpie moves to the Trash keep a note of where they came from. For items deleted elsewhere, Finder records the location a little later, so an item deleted a moment ago can show "Original location unknown". `Enter` then asks for a folder.
- The Trashes of external disks are read only in this scope, not for the hint in "all".
- FAT and exFAT disks do not record when an item entered the Trash. Items there show no deletion time and "Original location unknown".

</details>

### Videos

With shot search on, magpie samples frames at 2 fps, detects scene changes in Rust with histograms, and embeds representative frames with SigLIP. In the Videos scope, filename matches and scene matches share one list. A scene result shows a thumbnail and a time range such as `3:24 – 3:42`. With VLC, mpv, PotPlayer or MPC as your default player, `Enter` starts playback there.

magpie uses a system ffmpeg when it finds one. Otherwise it downloads a static build from its own GitHub releases. Settings shows the ffmpeg status and lets you turn off shot search or limit decoding threads and hardware acceleration. A video preview shows its shots, or one frame while indexing is pending if ffmpeg is already installed. Opening a preview never downloads ffmpeg. [ffmpeg sources and GPL builds](https://ffmpeg.org/download.html) (gyan.dev, evermeet.cx and johnvansickle.com).

### OCR

Turn on Image text (OCR) in Settings to search Chinese and English text in images and video scenes: subtitles, slides, code on screen. Choose PP-OCRv4 (about 15 MB) or PP-OCRv6 small (about 30 MB). OCR and its Scanned PDFs option are off by default.

On a PDF result, `Ctrl+K` can copy or save it as Markdown in page order, with headings, lists and tables. Saving defaults to the PDF's folder. Scanned pages are recognized when OCR is on and marked when it is off.

### Which files are indexed

- magpie scans the added folders recursively. It respects `.gitignore` even outside Git repositories, skips hidden files and keeps symlinks inside the selected folders. Duplicate and nested folders are rejected.
- **Add common places** lists Downloads, Desktop, screenshots and, on Windows, files received in WeChat and QQ, with file counts. Only the ones you tick are added.
- Linked Git worktrees are skipped when their main checkout is already indexed. A worktree that is the only indexed copy is included. You can turn this rule off.
- Folders on a network share or a mapped network drive are indexed like local ones.

### Keeping the index current

- The file watcher reindexes changed paths within seconds.
- Startup, manual refresh and the periodic full scan pick up additions, edits and removals. The full scan runs every 30 minutes by default. Change the interval, or press Rescan now.
- If a scan cannot open a folder (a share offline, a drive not connected), its files stay in the index and Settings marks the folder Unreachable. The next scan after it is back updates it.
- Removing a folder clears its files, search entries and vectors. Each folder can be rebuilt from scratch.

## Apps

Installed apps appear first in Local, with their icons and an App badge. Type a prefix, part of the name, a word start or initials: `vsc` finds Visual Studio Code. Camel-case words count as initials (`mac` for MyMacCleaner, `mt` for MacTap). `Enter` launches.

| Platform | Where apps come from |
|---|---|
| Windows | The Start menu, including built-in Store apps such as Notepad, Calculator, Paint, Terminal and Settings. Built-in apps match English and Chinese names in any system language. |
| macOS | `/Applications` and its subfolders, including Utilities and vendor folders. `活动监视器` or `huodong` finds Activity Monitor. With a Chinese interface, localized names are shown. |
| Linux | `.desktop` entries, with `Keywords=` and `GenericName=` as aliases. |

**App folders.** Add apps installed elsewhere, also on external drives, under Settings → Local Files → App folders. magpie reads `.app` bundles on macOS, shortcuts and programs on Windows (skipping uninstallers and updaters), and desktop entries and AppImages on Linux. Apps on a disconnected drive come back when you reconnect it.

**Pinyin.** Full spellings and initials match: `wx` or `weixin` for 微信, `wangyiyun` for 网易云音乐, `txhy` for 腾讯会议. Alternative readings match too (`cq` and `zq` for 重庆). You can turn pinyin off in Settings.

**Aliases.** Built-in aliases cover bilingual names (`lark` for 飞书, `weixin` for WeChat) and abbreviations taken from the Adobe icon labels and common use (`ps` for Adobe Photoshop 2026, `ae` for After Effects, `ppt` for PowerPoint). Add your own in Settings, one rule per line, such as `proxy = clash`. Aliases match like app names, pinyin included.

The app list refreshes when you open the palette (at most once a minute) and every 30 minutes in the background. Icons are cached and read again when an app is installed or updated.

## GitHub Stars

1. Create a GitHub personal access token. It needs no scopes.
2. Add it in Settings. magpie checks it before saving.

magpie then syncs the name, description, topics and full README of each starred repository. Unstarred repositories go away on the next sync. README requests use ETags, and embeddings are recomputed only for changed content.

- Sort by relevance, starred date or star count with the sort control or `Shift+Tab`. Results show the last push date.
- **Change token** replaces the token. **Disconnect** deletes the token and the local Stars index. The Stars index can also be rebuilt from scratch.
- If GitHub revokes or expires the token, the Stars tab and Settings ask for a new one, and magpie stops syncing with the dead token at launch.

## Web: bookmarks and history

The Web tab reads bookmarks and history from every browser profile it finds, including new bookmarks and visits while the browser is open. It finds browsers by their profile folders:

- Chromium: Chrome, Edge, Brave, Vivaldi, Arc, Opera, Helium.
- Firefox family: Firefox, LibreWolf, Zen, Floorp, Waterfox.
- Safari is not supported yet.

Search by page title, URL or bookmark folder. History keeps the most visited pages of each profile and ranks frequent ones higher. With no keyword match, up to three semantic matches appear, marked "Maybe related". A URL found in several browsers shows once, with each browser's icon.

`Shift+Tab` switches between all, bookmarks and history. `Enter` opens the page in your default browser. From any tab, `Ctrl+Enter` opens the typed URL or searches the web for the typed text.

## Clipboard history

Clipboard history is off by default. When on, magpie keeps its own local history of copied text and images. An empty query lists recent clips. Image clips have thumbnails and can be found by describing them.

| Key | Action |
|---|---|
| `Enter` | Copy the clip back. |
| `Shift+Enter` | Paste into the app you were in. |
| `Shift`+`↑`/`↓` | Select several clips. `Enter` copies them together. |
| `Ctrl+Delete` (`⌘⌫` on macOS) | Delete the selected clips. |
| `Ctrl+P` | Pin a clip above the others. Pinned clips survive automatic cleanup. |

Limit the history by count (500, 2,000 or unlimited) and age (7 days, 30 days or forever). **Clear history** in Settings asks you to click twice and also removes pinned clips.

**Secrets.** On Windows and macOS, magpie skips clips that password managers mark as confidential. In other clips it masks recognized secrets: GitHub, OpenAI, AWS and Slack keys, JWTs, private keys, values after labels such as `password =` or `API_KEY:`, and single words that mix three character classes like generated passwords. A masked clip shows its start and end with `****` between. **Show the full text** on the row or in `Ctrl+K` reveals it until the palette loses focus. Copy and paste use the original text. MCP clients get the masked version.

## Commands in the search box

Type these into the palette. For a command that produces a value, `Enter` copies it. A command that does something shows an action to confirm.

| Use | Examples |
|---|---|
| Arithmetic and units | `3*(5+2)^2`, `0xff + 1`, `100 mb to gb`, `32 f to c` |
| Dates and timestamps | `today + 30d`, `2026-10-01 - today`, `until 2026-10-01`, `tomorrow + 3 months`. `2026-10-01` alone shows the weekday and how far away it is. `now`, `ts 1700000000`. |
| Time zones | `tokyo time`, `time in new york`, `东京时间`, `3pm pst to beijing`, `9am to london` (from local time). Offline, with daylight saving. A bare city name like `tokyo` stays a search. |
| IDs, passwords, colors | `uuid`, `pwd 24` (cryptographically secure), `#ff6600` (swatch, RGB and HSL). |
| Text and encoding | `upper`, `lower`, `trim`, `slug`, `lines` (deduplicate and sort), `count` (characters, words, lines), `b64`, `unb64`, `url`, `unurl`, `unicode`, `html`. Give text (`slug Hello World`) or run the command alone to use the clipboard. `半角` and `全角` convert letters, digits and symbols, keeping Chinese sentence punctuation full-width. |
| JSON and names | `json` formats with key order kept, `json min` compacts, `json sort` sorts keys. Parse errors show where the input fails. Escaped JSON from logs is unwrapped first. `snake`, `kebab`, `camel`, `pascal`, `title` change naming style: `snake MyMacCleaner` → `my_mac_cleaner`. |
| Hashes and tokens | `md5`, `sha1`, `sha256`. `jwt` decodes the header and payload locally and shows the expiry. |
| QR, OCR, diff | `qr` reads a code from a copied image, or makes a QR image from the text you give. `ocr` reads text from the copied image (OCR must be on). `diff` compares the last two copied texts line by line (needs clipboard history). |
| Symbols | `:fire` or `:火` finds emoji. `:arrow`, `:乘`, `:rmb`, `:cmd` find →, ×, ¥, ⌘. `:sym` lists all. |
| Timers and chance | `timer 25m standup` notifies when time is up. `timer` lists running timers, and `Enter` stops them all. `random 1 100`, `pick pizza tacos ramen`, `dice`, `coin`. |
| Quick notes | Set a Notes file in Settings. `note buy milk` + `Enter` appends a timestamped line to it and shows where it was saved. In Local's all scope, `note` alone lists the latest 20 notes. `Enter` copies one. |
| Site search | `gh magpie` searches GitHub, `g …` Google, `bd …` Baidu. Edit or add prefixes in Settings as `prefix = URL with {q}`. |
| Paths and downloads | `D:\Projects`, `~/Downloads`, `%APPDATA%`, `$HOME/.config`, quoted or not. An existing path offers to open the folder or reveal the file. `dl` lists recent finished downloads, even if Downloads is not indexed. |
| System and network | `sys`: CPU load, memory, free disk space. `ip`: local addresses read from the network adapters, physical ones before virtual ones such as WSL or Docker. |
| Volume | `vol` shows it, `vol 40` sets it, `vol +10` / `vol -10` adjust it. `mute`, `unmute`, `静音`. The result shows before and after. `Enter` applies. |
| System actions | Lock, sleep, restart, shut down, empty the trash, toggle dark mode, by English or Chinese name. `lock`, `锁屏` and `sp` find lock screen. Restart, shut down and empty the trash need a second `Enter`. |
| System settings | `wifi`, `bluetooth`, `display`, `sound`, `power`, `default apps`, `uninstall`, `printer` and more open the settings page. Chinese works too (`蓝牙`, `分辨率`, `卸载`). `uninstall` and `storage` are Windows-only. macOS lists the panes it has. Linux needs GNOME Settings. |
| Processes and ports | `kill chrome` lists processes with memory use. `top` or `内存` ranks by memory, `cpu` by current CPU use. Rows show totals for processes with the same name. `port 3000` or `kill :3000` lists listeners. `Enter` twice ends the process. magpie and system processes are left out. |
| Chinese amounts and pinyin | `大写 1234.56` → 壹仟贰佰叁拾肆元伍角陆分. `py 重庆` → *chóng qìng*. Common words such as 银行 and 长大 use the word's reading; other polyphonic characters use the most common one. |

### Chinese calendar

- `农历` or `nl`: today's lunar date, zodiac year, festivals and solar term.
- `农历 2026-10-1`: the lunar date of a Gregorian date. Arabic numerals mean Gregorian, Chinese numerals mean lunar.
- `农历 八月十五`, `农历 腊月廿三`, `农历 中秋`: the next such date and the days until it.
- `节气`: the next solar term. `节气 清明`: the next Qingming.
- Covers 1900–2100, offline. Public holidays and adjusted workdays are not included.

On the first day of each of the 24 solar terms, after 9 a.m., a reminder arrives with a classical couplet. Each term has five couplets (120, all checked against published texts), rotating by year. The day's couplet also shows among the search tips. On Windows, clicking the notification opens the term in magpie. Reminders are on by default with a Chinese interface. Change them under Settings → General.

## Using the palette

### Preview

`→` opens the preview: highlighted file text, full-size images, video shots, the start of a README, or a whole clip. `←` closes it.

- The preview opens in its own panel beside the search window. On Linux under Wayland it opens inside the search window.
- On screens at least 1336 px wide, the search window stays centred. On narrower screens, the search window and the preview are centred together.
- A file with nothing to render shows its folder, size and modification time. If the browser recorded where a download came from, the preview links to it.
- A web preview shows the site, Firefox's saved summary when there is one, the bookmark's folder and date, and the local visit count with the first and last visits.

### Actions

`Ctrl+K` (`⌘K` on macOS) opens the actions of the selected result:

- Open, reveal the file, copy its path or the file itself, open its folder in a terminal.
- Open it in an installed editor: VS Code, Cursor, Trae, Zed, Sublime Text and others.
- Move it to the Trash or Recycle Bin (second `Enter` to confirm).
- On Windows, launch an app as administrator.
- Copy a clone command or a Markdown link, save a copied image, pin or delete a clip, end a process.

`Ctrl+E` (`⌘E`) opens the file in the editor you set for its type under Settings → Local Files. Types without one use the system's edit action.

### Empty search box

- **Recent results:** turn on to see what you opened from each tab. Local also lists indexed files created or changed this week.
- **Pinned folders:** up to four, in your order, set under Settings → Local Files. They need not be indexed. They show first in Local and open with `Enter`.
- **Date:** today's date and weekday at the right of the box, with the lunar date, festivals and solar terms in Chinese.
- **Tips:** a tip about a feature or shortcut, new each time you open the palette.
- **Older bookmarks and stars:** off by default; turn on under Settings → General. Each day shows a different older bookmark (Web), starred repo (Stars), or both (Local). Things saved on this date in an earlier year come first, then items at least six months old that you have not opened from magpie. The row shows when you saved it. `Ctrl+K` → Don't show this again removes one.

Date, tips and older items can each be turned off.

### Tabs and scopes

Each tab has an icon. The scopes (the sort, in Stars) sit at the right of the tab row as one control. When the window is too narrow for both, they move under the search box. Settings → General → Scope position can keep them there.

The current tab's icon shows faintly behind the search box, in the theme's accent colour. In Local it is the icon of the current scope. Turn it off under Settings → General → Background icon.

### Workspaces

`Ctrl+K` → Add to workspace puts a file, page, app or repo into a workspace, new or existing. Type the workspace's name and press `Enter` to open everything in it. magpie reports missing items and opens the rest. Names match by pinyin, and `ws` or `gzxc` lists all workspaces. Settings exports include them.

### Script commands

Put scripts in the folder set under Settings → Script commands, with a Raycast-style header comment (`@raycast.title`, `@raycast.mode`, `@raycast.argument1`, …). With `@magpie.keyword tr`, typing `tr hello` passes `hello` as the argument. `Enter` runs the script.

magpie picks PowerShell, bash, Python, Node or another interpreter from the shebang or the file extension. The script runs in its own folder and is stopped, with its child processes, after one minute.

## Keyboard shortcuts

On macOS, `Cmd` works in place of `Ctrl` in the palette.

| Shortcut | Action |
|---|---|
| `Alt+Space` | Show or hide the palette. Change it in Settings. |
| `Ctrl+Alt+Space` (`Option+Shift+Space` on macOS) | Search the text selected in another app. |
| `↑` `↓` / `PgUp` `PgDn` | Move through results / jump a page. |
| `Enter` | Default action: open, reveal, launch, copy, or run the selected action. Clears the query (`Esc` keeps it). |
| `Ctrl+Enter` | Open the typed URL, or search the web for the typed text. |
| `Ctrl+C` / `Ctrl+Shift+C` | Copy the path, URL or clip text / copy the file itself. |
| `Ctrl+K` | Actions. Arrows to choose, `Enter` to run, `Esc` to close. |
| `Ctrl+E` | Edit the file with the app set for its type. |
| `Tab` | Next tab, in your order. |
| `Ctrl+1` … `Ctrl+9` | Tab by position. Switch to Alt or turn off in Settings. |
| `Shift+Tab` | Next scope in Local or Web, or next sort in Stars. |
| `→` / `←` | Open / close the preview (with the cursor at the end of the query). |
| `Shift+Enter` | Paste the selected clips into the previous app. |
| `Shift`+`↑`/`↓` | Extend the selection in Clipboard. |
| `Ctrl+Delete` (`⌘⌫` on macOS) | Delete the selected clips. |
| `Alt+,` or `Ctrl+,` (`⌘,` on macOS) | Switch between Settings and search. |
| `Esc` | Close the action menu, clear an image query, close Settings, or hide the window, in that order. |
| Drop, paste or pick an image | Find similar local images and video scenes. |

The search-selection shortcut has its own setting and can be changed or removed. On macOS it needs permission under System Settings → Privacy & Security → Accessibility. Without it, magpie shows a button that opens that page.

### Command line and Wayland

Running `magpie` again passes its arguments to the running instance. Use these in scripts or bind them to a window manager shortcut:

- `magpie --toggle` shows or hides the palette.
- `magpie --source clips` opens a tab: `local`, `stars`, `web` or `clips`.
- `magpie --query "invoice"` fills in the box. Combine it with `--source`.
- `magpie --query "invoice" --preview` also opens the first result's preview.

On Wayland the desktop owns global shortcuts. On sway and Hyprland, magpie binds the shortcut and floats its window over IPC, without editing your config files, and updates the binding when you change the shortcut. On niri, GNOME and KDE, Settings → Summon shortcut shows the command to bind; for niri it gives the lines for `config.kdl`.

## Settings and appearance

Open Settings from the tray. There you set the tab order and the initial tab, launch at login, shortcuts, search limits and model downloads. One switch returns to the initial tab every time you summon magpie.

- **Window.** The palette opens above other windows on the display under the pointer, near the top centre. Drag it by the tab strip. On macOS it opens on the current Space, also over a full-screen app, and lives in the menu bar without a Dock or Cmd-Tab entry. Hiding on focus loss is on by default on macOS and off on Windows and Linux, where staying open helps drag and drop.
- **Themes.** Follow the system, or pick one of seventeen themes from swatches: light, dark, paper, paper dark, neon, plasma, fjord, mist, volt, blush, ink (high contrast), navy, phosphor, seventies, liquid glass, light liquid glass, and aurora, whose colours follow the time of day. New installs start in paper dark.
- **Language.** The whole interface, tray menu included, is in English and Simplified Chinese, following the system by default.
- **Export and import** all settings in one step. Exports leave out the GitHub token and MCP credentials.
- **Diagnostics.** Settings shows model status and the version, and opens the local logs for bug reports.
- **Updates.** magpie checks at launch and every 24 hours. A new release shows in the tray menu, with a red dot on the tray icon, the settings hint and the About tab. Install it from Settings when you are ready. The updater checks the minisign signature and replaces the app in place.

<p align="center"><img src="docs/img/themes.png" width="762" alt="The same search in seventeen tiles, one per theme, each named in Chinese and English"><br><sub>Every theme; paper dark, top right, is the default</sub></p>

## Privacy and how search works

**Everything runs locally.**

- The ONNX models run offline once downloaded. Download progress is shown and interrupted downloads resume. You can switch to `hf-mirror.com` in Settings. If Hugging Face and the mirror are both unreachable, magpie uses its own GitHub release assets, as it does for ffmpeg.
- Bookmarks and history come straight from the browsers' local files, with no browser API or account.
- Queries are not written to the logs.
- The index is one SQLite file in your user profile.

**Ranking.** Keyword results from SQLite FTS5 (BM25) and semantic results from the local `multilingual-e5-small` model are merged with reciprocal rank fusion. Semantic search works across 100+ languages, so a Chinese query can find English documents and code, and the other way round.

- Long documents and READMEs are split into overlapping chunks of about 1,600 characters and rank by their best chunk. Keyword hits show a highlighted excerpt.
- Vectors are held in memory, so embedding a query takes about 5 ms. Keyword search works while the model warms up.
- Results you open get a small boost from frequency and recency. It fades over time, stays on your computer, and never outweighs match quality.

**CPU.** Each model, OCR included, uses up to four CPU threads by default. Choose 1, 2, 4, 8 or all cores in Settings; the change applies at once.

## AI assistants (MCP)

magpie can share its index with MCP clients such as Claude Code and Cursor over local HTTP. The server is off by default.

1. In Settings, turn on **MCP server for AI assistants**.
2. Click **Copy Claude Code command** and paste it into a terminal:

```sh
claude mcp add --transport http magpie http://127.0.0.1:PORT/mcp --header "Authorization: Bearer TOKEN"
```

Claude Code is tested end to end. Other clients use the same URL and `Authorization` header; see their docs for details.

<details>
<summary>Configuration for other clients</summary>

- Cursor (`.cursor/mcp.json`): `{ "mcpServers": { "magpie": { "url": "http://127.0.0.1:PORT/mcp", "headers": { "Authorization": "Bearer TOKEN" } } } }`
- VS Code (`.vscode/mcp.json`): `{ "servers": { "magpie": { "type": "http", "url": "http://127.0.0.1:PORT/mcp", "headers": { "Authorization": "Bearer TOKEN" } } } }`
- Codex CLI (`~/.codex/config.toml`): `[mcp_servers.magpie]` with `url = "http://127.0.0.1:PORT/mcp"` and `http_headers = { Authorization = "Bearer TOKEN" }`
- Gemini CLI (`~/.gemini/settings.json`): `mcpServers.magpie` with `httpUrl` and `headers`
- Clients that only speak stdio (such as Claude Desktop's local config): bridge with `npx mcp-remote http://127.0.0.1:PORT/mcp --header "Authorization: Bearer TOKEN"`

</details>

Three read-only tools:

- `search`: searches `local`, `stars`, `bookmarks`, `history` or `clips`. Local queries take the palette's filters (`ext:pdf`, `>10mb`, `7d`, `in:folder`) and rank the same way.
- `read_file`: reads indexed text, PDF, Office and OCR text included, up to 20,000 characters by default. Only paths inside the indexed folders.
- `recent`: results recently opened through magpie.

**Security.** The server listens only on `127.0.0.1`, on a random port that it keeps. Every request needs the bearer token made on first enable; **New token** replaces it. Requests with a non-local `Host` or a browser `Origin` are rejected. Port and token are not exported. If your shell sets `HTTP_PROXY`, add `127.0.0.1` to `NO_PROXY`.

## Development

You need Rust, Node with pnpm, and a WebView2 or WebKit runtime (Windows 11 and macOS include one).

```sh
pnpm install
pnpm tauri dev              # development
pnpm tauri build            # release bundle
cargo test -p magpie-core   # core tests
```

On Linux, run `scripts/fetch-onnxruntime.sh` once to put Microsoft's ONNX Runtime into the packaging folder. For development, run `ORT_DYLIB_PATH="$PWD/src-tauri/lib/libonnxruntime.so" pnpm tauri dev`.

| Directory | Role |
|---|---|
| `core/` | Rust library: SQLite and FTS5, GitHub sync, folder indexing, browser, clipboard and app sources, e5 and SigLIP embeddings, hybrid ranking. |
| `src-tauri/` | Tauri shell: commands, tray, global shortcuts, window, clipboard monitoring, updates. |
| `src/` | The React interface. |

Vectors are L2-normalized `f32` BLOBs in SQLite. Search takes dot products over all vectors in memory: full recall, split across CPU cores: 10 ms at 137,000 chunks, 94 ms at two million. Each file's vectors sit together, so a changed file replaces only its own; the store loads in the background after launch. A much larger corpus could use `sqlite-vec` on the same database file.

## Roadmap

- Search Twitter/X likes from the platform's data-export archive, without a paid API.

## Thanks

Thanks to everyone who reported a bug or suggested a feature in [GitHub Issues](https://github.com/newdee/magpie/issues).

<a href="https://github.com/Tikas"><img src="https://github.com/Tikas.png" width="40" height="40" alt="Tikas" title="Tikas"/></a>
<a href="https://github.com/Hyphen-H"><img src="https://github.com/Hyphen-H.png" width="40" height="40" alt="Hyphen-H" title="Hyphen-H"/></a>
<a href="https://github.com/qczlight"><img src="https://github.com/qczlight.png" width="40" height="40" alt="qczlight" title="qczlight"/></a>

## License

[MITNC-1.0](LICENSE)
