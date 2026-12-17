# magpie

[English](README.md) · [功能介绍](https://dfine.tech/magpie/?lang=zh)

magpie 是一个开源的桌面搜索工具，也可以用来启动应用。按 `Alt+Space` 打开搜索窗口，就能查找指定文件夹里的文件、在 GitHub 收藏的仓库、浏览器里的书签和历史记录，以及之前复制过的内容。

文件可以按名字或正文搜索。开启语义搜索后，记得图片里有什么就可以直接描述，也可以拖入一张图找相似图片，或者定位到视频里的某个镜头。索引存在本机，搜索模型也在本机运行。

<p align="center">
  <a href="https://github.com/newdee/magpie/releases/download/v0.6.14/magpie-demo.mp4">
    <img src="docs/img/magpie-demo.gif" width="640" alt="magpie 演示，包含搜索、截图和视频 OCR，以及搜索框命令"></a>
  <br>
  <sub><a href="https://github.com/newdee/magpie/releases/download/v0.6.14/magpie-demo.mp4">完整演示（含声音）</a> · 60 秒 · 2.3 MB</sub>
</p>

## 安装和上手

在 [GitHub Releases](https://github.com/newdee/magpie/releases) 下载对应的安装包。Windows 提供 NSIS 安装程序，macOS 提供适用于 Apple Silicon 的 DMG，Linux 提供 AppImage、DEB 和 RPM。Linux 版自带微软的 ONNX Runtime，支持 Ubuntu 22.04 及更新版本，以及其他使用 glibc 2.35 或更高版本的发行版。

Mac 上也可以用 Homebrew 安装。macOS 版本自 v0.1.24 起使用 Developer ID 签名并通过 Apple 公证，升级后保留已授予的文件夹访问权限。

Homebrew 6 首次使用第三方源时，需要先将它设为信任。

```sh
brew tap newdee/tap
brew trust --tap newdee/tap
brew install --cask newdee/tap/magpie
```

升级这个 cask 时用完整名称 `brew upgrade newdee/tap/magpie`，也可以用 `brew upgrade --greedy` 升级全部 cask。Homebrew 官方库里还有一个同名应用，运行 `brew upgrade magpie` 可能把本应用换成另一个。也可以直接通过 magpie 更新。

1. 从托盘或菜单栏打开 magpie，或按 `Alt+Space`。在「设置 → 本地文件」添加想搜索的文件夹。
2. 按 `Tab` 在本地、Stars、Web 和剪贴板之间切换。已装应用会出现在「本地」。要搜索收藏的仓库，在设置里连接 GitHub。要找之前复制的内容，先开启剪贴板历史。
3. 用方向键选中结果。按 `→` 查看预览，按 `Enter` 执行默认操作，按 `Ctrl+K` 打开该结果的操作菜单。

首次启动时，magpie 会询问是否开启语义搜索。开启后会下载约 500 MB 的文本模型，下载期间可以照常用关键词搜索。约 200 MB 的图片模型会等到首次索引图片、视频或剪贴板图片时再下载。

关闭语义搜索时，搜索按关键词匹配，视频按文件名列出。在「设置 → 通用」可以随时切换，也可以从设置或托盘菜单暂停模型，释放内存（Windows 上约 0.8 GB）。暂停后用关键词搜索，直到恢复或重启。这个选项推出之前已经安装的版本，升级后语义搜索保持开启。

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

## 数据源（`Tab` 键切换）

### 本地文件

- **文本和文档。** 约 80 种文本和代码格式可以搜全文，文件大小上限可设为 4、16、64 MB 或不限。支持 Word、Excel 和 PowerPoint（`docx`、`xlsx`、`pptx`）。PDF 由 [pdf-inspector](https://github.com/firecrawl/pdf-inspector) 解析。扫描页需要开启 OCR 和「扫描版 PDF」才可按正文搜索，文件名始终可搜。
- **压缩包和其他文件。** 输入 ZIP 包内的文件名，可以找到压缩包。支持文件名可读的加密 ZIP，也能读取 Windows 自带压缩工具生成的中文文件名。预览会列出包内文件并定位到命中项。其他压缩包、二进制文件和无法解析的格式按文件名索引。
- **范围和筛选。** 点选范围或按 `Shift+Tab` 切换全部、文本、图片、视频、文件夹和回收站（macOS 上是废纸篓）。关键词可搭配扩展名（`ext:pdf` 或 `.md`）、大小（`>10mb`、`<500kb`）、修改时间（`7d`、`2w`、`3m`、`1y`）和目录（`in:projects`）。例如 `发票 ext:pdf 30d` 搜近 30 天修改过的 PDF 发票。
- **回收站。** 回收站范围按名字或删除前所在的文件夹搜索已删除的文件和文件夹。每一行显示原位置、删除时间、类型和大小。按 `Enter` 放回原处；原处已有同名文件时，以"名字 (2)"放回。放回后的提示写出它放到了哪个文件夹。操作菜单还可以放回到别的文件夹、在回收站中显示、复制原路径、永久删除（按两次 `Enter`）。在"全部"范围里，结果最后一行提示回收站里还有几个匹配，在这一行按 `Enter` 进入回收站范围。回收站只在搜索时读取，不建索引。macOS 上读取废纸篓需要完全磁盘访问权限，范围里会提示怎么打开。magpie 移到废纸篓的文件自己带着原位置。别处删除的文件由 Finder 记下原位置，但要过一会儿才记，所以刚删的文件可能显示"原位置未知"，这时按 `Enter` 会让你选文件夹。外接磁盘的废纸篓只在回收站范围里读取，"全部"里的提示不读。FAT 和 exFAT 磁盘不记录文件何时进的废纸篓，所以那里的文件不显示删除时间，原位置显示"原位置未知"。
- **文件夹。** 这个范围只列出含有已索引文件的文件夹。结果显示路径和文件数，预览列出里面最新的文件，按 `Enter` 在文件管理器中打开。文件夹名称支持前缀、词首、首字母、子串和拼音匹配。输入多个词时，每个词都要能匹配名称。

**图片。** 用文字描述图片内容，比如「海边日落」，就能通过 SigLIP 2 搜到画面相符的照片，支持多种语言。也可以拖入、粘贴或选取一张图来找相似图片。结果显示缩略图，以图搜图还会显示余弦相似度百分比。索引中遇到图片、视频或剪贴板图片时才会加载图片模型。

**视频。** 开启镜头搜索后，magpie 每秒抽取两帧，用 Rust 实现的直方图比较识别镜头切换，再用 SigLIP 为代表帧生成向量。视频范围同时显示文件名和画面匹配结果。镜头结果带缩略图和时间范围（如 `3:24 – 3:42`）。默认播放器为 VLC、mpv、PotPlayer 或 MPC 时，按 `Enter` 从命中位置播放。

视频解码优先用系统安装的 ffmpeg，缺失时从 magpie 自己的 GitHub Releases 下载静态版。设置可查看 ffmpeg 状态、关闭镜头搜索或调整解码线程和硬件解码。预览优先显示已索引的镜头。镜头索引还没完成时，若本机已有 ffmpeg，会显示一帧画面。预览不会触发下载。[ffmpeg 源码和 GPL 构建](https://ffmpeg.org/download.html)（gyan.dev、evermeet.cx 和 johnvansickle.com）。

**OCR。** 在设置中开启「图片文字（OCR）」后，可以搜索图片和视频画面中的中英文，包括截图里的报错、视频字幕、幻灯片和代码。可选 PP-OCRv4（约 15 MB）或识别更准确的 PP-OCRv6 small（约 30 MB）。OCR 和独立的「扫描版 PDF」选项默认关闭。

选中 PDF 后，操作菜单可以复制或保存为 Markdown，按页转换标题、列表和表格，默认保存在 PDF 旁边。开启 OCR 时会识别扫描页，关闭时会标出这些页。

### GitHub Stars

在设置里填入 GitHub 个人访问令牌（无需 scope）。magpie 会先验证令牌，再同步已加星仓库的名称、描述、topics 和 README 全文。取消加星会在同步时移除。README 用 ETag 增量获取，内容有变化才重新生成向量。

用排序按钮或 `Shift+Tab` 切换相关度、加星时间和星数。结果会显示最后一次 push 的时间。设置里可以更换令牌，也可以断开连接，删除本机的令牌和 Stars 索引。令牌被撤销或过期时，Stars 页和设置会提示更换，启动时也不再用失效的令牌同步。

### 应用启动

在「本地」搜索时，匹配的应用排在前面，带原有图标和「应用」标记。输入名称开头、任一单词的开头、首字母或中间片段，按 `Enter` 启动。比如 `vsc` 找 Visual Studio Code，`mac` 找 MyMacCleaner，`mt` 找 MacTap，驼峰命名的大写字母也算词首。

- **Windows。** 读取开始菜单，也支持记事本、计算器、画图、终端、设置等系统自带的商店应用。Windows 自带应用支持中英文名搜索，与系统语言无关，例如 `notepad` 或 `jsb` 都能找到记事本。
- **macOS。** 读取 `/Applications` 和下级目录，包括「实用工具」和厂商目录。应用可以用本地化名称搜索，比如 `活动监视器` 或 `huodong` 都能找到 Activity Monitor。界面为中文时会显示应用的中文名。
- **Linux。** 读取 `.desktop`，也用其中的 `Keywords=` 和 `GenericName=` 作为别名。
- **自定义应用文件夹。** 在「设置 → 本地文件 → 应用文件夹」添加其他安装位置，例如外接硬盘。macOS 读取 `.app`，Windows 读取快捷方式和程序（跳过卸载和更新程序），Linux 读取桌面条目和 AppImage。索引以应用为单位。外接盘断开时应用暂时隐藏，重新接入后恢复。

中文应用支持全拼和首字母，例如 `wx` 或 `weixin` 找微信、`wangyiyun` 找网易云音乐、`txhy` 找腾讯会议。多音字也能匹配，比如 `cq` 和 `zq` 都能找到「重庆」。可在设置中关闭拼音匹配。

内置别名包括中英文产品名和常用缩写。`lark` 能找到飞书，`weixin` 也能找到以 WeChat 安装的微信，`ps`、`ae`、`ppt` 分别对应 Adobe Photoshop 2026、After Effects 和 PowerPoint。也可以在设置里每行加一条规则，例如 `proxy = clash`。别名和原名用同样的匹配方式，包括拼音。

Adobe 应用的缩写取自对应图标上的字样。应用列表会在唤出窗口时刷新（最多每分钟一次），后台每 30 分钟也会刷新。图标使用缓存，安装或更新应用时重新读取。

### Web（书签和历史）

「Web」页直接读取浏览器在本机的各个用户配置。支持 Chromium 系浏览器（Chrome、Edge、Brave、Vivaldi、Arc、Opera、Helium 等）和 Firefox 系浏览器（Firefox、LibreWolf、Zen、Floorp、Waterfox 等），按磁盘上的配置结构自动发现。浏览器打开时新增的书签和访问记录也能搜到。暂不支持 Safari。

可以按标题、网址和书签文件夹路径查找。历史记录保留每个配置中访问最多的页面，常去的页面优先。关键词没有命中时，最多显示三条标为「可能相关」的语义结果。同一网址在多个浏览器出现时合并为一行，并显示各自的图标。

按 `Shift+Tab` 在全部、书签和历史之间切换，按 `Enter` 用默认浏览器打开。任意标签页都可以用 `Ctrl+Enter` 直接打开输入的网址，或用浏览器搜索输入的文字。

### 剪贴板历史

默认关闭。开启后，magpie 在自己的本地数据库里保存复制过的文本和图片。「剪贴板」页在搜索框为空时显示最近复制的内容，图片带缩略图，也可以用文字描述来找。

`Enter` 重新复制，`Shift+Enter` 粘贴到刚才的应用，`Shift` 加方向键可多选，再按 `Enter` 合并复制，或用 `Ctrl+Delete`（macOS 为 `⌘⌫`）删除。`Ctrl+P` 置顶剪贴项，自动清理时会保留。可按条数（500、2,000 或不限）和时间（7 天、30 天或永久）限制历史，也可以在设置里清空全部历史，需要点两次确认。清空时置顶的剪贴项也会删除。

在 Windows 和 macOS 上，密码管理器标为机密的剪贴内容不会记录。普通剪贴项里能识别的密钥会打码，比如 GitHub、OpenAI、AWS、Slack 密钥、JWT、私钥、`password =` 或 `API_KEY:` 后的值，以及整条内容是一个混合三类字符、形似生成密码的字符串。

打码会保留内容的头尾，中间显示为 `****`。用行尾或操作菜单里的「显示完整内容」可以查看原文，失焦后重新遮挡。复制、粘贴使用原文。MCP 客户端只会收到打码后的内容。

## 搜索和索引

关键词搜索用 SQLite FTS5（BM25），语义搜索用本机的 `multilingual-e5-small`，两边的排序通过倒数排名融合。模型支持 100 多种语言，可以用中文找英文 README 或代码，也可以反过来搜。

较长的文档和 README 按约 1,600 字符分块，相邻块有重叠，每块生成一个向量。文档按最相关的片段排名，关键词命中会显示带高亮的上下文，截断处用省略号表示。向量放在内存里，一次查询的向量计算约 5 毫秒。模型预热时可以继续按关键词搜索。

常打开或最近打开的结果会获得少量加权。这些记录只留在本机，权重随时间衰减，匹配程度仍是主要依据。

### 索引范围和隐私

- **文件夹。** magpie 只递归扫描你添加的文件夹，遵守 `.gitignore`（包括 Git 仓库之外的目录），跳过隐藏文件，且不会通过符号链接扫描到所选目录之外。重复或互相嵌套的文件夹不能添加。「添加常用位置」会列出下载、桌面、截图，以及 Windows 上微信和 QQ 接收文件的位置，显示文件数，按勾选结果添加。
- **文件变化。** 监听器在几秒内收到变动，只重读受影响的路径。启动、手动刷新和定期扫描会同步增删改。默认每 30 分钟全量扫描一次，可以调间隔、关闭或点「立即重扫」。
- **Git worktree。** 已索引主检出目录时，会跳过对应的 linked worktree。如果 worktree 是索引范围内的唯一副本，就照常收录。可在设置中关闭此规则。
- **CPU 和存储。** 文本、图片和 OCR 模型默认各用最多 4 个 CPU 线程，可设为 1、2、4、8 或所有核心，即时生效。索引保存在用户目录下的 SQLite 文件里。移除目录会一并删除它的文件记录、搜索条目和向量。每个目录和 Stars 索引都可以单独重建。
- **本机处理。** ONNX 模型下载后可离线运行。浏览器数据来自本地文件，无需浏览器 API 或账号。搜索内容不写入日志。模型下载显示实时进度并支持断点续传。设置里可切换到 `hf-mirror.com`。如果 Hugging Face 和镜像都不可用，会自动从 magpie 自己的 GitHub Releases 下载，ffmpeg 也从这里下载。

## 搜索框命令

直接在搜索框输入下面的例子。计算或转换的结果可以按 `Enter` 复制，打开、修改或执行一类命令会先显示可选操作。

| 用途 | 输入示例 |
|---|---|
| 计算和单位 | `3*(5+2)^2`、`0xff + 1`、`100 mb to gb`、`32 f to c` |
| 日期和时间戳 | `today + 30d`、`2026-10-01 - today`、`until 2026-10-01`、`tomorrow + 3 months`。单独输入 `2026-10-01` 可查星期和相隔天数。`now` 和 `ts 1700000000` 可用于时间戳转换。 |
| 时区 | `东京时间`、`tokyo time`、`time in new york`、`3pm pst to beijing`、`9am to london`（从本地时间换算）。离线可用，自动计入夏令时。只输入 `tokyo` 这样的城市名仍按普通搜索处理。 |
| UUID、密码和颜色 | `uuid` 生成 ID，`pwd 24` 用密码学安全的随机数生成密码，`#ff6600` 显示色块和 RGB、HSL 值。 |
| 文本和编码 | `upper`、`lower`、`trim`、`slug`、`lines`（去重、排序）、`count`（字数、词数、行数）、`b64`、`unb64`、`url`、`unurl`、`unicode`、`html`。可以带参数，如 `slug Hello World`，也可以单独运行文本命令来处理剪贴板。`半角`、`全角` 转换字母、数字和符号，中文句子标点保留全角。 |
| JSON 和命名 | `json` 格式化并保留键顺序，`json min` 压成一行，`json sort` 按键排序。解析失败时会显示行号和列号，从日志复制的转义 JSON 会先解开。`snake`、`kebab`、`camel`、`pascal`、`title` 转换命名风格，例如 `snake MyMacCleaner` → `my_mac_cleaner`。 |
| 哈希和令牌 | `md5`、`sha1`、`sha256` 计算文本哈希。`jwt` 在本机解码头部和载荷，显示到期时间。 |
| 二维码、取字和对比 | `qr` 可识别剪贴板图片中的二维码，也可把输入的文字生成二维码图片。先开启 OCR，再输 `ocr` 可读取剪贴板图片上的文字。`diff` 逐行比较最近两次复制的文本，需要开启剪贴板历史。 |
| 表情和符号 | `:fire` 或 `:火` 查表情，`:arrow`、`:乘`、`:rmb`、`:cmd` 查 →、×、¥、⌘，`:sym` 列出符号。点击或按 `Enter` 复制。 |
| 倒计时和随机 | `timer 25m 开会` 启动倒计时，结束时发通知。单独输入 `timer` 列出运行中的计时器，按 `Enter` 全部停止。`random 1 100`、`pick 火锅 烧烤 麻辣烫`、`dice`、`coin` 用于随机选择。 |
| 笔记 | 在设置里指定 Markdown 笔记文件。输入 `note 明天回邮件` 后按 `Enter`，追加一行带时间的笔记，提示「已记下」和保存位置后收起窗口。在「本地」页的「全部」范围单独输入 `note`，可查看最新 20 条笔记，选中后按 `Enter` 复制。 |
| 网站搜索 | `gh magpie` 搜 GitHub，`g …` 搜 Google，`bd …` 搜百度。可以在设置里按 `前缀 = 带 {q} 的 URL` 修改或添加规则。 |
| 路径和下载 | `D:\Projects`、`~/Downloads`、`%APPDATA%`、`$HOME/.config`，也可粘贴带引号的路径。路径存在时可以打开文件夹或定位文件。`dl` 或 `最近下载` 列出最近下载完成的文件，下载目录不必加入索引，照常支持文件操作。 |
| 系统和网络 | `sys` 查看 CPU、内存和磁盘剩余空间。`ip` 直接从网卡读取本机局域网地址，实体网卡排在 WSL、Docker 等虚拟网卡前，离线可用。 |
| 音量 | `vol` 查看输出音量，`vol 40` 设为 40%，`vol +10`、`vol -10` 调高或调低。`mute`、`unmute` 和 `静音`、`取消静音` 也可用。结果显示调整前后的音量，按 `Enter` 生效。 |
| 系统操作 | 用中英文名称查找锁屏、睡眠、重启、关机、清空回收站、切换深色模式。`lock`、`锁屏`、`sp` 都能找到锁屏。重启、关机、清空回收站需要按两次 `Enter`。 |
| 系统设置 | `wifi`、`bluetooth`、`display`、`sound`、`power`、`default apps`、`uninstall`、`printer` 等打开对应页面，也认 `蓝牙`、`显示`、`分辨率`、`声音`、`电源`、`默认应用`、`卸载`、`打印机` 等中文词。`卸载` 和 `存储` 仅限 Windows，macOS 只列本机有的面板，Linux 需要 GNOME Settings。 |
| 进程和端口 | `kill chrome` 按名字查进程和内存占用。`top` 或 `内存` 按内存排序，`cpu` 按当前 CPU 用量排序，同时显示同名进程的合计。`port 3000` 或 `kill :3000` 看哪些进程在监听端口。按两次 `Enter` 结束进程。列表排除 magpie 自己和系统进程。 |
| 金额大写和拼音 | `大写 1234.56` 得到「壹仟贰佰叁拾肆元伍角陆分」。`py 重庆` 得到带声调的 *chóng qìng*。银行、长大等常用词按词语读音输出，其余多音字取最常见读音。 |

### 农历和节气

`农历` 或 `nl` 查看今天的农历、生肖年、节日和节气。`农历 2026-10-1` 查指定公历日期，也可以用 `农历 八月十五`、`农历 腊月廿三` 或 `农历 中秋` 查下一次对应的公历日期和相隔天数。`节气` 查下一个节气，`节气 清明` 查下一次清明。阿拉伯数字表示公历，中文数字表示农历。覆盖 1900 到 2100 年，离线可查，不含法定假日和调休。

二十四节气当天上午 9 点后会发一条带古诗的通知。每个节气有五联诗，逐年轮换，120 联均对照出版文本核过。当天那联诗也会在搜索框下的提示中出现。Windows 上点击通知可打开 magpie 的对应节气查询。中文界面默认开启，可在「设置 → 通用」调整。

## 浮窗和日常操作

**预览与操作。** 按 `→` 查看带高亮的文件正文、完整图片、视频镜头、README 开头或完整剪贴内容。预览在搜索窗口旁边单独的面板里打开（Linux 的 Wayland 桌面上仍在搜索窗口里面）。屏幕宽度不小于 1336 像素时，搜索窗口在屏幕正中；屏幕更窄时，搜索窗口和预览作为整体居中。没有可预览内容的文件会显示所在目录、大小和修改时间。浏览器留有下载来源时，可以从预览打开来源网页。Web 预览会显示站点、Firefox 留下的摘要、书签位置和时间，以及本地保留的访问次数、最早和最近访问时间。

按 `Ctrl+K`（macOS 为 `⌘K`）打开操作菜单，可以用默认应用打开、定位文件、复制路径或文件、在终端中打开文件所在目录，或在 VS Code、Cursor、Trae、Zed、Sublime Text 等已装编辑器中打开文件。移到回收站需要按两次 `Enter`。Windows 上还可用管理员身份运行应用。菜单也能复制 clone 命令或 Markdown 链接、保存剪贴板图片、置顶或删除剪贴项，以及结束进程。

`Ctrl+E`（macOS 为 `⌘E`）用「设置 → 本地文件」中为该文件类型指定的应用打开。未指定的类型使用系统默认编辑方式。

**空搜索框。** 开启「最近打开」后，每个标签页会列出你从这个标签页打开过的内容。「本地」也会列出索引中本周新增或修改的文件。在「设置 → 本地文件」可按顺序置顶最多四个文件夹，可以是索引之外的目录。它们出现在本地列表最上方，选中后按 `Enter` 打开。空搜索框右侧默认显示日期和星期，中文界面还显示农历、节日和节气。每次打开窗口，搜索框下方会换一条功能或快捷键提示。日期和提示可以分别关闭。每个标签页带图标。范围（GitHub Stars 里是排序）作为一组放在标签页一行的右侧；窗口太窄放不下时，移到搜索框下面；在「设置 → 通用 → 范围的位置」可以让它一直在搜索框下面。搜索框后面会用主题的强调色淡淡地显示当前标签页的图标；在本地文件里显示当前范围（文本、图片、视频、文件夹、回收站）的图标。在「设置 → 通用 → 背景图标」可以关闭。

**旧收藏。** 这项功能默认关闭。在「设置 → 通用」开启后，每天会显示不同的旧书签和已加星仓库。Web 显示书签，Stars 显示仓库，本地两种都显示。优先选往年同一天收藏的记录，其次选至少半年前收藏、且未从 magpie 打开过的记录。结果会显示收藏时间，用 `Ctrl+K` →「不再提醒这条」可以移除这条推荐。

**工作现场。** 在结果上按 `Ctrl+K`，把常一起打开的文件、网页、应用和仓库加入现有工作现场，或新建一个。输入名字按 `Enter` 就能一起打开。找不到的项目会单独提示，其余照常打开。名字支持全拼和首字母，`ws`、`gzxc` 或 `工作现场` 可列出全部。导出设置时也会带上。

**脚本命令。** 把脚本放到「设置 → 脚本命令」的目录，开头用 Raycast 的脚本注释格式（`@raycast.title`、`@raycast.mode`、`@raycast.argument1` 等）。加上 `@magpie.keyword tr` 后，可以输入 `tr 你好` 来传入参数「你好」。按 `Enter` 才会运行。解释器由 shebang 或后缀决定，支持 PowerShell、bash、Python、Node 等。脚本在自己的目录下运行，超过一分钟时会连同子进程一起停止。

**窗口和设置。** 窗口出现在鼠标所在的显示器上，默认位于屏幕中上方并置顶，可拖动标签栏调整位置。macOS 上可以在当前 Space 唤出，包括全屏应用所在的空间。macOS 版常驻菜单栏，不出现在 Dock 或 Cmd-Tab 列表。失焦隐藏在 macOS 默认开启，在 Windows 和 Linux 默认关闭，方便从其他窗口拖文件进来。

从托盘进入设置，可以调整标签页顺序和默认页、开机启动、快捷键、搜索限制和模型下载。也可以设置每次唤出时都回到默认标签页。主题可以跟随系统，也可以在色块里选十七种之一：浅色、深色、纸张、纸张深色、霓虹、等离子、峡湾、晨雾、荧光、蜜桃、墨（高对比）、藏青、绿屏、七十年代、液态玻璃、液态玻璃·浅，以及颜色随一天的时间变化的极光。新安装默认用纸张深色。整个界面和托盘菜单都有简体中文和英文，默认跟随系统。

<p align="center"><img src="docs/img/themes.png" width="762" alt="同一次搜索分成十七格，每格一种主题，标有中英文名"><br><sub>全部主题；右上角的纸张深色是默认主题</sub></p>

设置可一键导出和导入。导出文件不包含 GitHub 令牌和 MCP 连接凭据。设置中也可以查看模型状态、版本号，以及打开报问题时用到的本地日志。

**更新。** 启动时检查更新，常驻期间每 24 小时检查一次。发现新版本后，托盘图标、设置入口提示和「关于」会出现红点，托盘菜单也会增加更新入口。可在设置中选择安装，更新程序会先验证 minisign 签名，再替换当前版本。

## 快捷键

| 快捷键 | 操作 |
|---|---|
| `Alt+Space` | 打开或收起搜索窗口，可在设置里改键。 |
| `↑` `↓` / `PgUp` `PgDn` | 选择结果或翻页。 |
| `Enter` | 打开网页或仓库、定位文件、启动应用、复制剪贴项或执行选中的操作。执行后清空搜索框，按 `Esc` 收起则保留输入。 |
| `Ctrl+Enter` | 用默认浏览器打开输入的网址或搜索输入的文字。 |
| `Ctrl+C` / `Ctrl+Shift+C` | 复制路径、网址或剪贴项文本 / 复制文件本身。 |
| `Ctrl+K` | 打开结果的操作菜单。方向键选择，`Enter` 执行，`Esc` 关闭。 |
| `Ctrl+E` | 用为该文件类型指定的应用编辑选中的文件。 |
| `Ctrl+Alt+Space` | 搜索其他应用中已选中的文字。macOS 用 `Option+Shift+Space`。 |
| `Tab` | 按设置的顺序切到下一个标签页。 |
| `Ctrl+1` … `Ctrl+9` | 按位置切换标签页，可改用 Alt 或关闭。 |
| `Shift+Tab` | 切换本地或 Web 的搜索范围，或切换 Stars 排序。 |
| `Shift+Enter` | 把选中的剪贴项粘贴到刚才的应用。 |
| `Shift` 加 `↑` 或 `↓` | 在剪贴板页扩展多选。 |
| `Ctrl+Delete`（macOS 为 `⌘⌫`） | 删除选中的剪贴项。 |
| `→` / `←` | 展开或收起预览。展开时光标需在输入末尾。 |
| `Alt+,` 或 `Ctrl+,`（macOS 为 `⌘,`） | 在设置和搜索之间切换。 |
| `Esc` | 依次关闭操作菜单、清除图片查询、关闭设置或收起窗口。 |
| 拖入、粘贴或选取图片 | 搜索画面相似的本地图片或视频镜头。 |

macOS 上，搜索窗口里的 `Ctrl` 也可以用 `Cmd`。划词搜索快捷键可单独修改或移除。macOS 上需要在「系统设置 → 隐私与安全性 → 辅助功能」允许 magpie，缺少权限时会提示，并提供打开该设置页的按钮。

### 命令行和 Wayland

再次运行 `magpie` 时，参数会交给已经运行的实例。可以把命令绑到窗口管理器的快捷键上，也可以写进脚本。

- `magpie --toggle` 打开或收起窗口。
- `magpie --source clips` 打开指定标签页，可用 `local`、`stars`、`web`、`clips`。
- `magpie --query "发票"` 打开时预填搜索文字，可与 `--source` 一起使用。
- `magpie --query "发票" --preview` 同时打开第一个结果的预览。

Wayland 上由桌面绑定快捷键。sway 和 Hyprland 上，magpie 通过 IPC 绑定快捷键并让窗口浮动显示，无需改配置文件。在设置里改键时也会更新绑定。niri、GNOME 和 KDE 上，可以在「设置 → 唤出快捷键」查看要绑定的命令。niri 会显示需要加入 `config.kdl` 的几行。

## AI 助手（MCP）

magpie 可以通过本机 HTTP 服务把索引提供给 Claude Code、Cursor 等 MCP 客户端。服务默认关闭。在设置里开启「MCP 服务（给 AI 助手用）」，点「复制 Claude Code 命令」，再粘贴到终端运行。

```sh
claude mcp add --transport http magpie http://127.0.0.1:端口/mcp --header "Authorization: Bearer 令牌"
```

其他客户端使用相同的 URL 和 `Authorization` 请求头。

- Cursor（`.cursor/mcp.json`）：`{ "mcpServers": { "magpie": { "url": "http://127.0.0.1:端口/mcp", "headers": { "Authorization": "Bearer 令牌" } } } }`
- VS Code（`.vscode/mcp.json`）：`{ "servers": { "magpie": { "type": "http", "url": "http://127.0.0.1:端口/mcp", "headers": { "Authorization": "Bearer 令牌" } } } }`
- Codex CLI（`~/.codex/config.toml`）：`[mcp_servers.magpie]` 下写 `url = "http://127.0.0.1:端口/mcp"` 与 `http_headers = { Authorization = "Bearer 令牌" }`
- Gemini CLI（`~/.gemini/settings.json`）：`mcpServers.magpie` 用 `httpUrl` 加 `headers`
- 只会 stdio 的客户端（Claude Desktop 的本地配置属于这类）：用 `npx mcp-remote http://127.0.0.1:端口/mcp --header "Authorization: Bearer 令牌"` 桥接

Claude Code 做过端到端测试。其他客户端可参考上面的 URL 和请求头位置，具体设置以各自文档为准。

服务提供三个只读工具。

- `search` 搜索 `local`、`stars`、`bookmarks`、`history` 或 `clips`。本地搜索支持浮窗中的筛选写法（`ext:pdf`、`>10mb`、`7d`、`in:文件夹`），排序也和浮窗一致。
- `read_file` 读取文件的已索引文本，包括 PDF、Office 和 OCR 文本，默认最多 20,000 字符。路径需在已索引目录内。
- `recent` 列出最近从 magpie 打开的项目。

服务只绑定 `127.0.0.1`，随机选一个端口后沿用。每次请求都需要首次开启时生成的令牌。「换新令牌」会作废旧令牌。服务会拒绝非本机的 `Host` 和浏览器 `Origin`，端口和令牌不会随设置导出。如果终端设置了 `HTTP_PROXY`，请把 `127.0.0.1` 加入 `NO_PROXY`，让客户端直连本机服务。

## 从源码构建

需要 Rust、Node 和 pnpm，以及 WebView2 或 WebKit 运行时。Windows 11 和 macOS 自带对应的运行时。

```sh
pnpm install
pnpm tauri dev              # 开发
pnpm tauri build            # 发布构建
cargo test -p magpie-core   # 核心测试
```

Linux 上先运行一次 `scripts/fetch-onnxruntime.sh`，把微软的 ONNX Runtime 库放到打包目录。开发时用 `ORT_DYLIB_PATH="$PWD/src-tauri/lib/libonnxruntime.so" pnpm tauri dev` 指定库的位置。

## 架构

| 目录 | 用途 |
|---|---|
| `core/` | Rust 库，负责 SQLite 和 FTS5、GitHub 同步、目录索引、浏览器和剪贴板数据、应用列表、e5 和 SigLIP 向量，以及混合排序。 |
| `src-tauri/` | Tauri 外壳，负责命令、托盘、全局快捷键、窗口、剪贴板监听和更新。 |
| `src/` | 单窗口 React 界面。 |

向量以做过 L2 归一化的 `f32` BLOB 存在 SQLite 里。搜索在内存中对所有向量计算点积，数万分块时用时低于 15 毫秒，向量检索召回率为 100%。如果索引规模继续扩大，可在同一个数据库文件上使用 `sqlite-vec`。

## 路线图

- 支持搜索 Twitter/X 的点赞记录，使用平台的数据导出档案，无需付费 API。

## 致谢

感谢在 [GitHub Issues](https://github.com/newdee/magpie/issues) 报告问题和提出建议的朋友。

<a href="https://github.com/Tikas"><img src="https://github.com/Tikas.png" width="40" height="40" alt="Tikas" title="Tikas"/></a>
<a href="https://github.com/Hyphen-H"><img src="https://github.com/Hyphen-H.png" width="40" height="40" alt="Hyphen-H" title="Hyphen-H"/></a>
<a href="https://github.com/qczlight"><img src="https://github.com/qczlight.png" width="40" height="40" alt="qczlight" title="qczlight"/></a>

## 协议

[MIT](LICENSE)
