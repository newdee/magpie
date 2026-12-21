# magpie

[English](README.md) · [功能介绍](https://dfine.tech/magpie/?lang=zh)

magpie 是一个开源的桌面搜索工具，也能启动应用。按 `Alt+Space` 输入关键词，就能找到文件、应用、GitHub 上加星的仓库、浏览器书签和历史记录，以及复制过的内容。索引和搜索都在本机完成。

<p align="center">
  <a href="https://github.com/newdee/magpie/releases/download/v0.6.14/magpie-demo.mp4">
    <img src="docs/img/magpie-demo.gif" width="640" alt="magpie 演示，包含搜索、截图和视频 OCR，以及搜索框命令"></a>
  <br>
  <sub><a href="https://github.com/newdee/magpie/releases/download/v0.6.14/magpie-demo.mp4">完整演示（含声音）</a> · 60 秒 · 2.3 MB</sub>
</p>

## 能搜什么

按 `Tab` 切换标签页，按 `Shift+Tab` 切换标签页里的范围或排序。

| 标签页 | 能找到 | 特点 |
|---|---|---|
| **本地** | 你添加的文件夹里的文件、已装应用 | 全文、按描述找图片、视频镜头、OCR、回收站 |
| **Stars** | 在 GitHub 加星的仓库 | 搜索 README 全文 |
| **Web** | 浏览器书签和历史记录 | Chromium 系和 Firefox 系，所有用户配置 |
| **剪贴板** | 复制过的文本和图片 | 密钥自动打码，图片可按描述查找 |

搜索框还能直接执行命令：计算、单位和时区换算、日期、JSON、哈希、倒计时、音量、系统设置等。见[搜索框命令](#搜索框命令)。

## 安装

在 [GitHub Releases](https://github.com/newdee/magpie/releases) 下载：

- **Windows：** NSIS 安装程序。
- **macOS：** 适用于 Apple Silicon 的 DMG。自 v0.1.24 起使用 Developer ID 签名并通过 Apple 公证，升级后保留已授予的文件夹访问权限。
- **Linux：** AppImage、DEB 或 RPM。需要 Ubuntu 22.04 及更新版本，或其他 glibc 2.35 及以上的发行版。自带微软的 ONNX Runtime。

Mac 上也可以用 Homebrew 安装。Homebrew 6 首次使用第三方源时要先设为信任：

```sh
brew tap newdee/tap
brew trust --tap newdee/tap
brew install --cask newdee/tap/magpie
```

升级用 `brew upgrade newdee/tap/magpie`，或用 `brew upgrade --greedy` 升级全部 cask。不要用 `brew upgrade magpie`：Homebrew 官方库里有一个同名应用，可能把本应用换掉。magpie 也可以自己更新。

## 上手

1. 从托盘或菜单栏打开 magpie，或按 `Alt+Space`。
2. 在「设置 → 本地文件」添加想搜索的文件夹。
3. 可选：连接 GitHub 以使用 Stars，开启剪贴板历史以使用剪贴板。
4. 用方向键选中结果。按 `→` 预览，按 `Enter` 执行默认操作，按 `Ctrl+K` 打开更多操作。

**语义搜索。** 首次启动时 magpie 会询问是否开启。

- 开启：下载一次约 500 MB 的文本模型，下载期间照常用关键词搜索。约 200 MB 的图片模型等到首次索引图片、视频或剪贴板图片时再下载。
- 关闭：只按关键词匹配，视频按文件名列出。
- 在「设置 → 通用」可以随时切换。要释放内存（Windows 上约 0.8 GB），在设置或托盘菜单暂停模型；暂停后用关键词搜索，直到恢复或重启。
- 这个选项推出之前已经安装的版本，升级后语义搜索保持开启。

<p align="center"><img src="docs/img/palette-local.png" width="760" alt="magpie 本地检索：应用置顶命中、全文高亮"></p>

<table>
  <tr>
    <td><img src="docs/img/palette-stars.png" alt="检索 GitHub stars"><br><sub>搜索已加星仓库及其 README，可排序并查看时间</sub></td>
    <td><img src="docs/img/web-badges.png" alt="书签与历史合并检索"><br><sub>书签和浏览器历史显示在同一个 Web 标签页</sub></td>
  </tr>
  <tr>
    <td><img src="docs/img/clipboard.png" alt="剪贴板历史"><br><sub>剪贴板历史：重新复制、多选和删除</sub></td>
    <td><img src="docs/img/image-similarity.png" alt="以图搜图，显示相似度百分比"><br><sub>以图搜图的结果按相似度排序</sub></td>
  </tr></table>

## 本地文件

magpie 只扫描你添加的文件夹。文件名始终可搜，其他内容按文件类型读取：

| 类型 | 可以搜到 |
|---|---|
| 文本和代码 | 约 80 种格式的全文，受文件大小上限限制（4、16、64 MB 或不限）。 |
| Word、Excel、PowerPoint | `docx`、`xlsx`、`pptx` 的全文。 |
| PDF | 全文，由 [pdf-inspector](https://github.com/firecrawl/pdf-inspector) 解析。扫描页需要开启 OCR 和「扫描版 PDF」。 |
| ZIP | 包内的文件名。支持文件名可读的加密 ZIP，也能读 Windows 自带压缩工具生成的中文文件名。预览列出包内文件并定位到命中项。 |
| 图片 | 用文字描述画面（如「海边日落」，支持多种语言），或拖入、粘贴、选取一张图找相似图片。使用 SigLIP 2。 |
| 视频 | 开启镜头搜索后可搜画面，见[视频](#视频)。 |
| 图片和视频里的文字 | 开启 OCR 后可搜中英文，见 [OCR](#ocr)。 |
| 其他 | 只按文件名。 |

### 范围和筛选

按 `Shift+Tab` 或点范围按钮，依次切换：全部、文本、图片、视频、文件夹、回收站（macOS 上是废纸篓）。

关键词后面可以加筛选：

| 筛选 | 示例 |
|---|---|
| 扩展名 | `ext:pdf`、`.md` |
| 大小 | `>10mb`、`<500kb` |
| 修改时间 | `7d`、`2w`、`3m`、`1y` |
| 目录 | `in:projects` |

例如 `发票 ext:pdf 30d` 搜近 30 天修改过的 PDF 发票。

**文件夹**范围列出含有已索引文件的文件夹和文件数。预览显示里面最新的文件，按 `Enter` 打开文件夹。名称支持前缀、词首、首字母、子串和拼音匹配。输入多个词时，每个词都要匹配。

### 回收站

回收站范围按名字或删除前所在的文件夹，搜索已删除的文件和文件夹。每行显示原位置、删除时间、类型和大小。回收站只在搜索时读取，不建索引。

- 按 `Enter` 放回原处。原处有同名文件时以「名字 (2)」放回，提示会写出放到了哪个文件夹。
- `Ctrl+K` 还可以放回到别的文件夹、在回收站中显示、复制原路径，或永久删除（按两次 `Enter`）。
- 在「全部」范围里，最后一行提示回收站里还有几个匹配，在这一行按 `Enter` 进入回收站范围。

<details>
<summary>macOS 上的细节</summary>

- 读取废纸篓需要完全磁盘访问权限，范围里会提示怎么打开。
- magpie 移到废纸篓的文件自己带着原位置。别处删除的文件由 Finder 记下原位置，但要过一会儿才记，所以刚删的文件可能显示「原位置未知」，这时按 `Enter` 会让你选文件夹。
- 外接磁盘的废纸篓只在回收站范围里读取，「全部」里的提示不读。
- FAT 和 exFAT 磁盘不记录文件何时进的废纸篓，那里的文件不显示删除时间，原位置显示「原位置未知」。

</details>

### 视频

开启镜头搜索后，magpie 每秒抽取两帧，用 Rust 实现的直方图比较识别镜头切换，再用 SigLIP 为代表帧生成向量。视频范围里，文件名匹配和画面匹配在同一个列表。镜头结果带缩略图和时间范围（如 `3:24 – 3:42`）。默认播放器是 VLC、mpv、PotPlayer 或 MPC 时，按 `Enter` 从命中位置播放。

视频解码优先用系统安装的 ffmpeg，没有时从 magpie 自己的 GitHub Releases 下载静态版。设置里可以查看 ffmpeg 状态、关闭镜头搜索，或限制解码线程和硬件解码。预览显示已索引的镜头；镜头索引还没完成时，若本机已有 ffmpeg，显示一帧画面。打开预览不会触发下载。[ffmpeg 源码和 GPL 构建](https://ffmpeg.org/download.html)（gyan.dev、evermeet.cx 和 johnvansickle.com）。

### OCR

在设置中开启「图片文字（OCR）」，就能搜图片和视频画面里的中英文：截图里的报错、字幕、幻灯片、代码。可选 PP-OCRv4（约 15 MB）或识别更准确的 PP-OCRv6 small（约 30 MB）。OCR 和独立的「扫描版 PDF」选项默认关闭。

选中 PDF 后，`Ctrl+K` 可以把它复制或保存为 Markdown，按页转换标题、列表和表格，默认保存在 PDF 旁边。开启 OCR 时识别扫描页，关闭时标出这些页。

### 哪些文件会被索引

- 递归扫描添加的文件夹，遵守 `.gitignore`（Git 仓库之外也遵守），跳过隐藏文件，不会通过符号链接扫到所选目录之外。重复或互相嵌套的文件夹不能添加。
- **添加常用位置**列出下载、桌面、截图，以及 Windows 上微信和 QQ 接收文件的位置，附文件数，只添加你勾选的。
- 已索引主检出目录时，跳过对应的 linked Git worktree；worktree 是唯一副本时照常收录。可以关闭这条规则。
- 网络共享或映射的网络驱动器上的文件夹，和本地文件夹一样索引。

### 索引怎么保持最新

- 监听器在几秒内重读有变动的路径。
- 启动、手动刷新和定期全量扫描会同步增删改。全量扫描默认每 30 分钟一次，可以改间隔，或点「立即重扫」。
- 扫描时打不开的文件夹（网络共享离线、硬盘没接上），它的文件保留在索引里，设置页把它标为「无法访问」。恢复连接后，下一次扫描会更新它。
- 移除文件夹会一并删除它的文件记录、搜索条目和向量。每个文件夹都可以单独从零重建。

## 应用

在「本地」搜索时，匹配的应用排在前面，带原有图标和「应用」标记。输入名称开头、片段、词首或首字母：`vsc` 找 Visual Studio Code。驼峰命名的大写字母也算词首（`mac` 找 MyMacCleaner，`mt` 找 MacTap）。按 `Enter` 启动。

| 平台 | 应用来源 |
|---|---|
| Windows | 开始菜单，包括记事本、计算器、画图、终端、设置等系统自带的商店应用。自带应用支持中英文名，与系统语言无关，如 `notepad` 或 `jsb` 都能找到记事本。 |
| macOS | `/Applications` 及下级目录，包括「实用工具」和厂商目录。`活动监视器` 或 `huodong` 都能找到 Activity Monitor。界面为中文时显示应用的中文名。 |
| Linux | `.desktop` 条目，`Keywords=` 和 `GenericName=` 作为别名。 |

**应用文件夹。** 在「设置 → 本地文件 → 应用文件夹」添加其他安装位置，包括外接硬盘。macOS 读取 `.app`，Windows 读取快捷方式和程序（跳过卸载和更新程序），Linux 读取桌面条目和 AppImage。外接盘断开时应用暂时隐藏，重新接入后恢复。

**拼音。** 支持全拼和首字母：`wx` 或 `weixin` 找微信，`wangyiyun` 找网易云音乐，`txhy` 找腾讯会议。多音字也能匹配（`cq` 和 `zq` 都能找到「重庆」）。可在设置中关闭。

**别名。** 内置中英文产品名和常用缩写：`lark` 找飞书，`weixin` 也能找到以 WeChat 安装的微信；`ps`、`ae`、`ppt` 对应 Adobe Photoshop 2026、After Effects 和 PowerPoint，Adobe 的缩写取自图标上的字样。也可以在设置里每行加一条规则，如 `proxy = clash`。别名和原名匹配方式相同，包括拼音。

应用列表在唤出窗口时刷新（最多每分钟一次），后台每 30 分钟也刷新一次。图标有缓存，安装或更新应用时重新读取。

## GitHub Stars

1. 创建一个 GitHub 个人访问令牌，不需要任何 scope。
2. 在设置里填入。magpie 会先验证再保存。

之后 magpie 同步已加星仓库的名称、描述、topics 和 README 全文。取消加星的仓库在下次同步时移除。README 用 ETag 增量获取，内容有变化才重新生成向量。

- 用排序按钮或 `Shift+Tab` 切换相关度、加星时间和星数。结果显示最后一次 push 的时间。
- 「更换令牌」替换令牌，「断开连接」删除本机的令牌和 Stars 索引。Stars 索引也可以从零重建。
- 令牌被撤销或过期时，Stars 页和设置会提示更换，启动时也不再用失效的令牌同步。

## Web：书签和历史

「Web」页读取本机所有浏览器用户配置里的书签和历史，浏览器开着时新增的书签和访问也能搜到。按磁盘上的配置结构自动发现浏览器：

- Chromium 系：Chrome、Edge、Brave、Vivaldi、Arc、Opera、Helium。
- Firefox 系：Firefox、LibreWolf、Zen、Floorp、Waterfox。
- 暂不支持 Safari。

可以按标题、网址和书签文件夹查找。历史保留每个配置里访问最多的页面，常去的排在前面。关键词没有命中时，最多显示三条标为「可能相关」的语义结果。同一网址在多个浏览器出现时合并为一行，显示各自的图标。

按 `Shift+Tab` 在全部、书签和历史之间切换，按 `Enter` 用默认浏览器打开。任意标签页都可以用 `Ctrl+Enter` 打开输入的网址，或用浏览器搜索输入的文字。

## 剪贴板历史

默认关闭。开启后，magpie 在自己的本地数据库里保存复制过的文本和图片。搜索框为空时显示最近的剪贴项。图片带缩略图，也可以用文字描述来找。

| 按键 | 操作 |
|---|---|
| `Enter` | 重新复制。 |
| `Shift+Enter` | 粘贴到刚才的应用。 |
| `Shift` 加 `↑`/`↓` | 多选，再按 `Enter` 合并复制。 |
| `Ctrl+Delete`（macOS 为 `⌘⌫`） | 删除选中的剪贴项。 |
| `Ctrl+P` | 置顶，自动清理时保留。 |

可以按条数（500、2,000 或不限）和时间（7 天、30 天或永久）限制历史。设置里的「清空历史」要点两次确认，置顶的剪贴项也会删除。

**密钥打码。** 在 Windows 和 macOS 上，密码管理器标为机密的内容不会记录。普通剪贴项里能识别的密钥会打码：GitHub、OpenAI、AWS、Slack 密钥，JWT，私钥，`password =` 或 `API_KEY:` 后的值，以及形似生成密码、混合三类字符的单个字符串。打码保留头尾，中间显示 `****`。行尾或 `Ctrl+K` 里的「显示完整内容」可以查看原文，窗口失焦后重新遮挡。复制和粘贴使用原文。MCP 客户端只会收到打码后的内容。

## 搜索框命令

直接在搜索框输入。计算或转换类命令按 `Enter` 复制结果；打开、修改或执行类命令会先显示可选操作。

| 用途 | 示例 |
|---|---|
| 计算和单位 | `3*(5+2)^2`、`0xff + 1`、`100 mb to gb`、`32 f to c` |
| 日期和时间戳 | `today + 30d`、`2026-10-01 - today`、`until 2026-10-01`、`tomorrow + 3 months`。单独输入 `2026-10-01` 显示星期和相隔天数。`now`、`ts 1700000000`。 |
| 时区 | `东京时间`、`tokyo time`、`time in new york`、`3pm pst to beijing`、`9am to london`（从本地时间换算）。离线可用，计入夏令时。只输入 `tokyo` 这样的城市名仍按普通搜索处理。 |
| UUID、密码和颜色 | `uuid`，`pwd 24`（密码学安全的随机数），`#ff6600`（色块和 RGB、HSL 值）。 |
| 文本和编码 | `upper`、`lower`、`trim`、`slug`、`lines`（去重、排序）、`count`（字数、词数、行数）、`b64`、`unb64`、`url`、`unurl`、`unicode`、`html`。可以带文字（`slug Hello World`），也可以单独运行来处理剪贴板。`半角`、`全角` 转换字母、数字和符号，中文句子标点保留全角。 |
| JSON 和命名 | `json` 格式化并保留键顺序，`json min` 压成一行，`json sort` 按键排序。解析失败时显示出错位置，从日志复制的转义 JSON 会先解开。`snake`、`kebab`、`camel`、`pascal`、`title` 转换命名风格：`snake MyMacCleaner` → `my_mac_cleaner`。 |
| 哈希和令牌 | `md5`、`sha1`、`sha256`。`jwt` 在本机解码头部和载荷，显示到期时间。 |
| 二维码、取字、对比 | `qr` 识别剪贴板图片里的二维码，或把输入的文字生成二维码。`ocr` 读取剪贴板图片上的文字（需开启 OCR）。`diff` 逐行比较最近两次复制的文本（需开启剪贴板历史）。 |
| 表情和符号 | `:fire` 或 `:火` 查表情。`:arrow`、`:乘`、`:rmb`、`:cmd` 查 →、×、¥、⌘。`:sym` 列出全部。 |
| 倒计时和随机 | `timer 25m 开会` 到时发通知。`timer` 列出运行中的计时器，按 `Enter` 全部停止。`random 1 100`、`pick 火锅 烧烤 麻辣烫`、`dice`、`coin`。 |
| 笔记 | 在设置里指定 Markdown 笔记文件。`note 明天回邮件` 后按 `Enter` 追加一行带时间的笔记，并提示保存位置。在「本地」的「全部」范围单独输入 `note`，列出最新 20 条，按 `Enter` 复制。 |
| 网站搜索 | `gh magpie` 搜 GitHub，`g …` 搜 Google，`bd …` 搜百度。在设置里按 `前缀 = 带 {q} 的 URL` 修改或添加。 |
| 路径和下载 | `D:\Projects`、`~/Downloads`、`%APPDATA%`、`$HOME/.config`，带不带引号都行。路径存在时可以打开文件夹或定位文件。`dl` 或 `最近下载` 列出最近下载完成的文件，下载目录不必加入索引。 |
| 系统和网络 | `sys`：CPU、内存和磁盘剩余空间。`ip`：直接从网卡读取本机地址，实体网卡排在 WSL、Docker 等虚拟网卡前。 |
| 音量 | `vol` 查看，`vol 40` 设为 40%，`vol +10`、`vol -10` 调整。也可用 `mute`、`unmute`、`静音`、`取消静音`。结果显示调整前后的值，按 `Enter` 生效。 |
| 系统操作 | 用中英文名称查找锁屏、睡眠、重启、关机、清空回收站、切换深色模式。`lock`、`锁屏`、`sp` 都能找到锁屏。重启、关机、清空回收站要按两次 `Enter`。 |
| 系统设置 | `wifi`、`bluetooth`、`display`、`sound`、`power`、`default apps`、`uninstall`、`printer` 等打开对应页面，也认 `蓝牙`、`显示`、`分辨率`、`声音`、`电源`、`默认应用`、`卸载`、`打印机`。`卸载` 和 `存储` 仅限 Windows，macOS 只列本机有的面板，Linux 需要 GNOME Settings。 |
| 进程和端口 | `kill chrome` 按名字查进程和内存占用。`top` 或 `内存` 按内存排序，`cpu` 按当前 CPU 用量排序，同名进程显示合计。`port 3000` 或 `kill :3000` 查看监听端口的进程。按两次 `Enter` 结束进程。不列 magpie 自己和系统进程。 |
| 金额大写和拼音 | `大写 1234.56` → 壹仟贰佰叁拾肆元伍角陆分。`py 重庆` → *chóng qìng*。银行、长大等常用词按词语读音，其余多音字取最常见读音。 |

### 农历和节气

- `农历` 或 `nl`：今天的农历、生肖年、节日和节气。
- `农历 2026-10-1`：指定公历日期的农历。阿拉伯数字表示公历，中文数字表示农历。
- `农历 八月十五`、`农历 腊月廿三`、`农历 中秋`：下一次对应的公历日期和相隔天数。
- `节气`：下一个节气。`节气 清明`：下一次清明。
- 覆盖 1900 到 2100 年，离线可查，不含法定假日和调休。

二十四节气当天上午 9 点后，会发一条带古诗的通知。每个节气五联诗，逐年轮换，120 联都对照出版文本核过。当天那联诗也会出现在搜索框下的提示里。Windows 上点通知可打开对应节气的查询。中文界面默认开启，可在「设置 → 通用」调整。

## 使用搜索窗口

### 预览

按 `→` 打开预览：带高亮的文件正文、完整图片、视频镜头、README 开头或完整剪贴内容。按 `←` 关闭。

- 预览在搜索窗口旁边单独的面板里打开；Linux 的 Wayland 桌面上仍在搜索窗口里面。
- 屏幕宽度不小于 1336 像素时，搜索窗口保持在屏幕正中；更窄时，搜索窗口和预览作为整体居中。
- 没有可预览内容的文件显示所在目录、大小和修改时间。浏览器留有下载来源时，预览可以打开来源网页。
- Web 预览显示站点、Firefox 留下的摘要、书签位置和时间，以及本地保留的访问次数、最早和最近访问时间。

### 操作菜单

`Ctrl+K`（macOS 为 `⌘K`）打开选中结果的操作：

- 打开、定位文件、复制路径或文件本身、在终端中打开所在目录。
- 在已装的编辑器里打开：VS Code、Cursor、Trae、Zed、Sublime Text 等。
- 移到回收站（再按一次 `Enter` 确认）。
- Windows 上以管理员身份运行应用。
- 复制 clone 命令或 Markdown 链接、保存剪贴板图片、置顶或删除剪贴项、结束进程。

`Ctrl+E`（`⌘E`）用「设置 → 本地文件」里为该文件类型指定的应用打开。没有指定的类型使用系统默认编辑方式。

### 空搜索框

- **最近打开：** 开启后，每个标签页列出你从这里打开过的内容。「本地」还会列出本周新增或修改的已索引文件。
- **置顶文件夹：** 在「设置 → 本地文件」按顺序置顶最多四个文件夹，可以不在索引里。它们排在「本地」最上方，按 `Enter` 打开。
- **日期：** 搜索框右侧显示日期和星期，中文界面还显示农历、节日和节气。
- **提示：** 每次打开窗口，搜索框下方换一条功能或快捷键提示。
- **旧收藏：** 默认关闭，在「设置 → 通用」开启。每天显示不同的旧书签（Web）、已加星仓库（Stars），「本地」两种都显示。优先选往年同一天收藏的，其次选至少半年前收藏、且没从 magpie 打开过的。结果显示收藏时间，`Ctrl+K` →「不再提醒这条」可以移除。

日期、提示和旧收藏都可以分别关闭。

### 标签页和范围

每个标签页带图标。范围（GitHub Stars 里是排序）作为一组放在标签页一行的右侧；窗口太窄放不下时，移到搜索框下面。在「设置 → 通用 → 范围的位置」可以让它一直在搜索框下面。

搜索框后面会用主题的强调色淡淡地显示当前标签页的图标；在「本地」里显示当前范围的图标。在「设置 → 通用 → 背景图标」可以关闭。

### 工作现场

在结果上按 `Ctrl+K` →「加入工作现场」，把文件、网页、应用或仓库放进新的或已有的工作现场。输入它的名字按 `Enter`，就能一起打开。找不到的项目会单独提示，其余照常打开。名字支持拼音，`ws`、`gzxc` 或 `工作现场` 列出全部。导出设置时也会带上。

### 脚本命令

把脚本放到「设置 → 脚本命令」指定的目录，开头用 Raycast 的脚本注释（`@raycast.title`、`@raycast.mode`、`@raycast.argument1` 等）。加上 `@magpie.keyword tr` 后，输入 `tr 你好` 就把「你好」作为参数传入。按 `Enter` 运行。

解释器由 shebang 或后缀决定，支持 PowerShell、bash、Python、Node 等。脚本在自己的目录下运行，超过一分钟会连同子进程一起停止。

## 快捷键

macOS 上，搜索窗口里的 `Ctrl` 也可以用 `Cmd`。

| 快捷键 | 操作 |
|---|---|
| `Alt+Space` | 打开或收起搜索窗口，可在设置里改键。 |
| `Ctrl+Alt+Space`（macOS 为 `Option+Shift+Space`） | 搜索其他应用里选中的文字。 |
| `↑` `↓` / `PgUp` `PgDn` | 选择结果 / 翻页。 |
| `Enter` | 默认操作：打开、定位、启动、复制或执行选中的操作。执行后清空搜索框（按 `Esc` 收起则保留）。 |
| `Ctrl+Enter` | 打开输入的网址，或用浏览器搜索输入的文字。 |
| `Ctrl+C` / `Ctrl+Shift+C` | 复制路径、网址或剪贴项文本 / 复制文件本身。 |
| `Ctrl+K` | 操作菜单。方向键选择，`Enter` 执行，`Esc` 关闭。 |
| `Ctrl+E` | 用为该文件类型指定的应用编辑文件。 |
| `Tab` | 按设置的顺序切到下一个标签页。 |
| `Ctrl+1` … `Ctrl+9` | 按位置切换标签页，可改用 Alt 或关闭。 |
| `Shift+Tab` | 切换「本地」或 Web 的范围，或切换 Stars 排序。 |
| `→` / `←` | 打开 / 关闭预览（光标需在输入末尾）。 |
| `Shift+Enter` | 把选中的剪贴项粘贴到刚才的应用。 |
| `Shift` 加 `↑`/`↓` | 在剪贴板页扩展多选。 |
| `Ctrl+Delete`（macOS 为 `⌘⌫`） | 删除选中的剪贴项。 |
| `Alt+,` 或 `Ctrl+,`（macOS 为 `⌘,`） | 在设置和搜索之间切换。 |
| `Esc` | 依次关闭操作菜单、清除图片查询、关闭设置、收起窗口。 |
| 拖入、粘贴或选取图片 | 搜索画面相似的本地图片和视频镜头。 |

划词搜索快捷键可以单独修改或移除。macOS 上需要在「系统设置 → 隐私与安全性 → 辅助功能」允许 magpie；缺少权限时会提示，并提供打开该页面的按钮。

### 命令行和 Wayland

再次运行 `magpie` 时，参数会交给已经运行的实例。可以写进脚本，或绑到窗口管理器的快捷键：

- `magpie --toggle` 打开或收起窗口。
- `magpie --source clips` 打开指定标签页：`local`、`stars`、`web` 或 `clips`。
- `magpie --query "发票"` 预填搜索文字，可与 `--source` 一起用。
- `magpie --query "发票" --preview` 同时打开第一个结果的预览。

Wayland 上由桌面管理全局快捷键。sway 和 Hyprland 上，magpie 通过 IPC 绑定快捷键并让窗口浮动，不改配置文件，在设置里改键时也会更新绑定。niri、GNOME 和 KDE 上，在「设置 → 唤出快捷键」查看要绑定的命令；niri 会给出要加入 `config.kdl` 的几行。

## 设置和外观

从托盘进入设置，可以调整标签页顺序和默认页、开机启动、快捷键、搜索限制和模型下载，也可以设置每次唤出都回到默认标签页。

- **窗口：** 出现在鼠标所在显示器的中上方并置顶，拖动标签栏可以移动。macOS 上在当前 Space 唤出，包括全屏应用所在的空间；常驻菜单栏，不出现在 Dock 和 Cmd-Tab 列表。失焦隐藏在 macOS 默认开启，在 Windows 和 Linux 默认关闭，方便从其他窗口拖文件进来。
- **主题：** 跟随系统，或在色块里选十七种之一：浅色、深色、纸张、纸张深色、霓虹、等离子、峡湾、晨雾、荧光、蜜桃、墨（高对比）、藏青、绿屏、七十年代、液态玻璃、液态玻璃·浅，以及颜色随一天的时间变化的极光。新安装默认用纸张深色。
- **语言：** 整个界面和托盘菜单都有简体中文和英文，默认跟随系统。
- **导出和导入：** 一键导出、导入全部设置。导出文件不含 GitHub 令牌和 MCP 连接凭据。
- **诊断：** 设置里可以查看模型状态和版本号，打开报问题时用的本地日志。
- **更新：** 启动时和之后每 24 小时检查一次。有新版本时，托盘菜单出现更新入口，托盘图标、设置入口和「关于」出现红点。在设置里选择安装，更新程序先验证 minisign 签名，再替换当前版本。

<p align="center"><img src="docs/img/themes.png" width="762" alt="同一次搜索分成十七格，每格一种主题，标有中英文名"><br><sub>全部主题；右上角的纸张深色是默认主题</sub></p>

## 隐私和搜索原理

**一切都在本机。**

- ONNX 模型下载后离线运行。下载显示进度并支持断点续传。设置里可切换到 `hf-mirror.com`；Hugging Face 和镜像都不可用时，从 magpie 自己的 GitHub Releases 下载，ffmpeg 也从这里下载。
- 书签和历史直接读取浏览器的本地文件，不需要浏览器 API 或账号。
- 搜索内容不写入日志。
- 索引是用户目录下的一个 SQLite 文件。

**排序。** 关键词结果来自 SQLite FTS5（BM25），语义结果来自本机的 `multilingual-e5-small`，两边通过倒数排名融合。模型支持 100 多种语言，可以用中文找英文文档和代码，反过来也行。

- 长文档和 README 按约 1,600 字符分块，相邻块有重叠，按最相关的块排名。关键词命中显示带高亮的上下文。
- 向量放在内存里，一次查询的向量计算约 5 毫秒。模型预热时可以照常用关键词搜索。
- 常打开或最近打开的结果有少量加权。记录只留在本机，权重随时间衰减，匹配程度仍是主要依据。

**CPU。** 每个模型（包括 OCR）默认最多用 4 个 CPU 线程。可在设置里选 1、2、4、8 或所有核心，即时生效。

## AI 助手（MCP）

magpie 可以通过本机 HTTP 服务，把索引提供给 Claude Code、Cursor 等 MCP 客户端。服务默认关闭。

1. 在设置里开启「MCP 服务（给 AI 助手用）」。
2. 点「复制 Claude Code 命令」，粘贴到终端运行：

```sh
claude mcp add --transport http magpie http://127.0.0.1:端口/mcp --header "Authorization: Bearer 令牌"
```

Claude Code 做过端到端测试。其他客户端使用相同的 URL 和 `Authorization` 请求头，具体以各自文档为准。

<details>
<summary>其他客户端的配置</summary>

- Cursor（`.cursor/mcp.json`）：`{ "mcpServers": { "magpie": { "url": "http://127.0.0.1:端口/mcp", "headers": { "Authorization": "Bearer 令牌" } } } }`
- VS Code（`.vscode/mcp.json`）：`{ "servers": { "magpie": { "type": "http", "url": "http://127.0.0.1:端口/mcp", "headers": { "Authorization": "Bearer 令牌" } } } }`
- Codex CLI（`~/.codex/config.toml`）：`[mcp_servers.magpie]` 下写 `url = "http://127.0.0.1:端口/mcp"` 与 `http_headers = { Authorization = "Bearer 令牌" }`
- Gemini CLI（`~/.gemini/settings.json`）：`mcpServers.magpie` 用 `httpUrl` 加 `headers`
- 只支持 stdio 的客户端（如 Claude Desktop 的本地配置）：用 `npx mcp-remote http://127.0.0.1:端口/mcp --header "Authorization: Bearer 令牌"` 桥接

</details>

三个只读工具：

- `search`：搜索 `local`、`stars`、`bookmarks`、`history` 或 `clips`。本地搜索支持窗口里的筛选写法（`ext:pdf`、`>10mb`、`7d`、`in:文件夹`），排序也一样。
- `read_file`：读取已索引的文本，包括 PDF、Office 和 OCR 文本，默认最多 20,000 字符。路径必须在已索引目录内。
- `recent`：最近从 magpie 打开的项目。

**安全。** 服务只监听 `127.0.0.1`，随机选一个端口后沿用。每次请求都需要首次开启时生成的令牌，「换新令牌」会作废旧令牌。非本机的 `Host` 和浏览器 `Origin` 会被拒绝。端口和令牌不随设置导出。终端设置了 `HTTP_PROXY` 时，把 `127.0.0.1` 加入 `NO_PROXY`。

## 开发

需要 Rust、Node 和 pnpm，以及 WebView2 或 WebKit 运行时（Windows 11 和 macOS 自带）。

```sh
pnpm install
pnpm tauri dev              # 开发
pnpm tauri build            # 发布构建
cargo test -p magpie-core   # 核心测试
```

Linux 上先运行一次 `scripts/fetch-onnxruntime.sh`，把微软的 ONNX Runtime 放到打包目录。开发时用 `ORT_DYLIB_PATH="$PWD/src-tauri/lib/libonnxruntime.so" pnpm tauri dev`。

| 目录 | 用途 |
|---|---|
| `core/` | Rust 库：SQLite 和 FTS5、GitHub 同步、目录索引、浏览器、剪贴板和应用数据源、e5 和 SigLIP 向量、混合排序。 |
| `src-tauri/` | Tauri 外壳：命令、托盘、全局快捷键、窗口、剪贴板监听、更新。 |
| `src/` | React 界面。 |

向量以 L2 归一化的 `f32` BLOB 存在 SQLite 里。搜索在内存中对所有向量算点积，召回率 100%，分到多个 CPU 核上算：13.7 万分块 10 毫秒，200 万分块 94 毫秒。同一文件的向量放在一起，文件改了只替换它自己的；启动后在后台加载。规模再大时，可以在同一个数据库文件上用 `sqlite-vec`。

## 路线图

- 搜索 Twitter/X 的点赞记录，使用平台的数据导出档案，无需付费 API。

## 致谢

感谢在 [GitHub Issues](https://github.com/newdee/magpie/issues) 报告问题和提出建议的朋友。

<a href="https://github.com/Tikas"><img src="https://github.com/Tikas.png" width="40" height="40" alt="Tikas" title="Tikas"/></a>
<a href="https://github.com/Hyphen-H"><img src="https://github.com/Hyphen-H.png" width="40" height="40" alt="Hyphen-H" title="Hyphen-H"/></a>
<a href="https://github.com/qczlight"><img src="https://github.com/qczlight.png" width="40" height="40" alt="qczlight" title="qczlight"/></a>

## 协议

[MITNC-1.0](LICENSE)
