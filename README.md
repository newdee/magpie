# magpie

[简体中文](README.zh-CN.md) · [Feature tour](https://dfine.tech/magpie/)

magpie is an open-source desktop search tool and app launcher. Press `Alt+Space` to search the folders you've added, find a repository you starred on GitHub, revisit a bookmark or a page from your browser history, or recover something you copied.

You can search by filename or a phrase from a document. With semantic search enabled, you can also describe a picture, drop one in to find similar images, or look for a particular scene in a video. The index is stored locally and the search models run on your computer.

<p align="center">
  <a href="https://github.com/newdee/magpie/releases/download/v0.6.14/magpie-demo.mp4">
    <img src="docs/img/magpie-demo.gif" width="640" alt="Demo of magpie search, OCR for images and videos, and search box commands"></a>
  <br>
  <sub><a href="https://github.com/newdee/magpie/releases/download/v0.6.14/magpie-demo.mp4">Full demo with sound</a> · 60s · 2.3 MB</sub>
</p>

## Install and get started

Download the Windows NSIS installer, macOS DMG (Apple Silicon), or Linux AppImage, DEB or RPM from [GitHub Releases](https://github.com/newdee/magpie/releases). Linux builds include Microsoft's ONNX Runtime and require Ubuntu 22.04 or later, or another distribution with glibc 2.35 or later.

On macOS you can also install with Homebrew. macOS releases have been signed with a Developer ID and notarized since v0.1.24. Folder permissions carry over when you update.

Homebrew 6 requires trusting a third-party tap the first time you use it.

```sh
brew tap newdee/tap
brew trust --tap newdee/tap
brew install --cask newdee/tap/magpie
```

Use `brew upgrade newdee/tap/magpie` to upgrade this cask, or `brew upgrade --greedy` to upgrade all casks. Homebrew also lists a different app under `magpie`. Running `brew upgrade magpie` can replace this app with that one. You can also update from magpie itself.

1. Open magpie from the tray or menu bar, or press `Alt+Space`. Add the folders you want to search under Settings → Local Files.
2. Use `Tab` to switch between Local, Stars, Web and Clipboard. Installed apps appear in Local. To add your starred repositories, connect GitHub in Settings. To search old clips, turn on clipboard history.
3. Select a result with the arrow keys. Press `→` to preview it, `Enter` for its default action, or `Ctrl+K` for the result's action menu.

On first launch, magpie asks whether to enable semantic search. If you enable it, the text model (about 500 MB) downloads once, and keyword search is available during the download. The image model (about 200 MB) is downloaded when an image, video or copied image is indexed.

With semantic search off, magpie matches keywords and lists videos by filename. You can change this setting under General or pause the models there or from the tray to free memory (about 0.8 GB on Windows). Keyword search continues until you resume or restart. Existing installations keep their semantic-search setting enabled when upgrading from before this option was introduced.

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

## Sources (`Tab` cycles them)

### Local Files

- **Text and documents.** About 80 text and code formats support full-text search. The file size limit is configurable (4, 16 or 64 MB, or unlimited). Word, Excel and PowerPoint files (`docx`, `xlsx`, `pptx`) are supported. PDFs are parsed with [pdf-inspector](https://github.com/firecrawl/pdf-inspector). To search text on scanned pages, enable OCR and its separate Scanned PDFs option. Filename search is always available.
- **Archives and other files.** Search for a member by name to find its ZIP archive. This works with password-protected archives whose filenames are visible and with Chinese filenames created by Windows' ZIP tool. The preview lists the archive contents and scrolls to the match. Other archives, binaries and unsupported formats are indexed by filename.
- **Scope and filters.** Use the scope buttons or `Shift+Tab` to cycle through all, text, images, videos, folders and the Recycle Bin (Trash on macOS). Combine keywords with extensions (`ext:pdf` or `.md`), size (`>10mb`, `<500kb`), modification age (`7d`, `2w`, `3m`, `1y`) or folder (`in:projects`). For example, `invoice ext:pdf 30d` finds PDF invoices modified in the last 30 days.
- **Recycle Bin.** The Recycle Bin scope finds deleted files and folders by name or by the folder they were deleted from. Each row shows where the item was, when it was deleted, its type and its size. Press `Enter` to put it back where it was; if that name is taken now, it comes back as "name (2)". The notice after it says which folder it went to. The action menu can also put it back into another folder, show the bin, copy the original path, or delete it permanently (press `Enter` twice). In the "all" scope, the last row tells how many items in the bin also match; press `Enter` on it to search the bin. The bin is read when you search it, never indexed. On macOS, reading the Trash needs Full Disk Access; the scope shows how to allow it. Items that magpie moves to the Trash keep a note of where they came from. For items deleted elsewhere, Finder records the location a little after it deletes them, so an item deleted a moment ago can show "Original location unknown", and `Enter` then asks for a folder. The Trashes of external disks are read only in this scope, not for the hint in "all". FAT and exFAT disks keep no record of when an item entered the Trash, so items there show no deletion time and "Original location unknown".
- **Folders.** This scope lists folders containing indexed files. Each row shows the path and file count, and the preview lists the newest files. Press `Enter` to open the folder. Names match by prefix, word start, initials, substring or pinyin. Every word in a multiword query must match the name.

**Images.** SigLIP 2 lets you search by describing the picture, for example “sunset over the sea,” in different languages. Drag, paste or pick an image to find visually similar files. Results show thumbnails and, for image queries, cosine-similarity percentages. The image model loads only when there are images, videos or copied images to index.

**Videos.** With shot search enabled, magpie samples frames at 2 fps, detects scene changes in Rust using histograms, and embeds representative frames with SigLIP. In the Videos scope, filename matches and scene matches share a list. A scene result shows a thumbnail and time range such as `3:24 – 3:42`. With VLC, mpv, PotPlayer or MPC as your default player, `Enter` starts playback at that point.

Video decoding uses a system installation of ffmpeg when available. Otherwise magpie downloads a static build from its own GitHub releases. Settings shows the ffmpeg status and lets you disable shot search or limit decoding threads and hardware acceleration. A video preview shows its shots, or one frame while indexing is pending if ffmpeg is already installed. Opening the preview alone does not download ffmpeg. [ffmpeg sources and GPL builds](https://ffmpeg.org/download.html) (gyan.dev, evermeet.cx and johnvansickle.com).

**OCR.** In Settings, enable Image text (OCR) to search Chinese and English text in images and video scenes, including subtitles, slides and code shown on screen. Choose PP-OCRv4 (about 15 MB) or PP-OCRv6 small (about 30 MB). Both OCR and the additional option for scanned PDFs start off disabled.

On a PDF result, the action menu can copy or save Markdown in page order, with headings, lists and tables. Saving defaults to the PDF's folder. Scanned pages are recognized when OCR is enabled and marked otherwise.

### GitHub Stars

Add a GitHub personal access token with no scopes required. magpie verifies it before saving, then syncs the name, description, topics and full README of each starred repository. Unstarred repositories are removed on sync. README requests use ETags and embeddings are recomputed for changed content only.

Sort by relevance, starred date or star count with the sort controls or `Shift+Tab`. Results show the last push date. To replace your token or delete both the token and the local Stars index, use Change token or Disconnect in Settings. If GitHub revokes or expires the token, the Stars tab and Settings ask you to replace it, and magpie stops syncing with the dead token at launch.

### Applications

Installed apps appear first in Local, with their own icons and an App badge. Type a prefix, part of the name, a word start or initials such as `vsc` for Visual Studio Code. Camel-case words count toward initials (`mac` for MyMacCleaner, `mt` for MacTap). Press `Enter` to launch.

- **Windows.** Apps come from the Start menu, including built-in Store apps such as Notepad, Calculator, Paint, Terminal and Settings. Built-in Windows apps match English and Chinese names regardless of system language.
- **macOS.** Apps in `/Applications` and its subfolders, including Utilities and vendor folders, are indexed. Search for Activity Monitor with `活动监视器` or `huodong`. With the interface set to Chinese, localized names are displayed.
- **Linux.** Apps come from `.desktop` entries, including aliases from `Keywords=` and `GenericName=`.
- **App folders.** Under Settings → Local Files → App folders, add apps installed elsewhere, including on external drives. macOS reads `.app` bundles, Windows reads shortcuts and programs while skipping uninstallers and updaters, and Linux reads desktop entries and AppImages. The scan treats each app as a unit. Apps on disconnected drives reappear when you reconnect them.

Pinyin matching supports full spellings and initials (`wx` or `weixin` for 微信, `wangyiyun` for 网易云音乐, `txhy` for 腾讯会议), including alternative readings (`cq` and `zq` for 重庆). Disable it in Settings if you prefer.

Built-in aliases include bilingual names (`lark` for 飞书, `weixin` for WeChat) and abbreviations (`ps` for Adobe Photoshop 2026, `ae` for After Effects, `ppt` for PowerPoint). Add a rule like `proxy = clash` on its own line in Settings. Aliases use the same matching rules as app names, including pinyin.

The Adobe abbreviations follow the labels on the app icons. The app list refreshes when you open the palette, at most once a minute, and every 30 minutes in the background. Icons are cached and read again when apps are installed or updated.

### Web (bookmarks + history)

The Web tab reads bookmarks and browsing history from every detected profile, including new bookmarks and visits while the browser is open. It discovers Chromium browsers (Chrome, Edge, Brave, Vivaldi, Arc, Opera, Helium) and Firefox-based browsers (Firefox, LibreWolf, Zen, Floorp, Waterfox) by their local profile layouts. Safari is currently unsupported.

Search by page title, URL or bookmark folder. History keeps the most visited pages per profile and favors frequently visited ones. Without a keyword match, magpie can show up to three semantic matches marked “Maybe related.” A URL found in several browsers appears once with their icons.

Use `Shift+Tab` to switch between all, bookmarks and history. Press `Enter` to open a result in the default browser. From any tab, `Ctrl+Enter` opens the typed URL directly or searches the web for the text you entered.

### Clipboard History

Clipboard history is off by default. When enabled, magpie keeps its own local history of copied text and images. The Clipboard tab lists recent entries on an empty query, and you can search copied images by describing them. Thumbnails help identify image clips.

Press `Enter` to copy a clip back or `Shift+Enter` to paste into your previous app. Use `Shift` with the arrows to select multiple clips, `Enter` to copy them together, and `Ctrl+Delete` (`⌘⌫` on macOS) to delete. `Ctrl+P` pins a clip above the others and keeps it through automatic cleanup. Set a retention limit by count (500, 2,000 or unlimited) and age (7 days, 30 days or forever), or clear the whole history in Settings, which asks you to click twice. Clearing also removes pinned clips.

On Windows and macOS, magpie skips clips that password managers mark as confidential. In ordinary clips, it masks recognized secrets such as GitHub, OpenAI, AWS and Slack keys, JWTs, private keys, values after labels such as `password =` or `API_KEY:`, and single words that mix three character classes like generated passwords.

Masked text displays the beginning and end, with `****` in the middle. Use Show on the result or in the action menu to reveal a masked clip until the palette loses focus. Copy and paste use the original text. MCP clients receive the masked version.

## Search and indexing

magpie combines SQLite FTS5 keyword results (BM25) with local `multilingual-e5-small` embeddings using reciprocal rank fusion. Semantic search works across 100+ languages, so a Chinese query can match English documentation or code, and vice versa.

Long documents and READMEs are indexed in overlapping chunks of about 1,600 characters. They rank by the best matching chunk. Keyword hits show a highlighted excerpt, with ellipses where text was omitted. With vectors held in memory, embedding a query takes about 5 ms. Keyword search remains available during model warmup.

Opening a result gives it a small ranking boost based on frequency and recency. The boost fades over time, stays local and remains secondary to match quality.

### Indexing scope and privacy

- **Folders.** magpie recursively scans the folders you add. It respects `.gitignore` even outside Git repositories, skips hidden files and keeps symlink traversal inside the selected folders. Duplicate and nested folders are rejected. Add common places shows Downloads, Desktop, screenshots and, on Windows, received files from WeChat and QQ, along with file counts. Only the folders you select are added.
- **File changes.** The watcher reindexes changed paths within seconds. Startup, manual refresh and the periodic scan reconcile additions, edits and removals. A full scan runs every 30 minutes by default, with a configurable interval and an on-demand Rescan now button. Folders on a network share or a mapped network drive are indexed like local ones. If a scan cannot open a folder, for example because the share is offline or the drive is not connected, its files stay in the index and Settings marks the folder Unreachable. The next scan after it is back updates it.
- **Worktrees.** Linked Git worktrees are skipped when their main checkout is already indexed. If the linked worktree is the only indexed copy, it is included. This behavior can be disabled.
- **CPU and storage.** Indexing defaults to four CPU threads per model, including OCR. Choose 1, 2, 4, 8 or all cores in Settings and the change takes effect immediately. The index is a SQLite file in your user profile. Removing a folder clears its files, search entries and vectors together. Each folder and the Stars index can be rebuilt from scratch.
- **Local processing.** ONNX models run offline after download. Bookmarks and history come directly from local browser files, without browser APIs or accounts. Queries stay out of the logs. Download progress is shown and interrupted downloads resume. Switch to `hf-mirror.com` in Settings. If Hugging Face and the mirror are both unreachable, magpie uses its own GitHub release assets, as it does for ffmpeg.

## Commands in the search box

Type the examples directly into the palette. For commands that produce a value, `Enter` copies it. Commands that do something show an action to confirm.

| Use | Examples |
|---|---|
| Arithmetic and units | `3*(5+2)^2`, `0xff + 1`, `100 mb to gb`, `32 f to c` |
| Dates and timestamps | `today + 30d`, `2026-10-01 - today`, `until 2026-10-01`, `tomorrow + 3 months`. `2026-10-01` on its own shows the weekday and how far away it is. `now` and `ts 1700000000` work with timestamps. |
| Time zones | `tokyo time`, `time in new york`, `东京时间`, `3pm pst to beijing`, `9am to london` (from local time). Works offline and accounts for daylight saving. A bare city name like `tokyo` stays a search. |
| IDs, passwords and colors | `uuid`, `pwd 24` (using a cryptographically secure generator), `#ff6600` (color swatch, RGB and HSL). |
| Text and encoding | `upper`, `lower`, `trim`, `slug`, `lines` (deduplicate and sort), `count` (characters, words, lines), `b64`, `unb64`, `url`, `unurl`, `unicode`, `html`. Provide text such as `slug Hello World`, or run a text command on its own to use the clipboard. `半角` and `全角` convert letters, digits and symbols while keeping Chinese sentence punctuation full-width. |
| JSON and names | `json` formats with key order preserved, `json min` compacts, and `json sort` sorts keys. Parse errors identify where the input fails. Escaped JSON pasted from logs is unwrapped first. Use `snake`, `kebab`, `camel`, `pascal` or `title` to change naming style, for example `snake MyMacCleaner` → `my_mac_cleaner`. |
| Hashes and tokens | `md5`, `sha1`, `sha256` hash text. `jwt` decodes the header and payload locally and shows the expiry. |
| QR, OCR and diff | `qr` reads a code from a copied image or generates a QR image from supplied text. `ocr` reads text from the copied image after OCR is enabled. `diff` compares the last two copied texts line by line and requires clipboard history. |
| Symbols | `:fire` or `:火` finds emoji. `:arrow`, `:乘`, `:rmb` and `:cmd` find →, ×, ¥ and ⌘. `:sym` lists all symbols. Click or press `Enter` to copy. |
| Timers and random choices | `timer 25m standup` starts a timer that sends a notification when it ends. `timer` lists active timers, and `Enter` stops them all. `random 1 100`, `pick pizza tacos ramen`, `dice`, `coin`. |
| Quick notes | Set Notes file in Settings. `note buy milk` appends a timestamped line to that Markdown file when you press `Enter`. The result confirms where it was saved before the palette closes. In Local’s All scope, `note` alone lists the latest 20 notes. Press `Enter` on a note to copy it. |
| Site shortcuts | `gh magpie` searches GitHub, `g …` Google, and `bd …` Baidu. In Settings, edit prefixes or add one as `prefix = URL with {q}`. |
| Paths and downloads | `D:\Projects`, `~/Downloads`, `%APPDATA%` and `$HOME/.config` accept surrounding quotes. An existing path offers to open a folder or reveal a file. `dl` lists completed recent downloads even when Downloads is outside the index, with the usual file actions. |
| System and network | `sys` shows CPU load, memory and free disk space. `ip` reads local IP addresses directly from network adapters and lists physical adapters before virtual ones such as WSL or Docker. |
| Volume | `vol` shows the output volume, `vol 40` sets it, and `vol +10` or `vol -10` adjusts it. `mute`, `unmute` and `静音` are supported. The result shows the before and after values. Press `Enter` to apply. |
| System actions | Lock, sleep, restart, shut down, empty the trash or toggle dark mode using English or Chinese names. `lock`, `锁屏` and `sp` find lock screen. Restart, shutdown and emptying the trash require a second `Enter`. |
| System settings | `wifi`, `bluetooth`, `display`, `sound`, `power`, `default apps`, `uninstall`, `printer` and more open the corresponding settings page. Chinese queries such as `蓝牙`, `分辨率` and `卸载` also work. `uninstall` and `storage` are Windows-only. macOS lists available panes. Linux requires GNOME Settings. |
| Processes and ports | `kill chrome` lists processes and memory use. `top` or `内存` ranks by memory, and `cpu` ranks by current CPU use. Rows include totals for processes with the same name. `port 3000` or `kill :3000` lists listeners. Press `Enter` twice to end the selected process. magpie and system processes are excluded. |
| Chinese amount and pinyin | `大写 1234.56` produces 壹仟贰佰叁拾肆元伍角陆分. `py 重庆` produces *chóng qìng*. Common words such as 银行 and 长大 use the reading for the word. Other polyphonic characters use their most common reading. |

### Chinese calendar

Use `农历` or `nl` for today's lunar date, zodiac year, festivals and solar terms. `农历 2026-10-1` looks up a Gregorian date. To find the next lunar date or festival and the days remaining, try `农历 八月十五`, `农历 腊月廿三` or `农历 中秋`. `节气` shows the next solar term and `节气 清明` finds the next Qingming. Arabic numerals indicate Gregorian dates and Chinese numerals indicate lunar dates. The calendar covers 1900–2100 offline. Public holidays and adjusted workdays are outside that calendar.

Solar term reminders arrive after 9 a.m. on the first day of each of the 24 terms and include a classical couplet. There are five per term (120 checked against published texts), rotating by year. The day's couplet also appears among the search tips. On Windows, click the notification to open the term in magpie. Reminders default to on in Chinese and can be changed under Settings → General.

## Using the palette

**Preview and actions.** Press `→` to see highlighted file text, full-size images, video shots, the start of a README or a full clip. The preview opens in its own panel beside the search window (on Linux under Wayland, inside the search window). The search window stays centred on screens at least 1336 px wide; on narrower screens the search window and the preview are centred together. For files with no renderable content, the preview shows the folder, size and modification time. If the browser recorded a download's source, the preview links back to it. Web previews show the site, Firefox's saved summary when available, the bookmark's location and date, and the local visit count, including the first and last recorded dates.

Use `Ctrl+K` (`⌘K` on macOS) for actions such as opening a result, revealing a file, copying its path or the file itself, or opening its folder in a terminal. You can open a file in an installed editor (VS Code, Cursor, Trae, Zed, Sublime Text and others), move it to Trash or Recycle Bin with a second `Enter`, or launch an app as administrator on Windows. Other actions include copying a clone command or Markdown link, saving a copied image, pinning or deleting a clip, and ending a process.

`Ctrl+E` (`⌘E` on macOS) opens the selected file in the editor set for its type under Settings → Local Files. File types without a configured editor use the system's edit action.

**Empty query.** Enable recent results to see what you've opened from each tab. Local also lists indexed files created or changed this week. Pin up to four folders in the order you want under Settings → Local Files, whether indexed or not. They appear first in Local and open with `Enter`. Today's date and weekday appear to the right of the empty search box by default, with the lunar calendar, festivals and solar terms in Chinese. A tip about a feature or shortcut changes when you open the palette. You can turn off the date and the tips independently. Each tab carries its icon. The scopes (or the sort, in GitHub Stars) sit at the right of the tab row as one control; when the window is too narrow for both, they move under the search box, and Settings → General → Scope position can keep them there. The current tab's icon sits faint behind the search box in the theme's accent colour; in Local Files it is the current scope's icon (text, images, videos, folders, the bin). Turn it off under Settings → General → Background icon.

**Older bookmarks and stars.** This is off by default. Enable it under Settings → General to see a different older bookmark and starred repo each day. Web shows the bookmark, Stars shows the repo and Local shows both. magpie gives priority to things saved on this date in an earlier year, then to items at least six months old that you haven't opened from magpie. The row shows when you saved it. Remove a suggestion from rotation via `Ctrl+K` → Don't show this again.

**Workspaces.** Use `Ctrl+K` → Add to workspace to put a file, page, app or repo into an existing workspace or create a new one. Open the group by typing its name and pressing `Enter`. magpie reports any missing targets and opens the rest. Workspace names match by pinyin, and `ws` or `gzxc` lists your groups. Settings exports include them.

**Script commands.** Place scripts under Settings → Script commands and use a Raycast-style header comment (`@raycast.title`, `@raycast.mode`, `@raycast.argument1`, etc.). `@magpie.keyword tr` lets you type `tr hello` to pass the argument `hello`. Press `Enter` to run. magpie chooses PowerShell, bash, Python, Node or another interpreter from the shebang or file extension, runs in the script's directory, and stops the script and its child processes after one minute.

**Window and settings.** The palette opens above other windows on the display under the pointer, near the top center. Drag it by the tab strip. macOS opens it on the current Space, including over a full-screen app, and keeps the app in the menu bar without a Dock or Cmd-Tab entry. Hiding on focus loss defaults to on for macOS and off for Windows and Linux, where keeping it open helps with drag and drop.

Open Settings from the tray to change tab order, the initial tab, launch at login, shortcuts, search limits and model download options. A switch lets you return to the default tab every time you summon magpie. Appearance can follow the system or use one of seventeen themes, picked from swatches: light, dark, paper, paper dark, neon, plasma, fjord, mist, volt, blush, ink (high contrast), navy, phosphor, seventies, liquid glass, light liquid glass, and aurora, whose colours follow the time of day. New installs start in paper dark. The entire interface, including the tray menu, supports English and Simplified Chinese and follows the system by default.

<p align="center"><img src="docs/img/themes.png" width="762" alt="The same search in seventeen tiles, one per theme, each named in Chinese and English"><br><sub>Every theme; paper dark, top right, is the default</sub></p>

Export or import your settings in one step. Exports exclude the GitHub token and MCP credentials. Settings also shows model status, the version, and a link to open local logs for bug reports.

**Updates.** magpie checks at launch and every 24 hours while running. A pending release appears in the tray menu, with a red dot on the tray icon, the settings hint and the About tab. Install from Settings when you're ready. The updater verifies the minisign signature and replaces the app in place.

## Keyboard

| Shortcut | Action |
|---|---|
| `Alt+Space` | Show or hide the palette. You can change the shortcut in Settings. |
| `↑` `↓` / `PgUp` `PgDn` | Move through results or jump a page. |
| `Enter` | Open a web result, reveal a file, launch an app, copy a clip, or run the selected action. This clears the query. Dismissing with `Esc` keeps it. |
| `Ctrl+Enter` | Open the URL or search the input in your default browser. |
| `Ctrl+C` / `Ctrl+Shift+C` | Copy a result's path, URL or clip text / copy the file itself. |
| `Ctrl+K` | Open the result's actions. Choose with the arrows, confirm with `Enter`, close with `Esc`. |
| `Ctrl+E` | Edit the selected file with the app configured for its type. |
| `Ctrl+Alt+Space` | Open magpie with text selected in another app. Use `Option+Shift+Space` on macOS. |
| `Tab` | Switch to the next tab in your configured order. |
| `Ctrl+1` … `Ctrl+9` | Go to a tab by its position. In Settings, switch the modifier to Alt or disable the shortcuts. |
| `Shift+Tab` | Cycle Local or Web scopes, or change Stars sorting. |
| `Shift+Enter` | Paste selected clips into the previous app. |
| `Shift`+ `↑` or `↓` | Extend the selection in Clipboard. |
| `Ctrl+Delete` (`⌘⌫` on macOS) | Delete the selected clips. |
| `→` / `←` | Open or close the preview. Open it with the cursor at the end of the query. |
| `Alt+,` or `Ctrl+,` (`⌘,` on macOS) | Switch between Settings and search. |
| `Esc` | Close the action menu, clear an image query, close Settings or hide the window, in that order. |
| Drop, paste or select an image | Search for visually similar local images or video scenes. |

On macOS, `Cmd` also works in place of `Ctrl` in the palette. The search-selection shortcut has its own setting and can be changed or removed. On macOS, it needs permission under System Settings → Privacy & Security → Accessibility. If permission is missing, magpie shows a button to open that page.

### From the command line, and on Wayland

A second invocation of `magpie` passes its arguments to the running instance. Use these from a script or bind them to a window manager shortcut.

- `magpie --toggle` shows or hides the palette.
- `magpie --source clips` opens a tab. The supported values are `local`, `stars`, `web` and `clips`.
- `magpie --query "invoice"` pre-fills the box. You can combine it with `--source`.
- `magpie --query "invoice" --preview` also opens the preview of the first result.

On Wayland, the desktop manages the shortcut. For sway and Hyprland, magpie binds the shortcut and floats the window through IPC, without editing your configuration files. Changing the shortcut in Settings updates the binding. On niri, GNOME and KDE, see Settings → Summon shortcut for the command to bind. For niri, Settings supplies the lines for `config.kdl`.

## AI assistants (MCP)

magpie can share the local index over HTTP with clients such as Claude Code and Cursor. The MCP server is off by default. In Settings, enable MCP server for AI assistants, choose Copy Claude Code command, and paste the command into your terminal.

```sh
claude mcp add --transport http magpie http://127.0.0.1:PORT/mcp --header "Authorization: Bearer TOKEN"
```

For other clients, use the same URL and `Authorization` header.

- Cursor (`.cursor/mcp.json`): `{ "mcpServers": { "magpie": { "url": "http://127.0.0.1:PORT/mcp", "headers": { "Authorization": "Bearer TOKEN" } } } }`
- VS Code (`.vscode/mcp.json`): `{ "servers": { "magpie": { "type": "http", "url": "http://127.0.0.1:PORT/mcp", "headers": { "Authorization": "Bearer TOKEN" } } } }`
- Codex CLI (`~/.codex/config.toml`): `[mcp_servers.magpie]` with `url = "http://127.0.0.1:PORT/mcp"` and `http_headers = { Authorization = "Bearer TOKEN" }`
- Gemini CLI (`~/.gemini/settings.json`): `mcpServers.magpie` with `httpUrl` and `headers`
- Clients that only speak stdio (Claude Desktop's local config is one): bridge with `npx mcp-remote http://127.0.0.1:PORT/mcp --header "Authorization: Bearer TOKEN"`

Claude Code has been tested end to end. For the other clients, use the URL and header placement above and refer to their docs for client-specific setup.

The server exposes three read-only tools.

- `search` searches `local`, `stars`, `bookmarks`, `history` or `clips`. Local queries use the same filters as the palette (`ext:pdf`, `>10mb`, `7d`, `in:folder`). Results use the same ranking.
- `read_file` reads indexed text, including PDF, Office and OCR text, up to 20,000 characters by default. Paths must be inside the indexed folders.
- `recent` lists results recently opened through magpie.

The server binds to `127.0.0.1` on a randomly chosen port that it reuses. Requests require the bearer token generated on first enable. New token replaces it and invalidates the old one. Non-local `Host` and browser `Origin` headers are rejected. The port and token are excluded from exports. If your shell uses `HTTP_PROXY`, add `127.0.0.1` to `NO_PROXY` so the client can reach the local server.

## Build from source

You'll need Rust, Node with pnpm, and a WebView2 or WebKit runtime. Windows 11 and macOS include the corresponding runtime.

```sh
pnpm install
pnpm tauri dev              # development
pnpm tauri build            # release bundle
cargo test -p magpie-core   # core tests
```

On Linux, run `scripts/fetch-onnxruntime.sh` once to put Microsoft's ONNX Runtime library in the packaging directory. To use it in development, run `ORT_DYLIB_PATH="$PWD/src-tauri/lib/libonnxruntime.so" pnpm tauri dev`.

## Architecture

| Directory | Role |
|---|---|
| `core/` | Rust library for SQLite and FTS5, GitHub sync, directory indexing, browser, clipboard and app sources, e5 and SigLIP embeddings, and hybrid ranking. |
| `src-tauri/` | Tauri shell for commands, tray, global shortcuts, window, clipboard monitoring and updates. |
| `src/` | Single-window React interface. |

Vectors are L2-normalized `f32` BLOBs in SQLite. Search computes dot products in memory across all vectors, with full recall and less than 15 ms at tens of thousands of chunks. If a larger corpus needs a different approach, the same database file can use `sqlite-vec`.

## Roadmap

- Search Twitter/X likes from the platform's data-export archive, without a paid API.

## Thanks

Thanks to everyone who has reported a bug or suggested a feature in [GitHub Issues](https://github.com/newdee/magpie/issues).

<a href="https://github.com/Tikas"><img src="https://github.com/Tikas.png" width="40" height="40" alt="Tikas" title="Tikas"/></a>
<a href="https://github.com/Hyphen-H"><img src="https://github.com/Hyphen-H.png" width="40" height="40" alt="Hyphen-H" title="Hyphen-H"/></a>
<a href="https://github.com/qczlight"><img src="https://github.com/qczlight.png" width="40" height="40" alt="qczlight" title="qczlight"/></a>

## License

[MIT](LICENSE)
