// Website copy in English and Simplified Chinese.
// Every Chinese character used here must exist in docs/fonts/MagpieKai.woff2.
// After changing Chinese copy, run `uv run scripts/site-fonts.py --check`; if it
// lists characters, rebuild the fonts with `--src <folder of source fonts>`.
window.CONTENT = {
  en: {
    "page.title": "magpie · Find what you forgot",
    "nav.how": "How it works",
    "nav.tour": "Features",
    "nav.try": "Try it",
    "nav.download": "Download",
    "theme.label": "Dark mode",
    "hero.tag": "desktop search · app launcher",
    "hero.title": null, // kept from the markup: it carries the drawn circle
    "hero.sub": "Press <kbd>Alt+Space</kbd>. Search by name, or by what you remember.",
    "hero.by": "Files, screenshots, video scenes, starred GitHub repositories, browser pages and the clipboard, in one box. It launches apps too. Indexing and search run on your computer.<small>Free · MIT · Windows / macOS / Linux</small>",
    "hero.download": "Download",
    "hero.source": "Source",
    "hero.hint": "keep scrolling",
    "how.title": "How it goes",
    "how.bound": "all of this, on your computer",
    "how.think": "a sunset… last month?",
    "how.row1": "Pictures/screenshots · 94% alike",
    "how.row2": "drone-coast.mp4 · the scene at 3:24",
    "how.query": "sunset over the sea",
    "caps": [
      ["You remember it. Roughly.", "A sunset photo, maybe from last month. Not the name, not the folder."],
      ["Press Alt+Space.", "The search box opens over whatever you are doing."],
      ["Say what you remember.", "Words for the picture, a line from the text, or a similar image dropped in."],
      ["magpie looks through everything.", "Files, images, video scenes, stars, bookmarks and the clipboard, in one index."],
      ["Found it.", "Indexing and search ran on your computer. The models work offline."]
    ],
    "film.title": "And for real",
    "film.lead": "A screen recording of the app itself.",
    "what.title": "What it looks through",
    "what.f.t": "Files",
    "what.f.d": "Filenames and the text inside about 80 formats, PDF and Office. The matching passage is highlighted.",
    "what.i.t": "Images",
    "what.i.d": "Describe the picture in your own words, drop in a similar one, or search the text in it with OCR.",
    "what.v.t": "Video scenes",
    "what.v.d": "Find the shot, not just the file. The result shows the time range of the scene.",
    "what.s.t": "GitHub stars",
    "what.s.d": "Your starred repositories, by name or by a line you remember from the README.",
    "what.w.t": "Bookmarks and history",
    "what.w.d": "Every profile of Chrome, Edge, Firefox and their relatives. One URL shows once.",
    "what.c.t": "Clipboard",
    "what.c.d": "Off until you turn it on. Passwords and keys in ordinary clips are masked.",
    "num.src": "search sources",
    "num.embed": "to embed a query",
    "num.local": "local indexing",
    "num.plat": "desktop platforms",
    "tour.title": "Up close",
    "tour.lead": "Every feature, with a screenshot of the real app.",
    "try.title": "Try the box",
    "try.lead": "This box runs magpie's arithmetic and unit conversion, ported from its calculator. Type your own.",
    "try.copied": "copied!",
    "try.enter": "Enter copies the result",
    "try.none": "Not a calculation. In magpie this would search your files, stars, pages and clipboard.",
    "rest.filter": "Filter these, the way magpie would: pdf, clipboard, timer…",
    "rest.none": "Nothing here matches. Try another word.",
    "k.offline": "offline",
    "k.query": "query",
    "end.line": "Next time you half-remember something, <i>press Alt+Space</i>.",
    "end.readme": "README",
    "end.copy": "copy",
    "end.copied": "copied!",
    "a.how": "How magpie finds a file",
    "a.q": "Search box",
    "a.film": "magpie demo video",
    "a.filter": "Filter the feature list",
    "g1.title": "Files, apps and saved items",
    "g1.sub": "Use <kbd>Tab</kbd> to switch between Local, Stars, Web and Clipboard.",
    "g2.title": "Search by content",
    "g2.sub": "Describe an image or scene, or search for text recognized by OCR.",
    "g3.title": "Commands in the search box",
    "g3.sub": "Type a calculation or a conversion. Press <kbd>Enter</kbd> to copy the answer.",
    "g4.title": "Workspaces and shortcuts",
    "g4.sub": "Group the items you open together, run a script, or revisit an older bookmark.",
    "g6.title": "MCP for AI assistants",
    "g6.sub": "Claude Code, Cursor and other MCP clients can search the same index through an optional local server.",
    "rest.title": "More features and settings",
    "rest.sub": "File actions, system commands, and options for indexing and the search window.",
    "g5.title": "What it keeps to itself",
    "stars.title": "GitHub star history",
    "stars.cta": "View on GitHub",
    "stars.aria": "{n} stars since {d}",
    "footer.built": "Built with Rust and Tauri"
  },
  zh: {
    "page.title": "magpie · 找回忘了的东西",
    "nav.how": "怎么找",
    "nav.tour": "功能介绍",
    "nav.try": "试一试",
    "nav.download": "下载",
    "theme.label": "深色模式",
    "hero.tag": "桌面搜索 · 应用启动器",
    "hero.title": "找回<em>忘了<svg viewBox=\"0 0 100 60\" preserveAspectRatio=\"none\" aria-hidden=\"true\"><ellipse pathLength=\"1\" cx=\"50\" cy=\"31\" rx=\"48\" ry=\"27\" transform=\"rotate(-3 50 31)\"/></svg></em>的东西",
    "hero.sub": "按 <kbd>Alt+Space</kbd>，按名字搜，或者说出你记得的样子。",
    "hero.by": "文件、截图、视频镜头、加星的 GitHub 仓库、浏览器页面和剪贴板，都在一个搜索框里，也能直接启动应用。索引和搜索都在本机运行。<small>免费 · MIT · Windows / macOS / Linux</small>",
    "hero.download": "下载",
    "hero.source": "源码",
    "hero.hint": "往下滚",
    "how.title": "一次查找的经过",
    "how.bound": "这一切都在你的电脑上",
    "how.think": "日落……上个月？",
    "how.row1": "图片/截图 · 相似度 94%",
    "how.row2": "drone-coast.mp4 · 3:24 那个镜头",
    "how.query": "海边的日落",
    "caps": [
      ["你记得它，大概记得。", "一张日落照片，好像是上个月的。名字和文件夹都想不起来。"],
      ["按 Alt+Space。", "搜索框出现在你正在用的窗口上面。"],
      ["说出你记得的样子。", "可以描述画面、输入正文里的一句话，或者拖入一张相似的图。"],
      ["magpie 翻遍所有地方。", "文件、图片、视频镜头、收藏、书签和剪贴板，都在同一份索引里。"],
      ["找到了。", "索引和搜索都在你的电脑上完成，模型离线运行。"]
    ],
    "film.title": "真机演示",
    "film.lead": "这一段是 magpie 本身的录屏。",
    "what.title": "它会翻哪些地方",
    "what.f.t": "文件",
    "what.f.d": "文件名，以及约 80 种文本格式和 PDF、Office 文档的正文。命中的段落会高亮。",
    "what.i.t": "图片",
    "what.i.d": "用自己的话描述画面，拖入一张相似的图，或者用 OCR 搜图里的文字。",
    "what.v.t": "视频镜头",
    "what.v.d": "找到的是镜头，不只是文件。结果会标出镜头的时间范围。",
    "what.s.t": "GitHub 收藏",
    "what.s.d": "加过星的仓库，可以按名字找，也可以输入 README 里记得的一句话。",
    "what.w.t": "书签和浏览历史",
    "what.w.d": "Chrome、Edge、Firefox 及其衍生浏览器的每个用户配置。同一网址只显示一次。",
    "what.c.t": "剪贴板",
    "what.c.d": "默认关闭，开启后才记录。普通条目里的密码和密钥会打码。",
    "num.src": "个搜索来源",
    "num.embed": "生成查询向量",
    "num.local": "本机索引",
    "num.plat": "个桌面平台",
    "tour.title": "凑近看",
    "tour.lead": "每个功能都配了真机截图。",
    "try.title": "试试这个搜索框",
    "try.lead": "这个框里的算术和单位换算移植自 magpie 的计算器，可以自己输入。",
    "try.copied": "已复制！",
    "try.enter": "按回车复制结果",
    "try.none": "这不是算式。在 magpie 里，它会去搜你的文件、收藏、网页和剪贴板。",
    "rest.filter": "像 magpie 一样筛一筛：pdf、剪贴板、农历……",
    "rest.none": "没有匹配的条目，换个词试试。",
    "k.offline": "离线",
    "k.query": "搜索词",
    "end.line": "下次只记得一半的时候，<i>按 Alt+Space</i>。",
    "end.readme": "使用说明",
    "end.copy": "复制",
    "end.copied": "已复制！",
    "a.how": "magpie 如何找到一个文件",
    "a.q": "搜索框",
    "a.film": "magpie 演示视频",
    "a.filter": "筛选功能列表",
    "g1.title": "文件、应用和收藏",
    "g1.sub": "按 <kbd>Tab</kbd> 在本地、Stars、Web 和剪贴板之间切换。",
    "g2.title": "按内容搜索",
    "g2.sub": "可以描述图像和镜头，也可以搜索 OCR 识别出来的文字。",
    "g3.title": "搜索框命令",
    "g3.sub": "输入算式或转换命令即可查看结果，按 <kbd>Enter</kbd> 复制。",
    "g4.title": "工作现场和快捷操作",
    "g4.sub": "可以一起打开一组项目、运行自己的脚本，也可以回看以前收藏的书签。",
    "g6.title": "通过 MCP 连接 AI 助手",
    "g6.sub": "开启本机 MCP 服务后，Claude Code、Cursor 等客户端可以查询同一份索引。",
    "rest.title": "其他功能和设置",
    "rest.sub": "文件操作、系统命令，以及索引和搜索窗口的设置。",
    "g5.title": "它守住的东西",
    "stars.title": "GitHub Star 趋势",
    "stars.cta": "在 GitHub 上查看",
    "stars.aria": "自 {d} 起共 {n} 颗星",
    "footer.built": "使用 Rust 和 Tauri 构建"
  }
};

// Feature cards, grouped by section.
window.FEATURES = {
  g1: [
    {
      img: "files.png",
      size: [1480, 676],
      // red-pen notes over the screenshot, in its own pixel coordinates
      note: {
        marks: '<path d="M960 -70 C 900 -40, 760 60, 640 230"/><path d="M612 210 L640 232 L652 198"/><ellipse cx="570" cy="252" rx="62" ry="30"/>',
        texts: [{ x: 1470, y: -64, end: true, en: "the passage that matched", zh: "命中的那一段" }]
      },
      tag: "Local files",
      tagZh: "本地文件",
      en: {
        t: "Local file search",
        d: "Add the folders you want to search. magpie searches filenames and reads about 80 text formats, as well as PDF and Office files. It highlights the matching passage. Search for a file inside a ZIP by name to find the archive, then preview the list of files."
      },
      zh: {
        t: "搜索本地文件",
        d: "添加想搜索的文件夹后，可以按文件名查找，也可以搜索约 80 种文本格式和 PDF、Office 文档的正文。命中的正文会高亮。输入 ZIP 包内的文件名可以找到压缩包，预览里能看包内列表。"
      }
    },
    {
      img: "apps.png",
      size: [1480, 364],
      tag: "App launcher",
      tagZh: "应用启动",
      en: {
        t: "Launch apps",
        d: "Type the beginning, middle or initials of an app name, such as vsc for Visual Studio Code, and press Enter. Chinese names match by pinyin and you can set aliases. Add an app folder to include programs on an external drive."
      },
      zh: {
        t: "启动应用",
        d: "输入应用名称的开头、片段或首字母，比如用 vsc 找 Visual Studio Code，按回车启动。中文名支持拼音，也可以自定义别名。添加应用文件夹后，装在外接盘上的应用也能搜到。"
      }
    },
    {
      img: "stars.png",
      size: [1480, 884],
      note: {
        marks: '<ellipse cx="1306" cy="44" rx="168" ry="34"/><path d="M1040 -70 C 1110 -60, 1160 -20, 1170 20"/><path d="M1146 2 L1170 24 L1186 -6"/>',
        texts: [{ x: 1020, y: -62, end: true, en: "by match, by date starred, by stars", zh: "按相关度、加星时间、星数排序" }]
      },
      tag: "GitHub stars",
      tagZh: "GitHub Stars",
      en: {
        t: "Search GitHub stars",
        d: "Search your starred repositories by name or by a phrase from a README. Results can be sorted by relevance, the date you starred them, or star count."
      },
      zh: {
        t: "搜索 GitHub 收藏",
        d: "可以按仓库名查找，也可以输入 README 里记得的一句话。结果可按相关度、加星时间或星数排序。"
      }
    },
    {
      img: "web.png",
      size: [1480, 780],
      tag: "Bookmarks + history",
      tagZh: "浏览器数据",
      en: {
        t: "Bookmarks and history",
        d: "magpie reads every profile from detected Chromium browsers such as Chrome and Edge, and Firefox-based browsers such as LibreWolf, Zen and Floorp. A URL appears once with icons for each browser. Frequent visits raise its rank."
      },
      zh: {
        t: "书签和浏览历史",
        d: "读取 Chrome、Edge 等 Chromium 系浏览器，以及 Firefox、LibreWolf、Zen、Floorp 等 Firefox 系浏览器的各个用户配置。同一网址合并显示，并标出来源浏览器。常访问的页面排得更靠前。"
      }
    },
    {
      img: "clipboard.png",
      size: [1480, 830],
      tag: "Clipboard",
      tagZh: "剪贴板",
      en: {
        t: "Clipboard history",
        d: "Enable local clipboard history to copy, paste or pin earlier entries. Paste can return directly to the app you were using. Clips marked confidential by password managers are skipped on Windows and macOS. Recognized passwords and keys in ordinary clips are masked."
      },
      zh: {
        t: "剪贴板历史",
        d: "剪贴板历史默认关闭，开启后只存在本机。旧条目可以重新复制、粘贴回原应用或置顶。Windows 和 macOS 上会跳过密码管理器标为机密的内容。普通条目里能识别的密码和密钥会打码。"
      }
    },
    {
      img: "clip-image.png",
      size: [1480, 364],
      tag: "Copied images",
      tagZh: "剪贴板图片",
      en: {
        t: "Copied images",
        d: "Copied images have thumbnails. Search by describing the picture, just as you would for an image file."
      },
      zh: {
        t: "复制过的图片",
        d: "复制过的图片带缩略图。和搜索图片文件一样，可以描述画面来找。"
      }
    },
    {
      img: "videos.png",
      size: [1480, 468],
      note: {
        marks: '<ellipse cx="96" cy="252" rx="78" ry="30"/><path d="M420 -60 C 340 -30, 240 120, 170 236"/><path d="M160 204 L168 240 L196 220"/>',
        texts: [{ x: 440, y: -56, en: "Enter plays from here", zh: "按回车从这里播放" }]
      },
      tag: "Video scenes",
      tagZh: "视频镜头",
      en: {
        t: "Find a scene in a video",
        d: "Search a description or drop in an image to find a matching shot. The result shows the time range. With a supported player, Enter starts playback there."
      },
      zh: {
        t: "查找视频镜头",
        d: "描述画面或拖入一张图片，可以找出匹配的镜头和时间范围。默认播放器支持跳转时，按回车从该位置播放。"
      }
    }
  ],
  g2: [
    {
      img: "images.png",
      size: [1480, 780],
      note: {
        marks: '<path d="M120 -60 C 150 -20, 190 40, 210 80"/><path d="M186 62 L210 84 L222 54"/><path d="M1300 -64 C 1330 -10, 1340 90, 1336 180"/><path d="M1316 156 L1336 184 L1354 156"/>',
        texts: [
          { x: 40, y: -72, en: "a photo like the one you want", zh: "一张差不多的照片" },
          { x: 1460, y: -76, end: true, en: "how alike", zh: "有多像" }
        ]
      },
      tag: "Images",
      tagZh: "图片",
      en: {
        t: "Find similar images",
        d: "Describe the image in your own language, or drop in a picture to find visually similar files. The image model runs locally."
      },
      zh: {
        t: "描述图片或以图搜图",
        d: "用中文、英文等语言描述画面，或者拖入一张图查找相似文件。图片模型在本机运行。"
      }
    },
    {
      img: "ocr.png",
      size: [1480, 364],
      tag: "Text in images",
      tagZh: "图片 OCR",
      en: {
        t: "Search text in screenshots",
        d: "Enable OCR in Settings to search Chinese and English text in images, such as an error message in a screenshot or a line from a chat."
      },
      zh: {
        t: "搜索截图里的文字",
        d: "在设置里开启 OCR 后，可以搜索图片上的中英文，比如截图里的报错信息或聊天记录。"
      }
    },
    {
      img: "ocr-video.png",
      size: [1480, 364],
      tag: "Text in videos",
      tagZh: "视频 OCR",
      en: {
        t: "Search text in videos",
        d: "OCR reads subtitles, slide text and code shown in video frames. With a supported player, the result opens at the scene where the text appears."
      },
      zh: {
        t: "搜索视频画面里的文字",
        d: "OCR 可以识别视频画面上的字幕、幻灯片文字和代码。播放器支持跳转时，打开结果会定位到文字所在的镜头。"
      }
    },
    {
      img: "crosslang.png",
      size: [1480, 884],
      tag: "Any language",
      tagZh: "跨语言",
      en: {
        t: "Search across languages",
        d: "Use a Chinese query to find an English README, or the reverse. The text model supports more than 100 languages."
      },
      zh: {
        t: "跨语言搜索",
        d: "可以用中文查英文 README，也可以用英文查中文资料。文本模型支持 100 多种语言。"
      }
    },
    {
      img: "preview.png",
      size: [2224, 754],
      tag: "Preview",
      tagZh: "预览",
      en: {
        t: "Preview a result",
        d: "<kbd>→</kbd> shows a highlighted text excerpt, a full image, a strip of video shots or the beginning of a README. A download can show its source site. A bookmark preview shows where and when it was saved and how often it was visited."
      },
      zh: {
        t: "预览搜索结果",
        d: "按 <kbd>→</kbd> 查看高亮正文、大图、视频镜头或 README 开头。下载文件可以显示来源站点，书签预览可以查看保存位置、收藏时间和访问次数。"
      }
    }
  ],
  g3: [
    {
      img: "calc.png",
      size: [1480, 362],
      tag: "Calculator",
      tagZh: "计算器",
      en: {
        t: "Calculations, units and dates",
        d: "Try 3*(5+2)^2, 0xff + 1, 100 mb to gb, 32 f to c, today + 30d or until 2026-10-01. The answer appears at the top. Press Enter to copy it."
      },
      zh: {
        t: "计算、单位换算和日期",
        d: "例如 3*(5+2)^2、0xff + 1、100 mb to gb、32 f to c、today + 30d 或 until 2026-10-01。结果显示在列表顶部，按回车复制。"
      }
    },
    {
      img: "color.png",
      size: [1480, 362],
      tag: "Generators",
      tagZh: "生成工具",
      en: {
        t: "Colors, UUIDs and passwords",
        d: "#ff6600 shows a swatch and the RGB and HSL values. Use uuid for a UUID, ts 1700000000 for a date, or pwd 24 for a password. The box also handles Base64 and URL encoding and decoding."
      },
      zh: {
        t: "颜色、UUID 和密码",
        d: "#ff6600 显示色块以及 RGB、HSL 值。uuid 生成 UUID，ts 1700000000 把时间戳转成日期，pwd 24 生成密码。也可以做 Base64 和 URL 编解码。"
      }
    },
    {
      img: "bang.png",
      size: [1480, 364],
      tag: "Web shortcuts",
      tagZh: "网页快捷词",
      en: {
        t: "Shortcuts for website search",
        d: "Type gh magpie to search GitHub, g followed by a query for Google, or bd for Baidu. Edit the prefixes in Settings or add your own, such as fy for a translation site."
      },
      zh: {
        t: "网站搜索快捷词",
        d: "输入 gh magpie 在 GitHub 上搜，g 加关键词搜 Google，bd 加关键词搜百度。前缀可以在设置中修改或新增，比如给翻译网站设一个 fy。"
      }
    },
    {
      img: "emoji.png",
      size: [1480, 446],
      tag: "Emoji",
      tagZh: "表情",
      en: {
        t: "Find emoji",
        d: "Type a colon and a keyword, such as :fire or :火. Click a result or press Enter to copy it."
      },
      zh: {
        t: "查找表情",
        d: "输入冒号加关键词，例如 :fire 或 :火。点击结果或按回车复制。"
      }
    }
  ],
  g4: [
    {
      img: "recall.png",
      size: [1480, 468],
      tag: "From long ago",
      tagZh: "旧收藏",
      en: {
        t: "Revisit older bookmarks and stars",
        d: "Enable this in Settings → General. When the box is empty, the palette suggests a different older bookmark and starred repo each day. It favors items from this date in a past year, then older items you haven't opened through magpie. Use the action menu to dismiss an item."
      },
      zh: {
        t: "回看以前的收藏",
        d: "在「设置 → 通用」开启后，空搜索框每天会推荐不同的旧书签和已加星仓库。优先选往年同一天收藏的内容，其次选几个月前收藏、还没从 magpie 打开过的内容。可以从操作菜单移除某条推荐。"
      }
    },
    {
      img: "workspace.png",
      size: [2224, 754],
      tag: "Workspaces",
      tagZh: "工作现场",
      en: {
        t: "Open a workspace",
        d: "Group the files, pages, apps and repos you use together. Type the workspace name and press Enter. magpie reports missing items and opens the rest."
      },
      zh: {
        t: "一起打开工作现场中的项目",
        d: "把经常一起用的文件、网页、应用和仓库放进同一个工作现场。输入工作现场的名称并按回车即可打开。找不到的项目会单独提示，其余照常打开。"
      }
    },
    {
      id: "scripts",
      tag: "Script commands",
      tagZh: "脚本命令",
      code: [
        "# @raycast.title Translate",
        "# @raycast.mode compact",
        "# @raycast.argument1 { \"type\": \"text\", \"placeholder\": \"text\" }",
        "# @magpie.keyword tr",
        "$ tr 你好"
      ],
      en: {
        t: "Run your own scripts",
        d: "Put a script in the scripts folder with a Raycast script-command header. The title becomes a command in the palette. Type any arguments after the keyword. Existing Raycast scripts use the same header format."
      },
      zh: {
        t: "运行自己的脚本",
        d: "把带 Raycast 脚本命令注释的脚本放进脚本目录，脚本标题就可以在搜索框里找到。参数写在触发词后面。已有的 Raycast 脚本使用同一种注释格式。"
      }
    },
    {
      img: "tips.png",
      size: [1480, 282],
      tag: "Tips",
      tagZh: "操作提示",
      en: {
        t: "Tips under the search box",
        d: "With an empty query, the line under the box cycles through shortcuts and features every few seconds."
      },
      zh: {
        t: "搜索框下的操作提示",
        d: "搜索框为空时，下方每隔几秒换一条提示，介绍快捷键或操作方法。"
      }
    },
    {
      // the same search in each theme, four tiles to a row, each named on
      // the tile (magpie-promo scripts/site-shots.mjs reads the list from
      // themes.ts); the pen points at the default, paper dark, top right,
      // clear of the tape on the corner (x > 1290)
      img: "themes.png",
      size: [1480, 954],
      note: {
        marks: '<path d="M1180 -30 C 1200 -14, 1214 -6, 1232 6"/>',
        texts: [{ x: 1170, y: -40, end: true, en: "the default", zh: "默认" }]
      },
      tag: "Themes",
      tagZh: "主题",
      en: {
        t: "Seventeen themes, or follow the system",
        d: "Settings → General shows each theme as a swatch: light and dark, two paper themes, neon, plasma, fjord, mist, volt, blush, ink (high contrast), navy, a green phosphor terminal, seventies, two liquid glass themes, and aurora, whose colours follow the time of day. A new install starts in paper dark, the black and cinnabar of the app icon. Every theme stays readable over a black or a white desktop."
      },
      zh: {
        t: "十七种主题，也可跟随系统",
        d: "「设置 → 通用」里每种主题是一个色块：浅色、深色、两种纸张、霓虹、等离子、峡湾、晨雾、荧光、蜜桃、墨（高对比）、藏青、绿屏终端、七十年代、两种液态玻璃，还有颜色随一天的时间变化的极光。新安装默认用纸张深色，和应用图标一样是黑底朱砂。每种主题放在黑色或白色桌面上都看得清。"
      }
    }
  ],
  g6: [
    {
      id: "mcp",
      tag: "MCP",
      code: [
        "$ claude mcp add --transport http magpie http://127.0.0.1:53928/mcp \\",
        "    --header \"Authorization: Bearer ••••••••••••••••\"",
        "$ claude mcp list",
        "magpie: http://127.0.0.1:53928/mcp (HTTP) - ✔ Connected"
      ],
      en: {
        t: "Connect an MCP client",
        d: "Enable MCP in Settings, then copy the command for Claude Code. Three read-only tools search with the palette's ranking, read a file's indexed text, or list recent items. The server is off by default. It listens on localhost and requires a token."
      },
      zh: {
        t: "连接 MCP 客户端",
        d: "在设置里开启 MCP，再复制 Claude Code 的连接命令。服务提供三个只读工具，可按搜索窗口的排序查找、读取文件的已索引文本，或查看最近打开的项目。服务默认关闭，只监听本机，需要令牌。"
      }
    }
  ],
  rest: {
    en: [
      ["Keyword and semantic search","magpie ranks keyword matches alongside matches by meaning. Long documents are indexed in passages, so a query can match text deep inside a file."],
      ["Ranking based on use","Frequently and recently opened items get a small boost. The local usage records decay over time, and match quality still comes first."],
      ["Copy from a result","<kbd>Ctrl+C</kbd> copies the path, URL or clip text. <kbd>Ctrl+Shift+C</kbd> copies the file so you can paste it as an attachment."],
      ["Format clipboard text","Type <code>json</code> to format the JSON on your clipboard. <code>upper</code>, <code>lower</code>, <code>slug</code>, <code>lines</code> and <code>count</code> also use copied text. Press Enter to copy the result."],
      ["Filter file results","Filter by extension (<code>ext:pdf</code>), size (<code>&gt;10mb</code>), age (<code>7d</code>) or folder (<code>in:projects</code>). Combine filters with a keyword, as in <code>invoice ext:pdf 30d</code>."],
      ["Append a note","<code>note buy milk</code> adds a timestamped line to a Markdown file you choose. Press Enter to save. magpie shows the file location before closing. In Local’s All scope, <code>note</code> alone lists the latest 20 notes. Press Enter to copy one."],
      ["Search selected text","Select text and press <kbd>Ctrl+Alt+Space</kbd> (<kbd>Option+Shift+Space</kbd> on macOS) to open magpie with that text. On macOS, allow magpie under Privacy &amp; Security → Accessibility."],
      ["Full-screen support on macOS","The palette opens on the current Space, even over a full-screen app. magpie stays in the menu bar without a Dock icon."],
      ["Command line and Wayland","<code>magpie --toggle</code>, <code>--source clips</code> and <code>--query …</code> control the running instance from a shortcut or script. magpie binds the shortcut on sway and Hyprland. On niri, GNOME and KDE, Settings shows what to bind."],
      ["Recently opened and changed files","If enabled, each tab lists what you've opened from it when the query is empty. Local also shows indexed files created or modified this week, including ones you haven't opened through magpie."],
      ["Git worktree indexing","If a checkout is already indexed, magpie can skip its linked worktrees in the indexed folders."],
      ["Indexing threads","Each model uses up to four CPU threads by default. You can choose 1, 2, 4, 8 or all cores. The setting applies immediately."],
      ["Refresh after file changes","A watcher reports changes so magpie can reread the affected paths within seconds. A periodic full scan checks for anything missed, at the interval you set."],
      ["Optional model downloads","On first launch, magpie asks before downloading models. Keyword search works with semantic search off, and videos are listed by name. Pause the models to free memory. The image model loads when the index contains an image, video or copied image."],
      ["Switch tabs by number","<kbd>Ctrl+1</kbd> through <kbd>Ctrl+9</kbd> (<kbd>⌘</kbd> on macOS) follow the tab order. In Settings you can use Alt instead or disable the shortcuts."],
      ["Hide when focus moves away","On macOS the palette hides when you click another window. Windows and Linux keep it visible by default so you can drag files in. The behavior is configurable."],
      ["App icons and video previews","Apps use their OS icons. Video previews show indexed shots, or a single frame while shot indexing is pending if ffmpeg is installed."],
      ["Start at login","Enable launch at login in Settings. magpie starts in the tray and opens with the summon shortcut."],
      ["Result actions","<kbd>Ctrl+K</kbd> (<kbd>⌘K</kbd> on macOS) opens actions for the result. Reveal a file, copy a path or file, run an app as administrator on Windows, copy a clone command or Markdown link, pin a clip, or end a process."],
      ["Choose an editor","<kbd>Ctrl+E</kbd> (<kbd>⌘E</kbd> on macOS) uses the app you choose for that file type, such as Photoshop for images. Other types use the system edit action."],
      ["JSON, hashes, JWT and QR codes","<code>json</code> keeps key order, <code>json min</code> compacts and <code>json sort</code> sorts keys. Parse errors show where they occur. Try <code>sha256</code>, <code>jwt</code> for local decoding and expiry, <code>snake MyMacCleaner</code> → <code>my_mac_cleaner</code>, or <code>qr</code> to make a copyable image."],
      ["Convert PDFs to Markdown","On a PDF result, use <kbd>Ctrl+K</kbd> to copy or save Markdown. It converts pages in order and includes headings, lists and tables. With OCR enabled, it reads scanned pages too."],
      ["System actions","Lock or sleep your computer, restart, shut down, empty the trash or switch dark mode. <code>lock</code>, <code>锁屏</code> and <code>sp</code> find lock screen. Restart, shutdown and emptying the trash require a second Enter."],
      ["Open a system settings page","Search in English or Chinese for pages such as <code>wifi</code>, <code>bluetooth</code>, <code>display</code>, <code>sound</code>, <code>uninstall</code> or <code>printer</code>. Uninstall is Windows-only. macOS lists the panes available on your system."],
      ["Open a path","Type an existing path such as <code>D:\\Projects</code>, <code>~/Downloads</code> or <code>%APPDATA%</code>. Enter opens a folder or reveals a file in its folder."],
      ["Adjust output volume","<code>vol</code> shows the level, <code>vol 40</code> sets it to 40%, and <code>vol +10</code> increases it. <code>mute</code> and <code>unmute</code> are also available. Press Enter to apply."],
      ["Find and end processes","<code>kill chrome</code> finds named processes and shows their memory use. <code>top</code> ranks by memory and <code>cpu</code> by CPU, with totals for processes of the same name. Press Enter twice to end a process. System processes and magpie are excluded."],
      ["Read text from a copied image","With an image on the clipboard and OCR enabled, type <code>ocr</code> to recognize its text. Press Enter to copy it."],
      ["Find a process by port","<code>port 3000</code> or <code>kill :3000</code> lists processes listening on the port. Press Enter twice to end the selected one."],
      ["Open in a terminal or editor","Use a file's <kbd>Ctrl+K</kbd> menu to open its folder in a terminal or the file in VS Code, Cursor, Trae, Zed or another installed editor. Moving the file to Trash or Recycle Bin requires a second Enter."],
      ["Recent downloads","<code>dl</code> lists completed files in Downloads, including when that folder is outside the index. Standard file actions are available."],
      ["Chinese financial numerals and pinyin","<code>大写 1234.56</code> gives 壹仟贰佰叁拾肆元伍角陆分 for invoices and contracts. <code>py 重庆</code> gives chóng qìng, including tone marks."],
      ["Offline Chinese calendar","<code>农历</code> shows today's lunar date, festivals and solar term. <code>农历 八月十五</code> and <code>农历 中秋</code> show the Gregorian date and days remaining. <code>节气</code> shows the next solar term. Covers 1900–2100 offline."],
      ["Solar term reminders","After 9 a.m. on the first day of each solar term, magpie sends a notification with a classical couplet that changes by year. The couplet also appears among that day's tips. Enabled by default in Chinese and adjustable in Settings."],
      ["Countdown timers","<code>timer 25m standup</code> starts a countdown and sends a notification when time is up. Type <code>timer</code> to list active countdowns."],
      ["Read QR codes and compare text","<code>qr</code> reads a QR code from the image on the clipboard. <code>diff</code> compares the last two copied texts line by line."],
      ["System information, random choices and text conversions","<code>sys</code> shows CPU, memory and free disk space. Use <code>random 1 100</code>, <code>pick</code>, <code>dice</code> or <code>coin</code> for random choices. <code>半角</code>, <code>全角</code>, <code>unicode</code> and <code>html</code> convert text."],
      ["Local IP and symbol lookup","<code>ip</code> shows the local network address offline. <code>:arrow</code>, <code>:乘</code> and <code>:rmb</code> find →, × and ¥. <code>:sym</code> lists all symbols."],
      ["Offline time zone conversion","Try <code>tokyo time</code> or <code>3pm pst to beijing</code>. The conversion accounts for daylight saving. A query like <code>tokyo</code> remains a regular search."],
      ["Install with Homebrew","On Homebrew 6, first run <code>brew tap newdee/tap</code> and <code>brew trust --tap newdee/tap</code>, then install with <code>brew install --cask newdee/tap/magpie</code>. For upgrades, use <code>brew upgrade newdee/tap/magpie</code> or <code>brew upgrade --greedy</code>. The short name <code>magpie</code> resolves to a different app. Each release is installed on a Mac before the cask is updated."],
      ["Update checks","magpie checks at startup and once a day while running. A red dot on the tray icon and About page indicates an available release. You choose when to install it."],
      ["English and Simplified Chinese","The palette and tray menu follow the system language by default. You can choose English or Simplified Chinese in Settings."],
      ["OCR for scanned PDFs","Enable the separate Scanned PDFs setting to recognize pages without a text layer. It defaults to off because large scans take time to process."],
      ["Open a query in the browser","<kbd>Ctrl+Enter</kbd> passes your input to the default browser. A URL opens directly, and other text becomes a web search. Web shows a shortcut hint after the query."],
      ["Settings pages","Settings opens to the current tab's page. Pages include General, Local Files, Web, GitHub Stars, Clipboard and About. Web lists the detected browsers."],
      ["Multiple displays","The palette opens on the display under the pointer."],
      ["Export and import settings","Export settings to a JSON file and import it on another machine. The export excludes the GitHub token."],
      ["Model download sources","Switch to hf-mirror.com in Settings. If Hugging Face and its mirror are unreachable, magpie downloads the models from its GitHub releases."],
    ],
    zh: [
      ["关键词和语义搜索","关键词和语义匹配结果一起排序。长文档按段建立索引，可以搜到正文深处的句子。"],
      ["按打开记录调整排序","常打开或最近打开的结果会获得少量加权。记录保存在本机，权重随时间降低，匹配程度仍是主要依据。"],
      ["复制搜索结果","<kbd>Ctrl+C</kbd> 复制路径、网址或剪贴文字。<kbd>Ctrl+Shift+C</kbd> 复制文件本身，可以当附件粘贴。"],
      ["处理剪贴板文字","单独输入 <code>json</code> 可以格式化刚复制的 JSON。<code>upper</code>、<code>lower</code>、<code>slug</code>、<code>lines</code> 和 <code>count</code> 也支持剪贴板输入，按回车复制结果。"],
      ["筛选文件结果","支持扩展名（<code>ext:pdf</code>）、大小（<code>&gt;10mb</code>）、修改时间（<code>7d</code>）和目录（<code>in:projects</code>）。例如 <code>发票 ext:pdf 30d</code> 查近 30 天改过的 PDF 发票。"],
      ["追加笔记","输入 <code>note 明天回邮件</code> 后按回车，会把一行带时间的笔记写入指定 Markdown 文件，显示保存位置后收起窗口。在「本地」页的「全部」范围单独输入 <code>note</code>，可查看最新 20 条，选中后按回车复制。"],
      ["划词搜索","在应用里选中文字后按 <kbd>Ctrl+Alt+Space</kbd>（macOS 为 <kbd>Option+Shift+Space</kbd>），magpie 会用选中的文字搜索。macOS 需要先在「隐私与安全性 → 辅助功能」授权。"],
      ["macOS 全屏支持","搜索窗口出现在当前 Space，包括全屏的浏览器或终端。magpie 常驻菜单栏，不显示 Dock 图标。"],
      ["命令行和 Wayland","<code>magpie --toggle</code>、<code>--source clips</code> 和 <code>--query …</code> 可以从快捷键或脚本控制正在运行的窗口。sway 和 Hyprland 上会自动绑定。niri、GNOME 和 KDE 上可在设置里查看绑定命令。"],
      ["最近打开和修改的文件","开启后，搜索框为空时各标签页会列出从该页打开过的内容。「本地」还会列出本周新增或修改的已索引文件，包括没从 magpie 打开过的文件。"],
      ["Git worktree 索引","主检出目录已索引时，magpie 可以跳过索引范围内的关联 worktree。"],
      ["索引线程数","每个模型默认最多用 4 个 CPU 线程。可设为 1、2、4、8 或所有核心，即时生效。"],
      ["文件变动后更新索引","目录监听器会报告变化，magpie 在几秒内重读受影响的路径。定期全量扫描负责同步遗漏的变化，间隔可调。"],
      ["按需下载和加载模型","首次启动时会询问是否开启语义搜索，确认后才下载模型。关闭时可用关键词搜索，视频按文件名列出。模型可暂停以释放内存。索引中有图片、视频或剪贴板图片时才会加载图片模型。"],
      ["数字键切换标签页","<kbd>Ctrl+1</kbd> 到 <kbd>Ctrl+9</kbd>（macOS 为 <kbd>⌘</kbd>）按标签栏顺序跳转。设置里可改用 Alt，也可以关闭。"],
      ["失焦时隐藏窗口","macOS 默认在点击其他窗口后收起。Windows 和 Linux 默认保持打开，方便把文件拖进来。可在设置中切换。"],
      ["应用图标和视频预览","应用显示系统里的原有图标。视频预览会显示已索引的镜头。镜头索引尚未完成时，如果已安装 ffmpeg，会显示一帧画面。"],
      ["登录时启动","在设置里开启后，magpie 登录时在托盘启动。需要时按快捷键打开窗口。"],
      ["结果操作菜单","按 <kbd>Ctrl+K</kbd>（macOS 为 <kbd>⌘K</kbd>）可打开结果的操作菜单，例如定位文件、复制路径或文件、在 Windows 上以管理员身份运行、复制 clone 命令或 Markdown 链接、置顶剪贴项、结束进程。"],
      ["为文件类型选择编辑器","<kbd>Ctrl+E</kbd>（macOS 为 <kbd>⌘E</kbd>）用为该文件类型指定的应用打开，例如用 Photoshop 编辑图片。未设置的类型使用系统默认编辑方式。"],
      ["JSON、哈希、JWT 和二维码","<code>json</code> 格式化并保留键顺序，<code>json min</code> 压成一行，<code>json sort</code> 按键排序。解析失败时会指出位置。还可用 <code>sha256</code>、<code>jwt</code>（本机解码并显示到期时间）、<code>snake MyMacCleaner</code> → <code>my_mac_cleaner</code>，或用 <code>qr</code> 生成可复制的图片。"],
      ["PDF 转 Markdown","选中 PDF 后按 <kbd>Ctrl+K</kbd>，可以复制或保存为 Markdown。转换按页进行，包含标题、列表和表格。开启 OCR 后可识别扫描页。"],
      ["系统操作","可以锁屏、睡眠、重启、关机、清空回收站或切换深色模式。<code>lock</code>、<code>锁屏</code> 和 <code>sp</code> 都能找到锁屏。重启、关机和清空回收站需要按两次回车。"],
      ["打开系统设置页面","用中英文名称查找 Wi-Fi、蓝牙、显示、声音、卸载、打印机等页面。卸载仅限 Windows，macOS 会列出本机有的设置面板。"],
      ["按路径打开","输入已有路径，例如 <code>D:\\Projects</code>、<code>~/Downloads</code> 或 <code>%APPDATA%</code>。按回车打开文件夹，或在文件管理器中定位文件。"],
      ["调整输出音量","<code>vol</code> 查看音量，<code>vol 40</code> 设为 40%，<code>vol +10</code> 调高音量，也可以输入 <code>静音</code> 和 <code>取消静音</code>。按回车生效。"],
      ["查找和结束进程","<code>kill chrome</code> 按名称查进程和内存占用。<code>top</code> 按内存排，<code>cpu</code> 按 CPU 排，也会显示同名进程的总用量。按两次回车结束进程。列表排除 magpie 和系统进程。"],
      ["读取剪贴板图片的文字","开启 OCR 后，复制一张图片，再输入 <code>ocr</code> 就能识别图中文字。按回车复制结果。"],
      ["按端口查进程","<code>port 3000</code> 或 <code>kill :3000</code> 列出监听该端口的进程。按两次回车可结束选中的进程。"],
      ["在终端或编辑器中打开","选中文件后用 <kbd>Ctrl+K</kbd> 在终端打开所在目录，或用 VS Code、Cursor、Trae、Zed 等已安装的编辑器打开文件。移到回收站需要再按一次回车。"],
      ["最近下载","<code>dl</code> 列出最近下载完成的文件。下载目录不必加到索引，列表仍支持常用的文件操作。"],
      ["金额大写和拼音","<code>大写 1234.56</code> 得到「壹仟贰佰叁拾肆元伍角陆分」，可用于报销或合同。<code>py 重庆</code> 得到带声调的 chóng qìng。"],
      ["离线农历查询","<code>农历</code> 查看今天的农历日期、节日和节气。<code>农历 八月十五</code> 或 <code>农历 中秋</code> 查对应的公历日期和相隔天数。<code>节气</code> 查下一个节气。离线覆盖 1900 到 2100 年。"],
      ["节气提醒","节气当天上午 9 点后会收到一条古诗通知，每年轮换。当天搜索框下的提示也会显示这联诗。中文界面默认开启，可在设置里调整。"],
      ["倒计时","<code>timer 25m 开会</code> 启动倒计时，结束时发通知。单独输入 <code>timer</code> 查看运行中的计时器。"],
      ["识别二维码和对比文字","<code>qr</code> 识别剪贴板图片里的二维码。<code>diff</code> 逐行比较最近复制的两段文字。"],
      ["系统信息、随机选择和文本转换","<code>sys</code> 查看 CPU、内存和磁盘剩余空间。<code>random 1 100</code>、<code>pick</code>、<code>dice</code>、<code>coin</code> 用于随机选择。<code>半角</code>、<code>全角</code>、<code>unicode</code>、<code>html</code> 用来转换文本。"],
      ["局域网地址和符号","<code>ip</code> 可以离线查看本机局域网地址。<code>:arrow</code>、<code>:乘</code>、<code>:rmb</code> 可查 →、×、¥，<code>:sym</code> 列出全部符号。"],
      ["离线时区换算","试试 <code>东京时间</code> 或 <code>3pm pst to beijing</code>，换算会计入夏令时。单独输入 <code>tokyo</code> 仍按普通搜索处理。"],
      ["通过 Homebrew 安装","Homebrew 6 首次使用时先运行 <code>brew tap newdee/tap</code> 和 <code>brew trust --tap newdee/tap</code>，再用 <code>brew install --cask newdee/tap/magpie</code> 安装。升级用完整名称 <code>brew upgrade newdee/tap/magpie</code>，或运行 <code>brew upgrade --greedy</code>。只写 <code>magpie</code> 会找到另一个同名应用。每次发布会先在 Mac 真机安装，再更新 cask。"],
      ["检查更新","启动时检查，常驻期间每天检查一次。有新版本时，托盘图标和「关于」页面显示红点，可以在方便时安装。"],
      ["英文和简体中文","搜索窗口和托盘菜单默认跟随系统语言，也可在设置里指定英文或简体中文。"],
      ["扫描版 PDF 的文字识别","启用独立的「扫描版 PDF」选项后，可以识别没有文字层的页面。由于大文件处理较慢，这项设置默认关闭。"],
      ["在浏览器中打开输入内容","<kbd>Ctrl+Enter</kbd> 把输入交给默认浏览器。网址会直接打开，其他文字用来搜索。「Web」页会在输入后显示快捷键提示。"],
      ["设置页面","设置分为通用、本地文件、Web、GitHub Stars、剪贴板和关于。打开设置时直接进入当前标签页对应的页面。「Web」设置会列出已发现的浏览器。"],
      ["多显示器","搜索窗口在鼠标所在的显示器上打开。"],
      ["导出和导入设置","可将设置导出为一个 JSON 文件，在另一台电脑上导入。导出不包含 GitHub 令牌。"],
      ["模型下载来源","可以在设置里切换到 hf-mirror.com。如果 Hugging Face 和镜像都不可用，magpie 会从自己的 GitHub Releases 下载模型。"],
    ],
  },
  g5: {
    en: [
      "<b>Selected folders.</b> magpie scans folders you add, respects .gitignore, skips hidden files and keeps symlink traversal inside the chosen folders. Add common places offers Downloads, Desktop, screenshots and, on Windows, files received in WeChat and QQ. You choose which to add.",
      "<b>Local index and models.</b> A SQLite file in your user profile holds the index. The search models run offline after download.",
      "<b>Local logs.</b> Logs contain errors and model status for bug reports. Search queries are excluded.",
      "<b>Clipboard and credentials.</b> magpie skips clips marked confidential on Windows and macOS. It masks recognized passwords and keys in regular clips, including in MCP results. The GitHub token stays out of settings exports.",
      "<b>Package and update signatures.</b> macOS builds use Developer ID signing and Apple notarization. The updater verifies the release signature before replacing the app."
    ],
    zh: [
      "<b>索引你选择的目录。</b>magpie 只扫描你添加的文件夹，遵守 .gitignore，跳过隐藏文件，且不会通过符号链接访问所选目录之外的位置。「添加常用位置」会提供下载、桌面、截图目录，以及 Windows 上微信和 QQ 接收文件的目录，由你勾选。",
      "<b>本机索引和模型。</b>索引存放在用户目录的 SQLite 文件里。搜索模型下载后可离线运行。",
      "<b>本地日志。</b>日志记录错误和模型状态，便于报告问题。搜索内容不写入日志。",
      "<b>剪贴板和凭据。</b>Windows 和 macOS 上会跳过标为机密的剪贴内容。普通条目里的可识别密码和密钥会打码，MCP 返回的也是打码后的内容。导出设置时不包含 GitHub 令牌。",
      "<b>安装包和更新签名。</b>macOS 版本使用 Developer ID 签名并经过 Apple 公证。更新程序先校验发布签名，再替换当前版本。"
    ]
  },
};
