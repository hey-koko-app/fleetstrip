# FleetStrip 使用说明

FleetStrip 的全部功能和设置方法。FleetStrip 是什么、怎么安装，见 [README](../README.zh-CN.md)。

[English](guide.md)

- [菜单](#菜单)
- [设置文件](#设置文件)
- [机群](#机群)
- [桌面](#桌面)
- [小组件和布局](#小组件和布局)
- [各个小组件](#各个小组件)：[LLM 推理](#llm-推理)、[图片和视频](#图片和视频)、
  [天气](#天气)、[股票](#股票)、[Claude Code](#claude-code)、
  [Claude 用量](#claude-用量)、[Claude Token 数](#claude-token-数)、
  [Codex](#codex)、[Codex 用量](#codex-用量)、[Codex Token 数](#codex-token-数)

## 菜单

FleetStrip 只在菜单栏显示一个图标，菜单里有：

- 屏幕和各台机器（或 sparkDash）的连接状态，以及屏幕的型号和序列号
- **显示校准画面（15 秒）**：四边各三条彩线和向上的箭头，用来检查画面是否完整、方向是否正确
- **屏幕方向**：横向（默认），或竖向（屏幕竖着放）。竖向时画面为 400 × 1920：
  本机在上，下面是机群汇总和每台机器的卡片，从上往下排。默认屏幕是从横放顺时针转了
  90 度；如果是逆时针转的，再勾上「画面旋转 180°」
- **画面旋转 180°**：屏幕倒装时使用
- **屏幕亮度**：滑块，10%～100%（默认 90%），拖动时屏幕跟着变。这块屏不能调背光，所以 FleetStrip
  和 Thermalright 官方软件一样，是把画面本身调暗：黑色不会更黑，屏幕耗电也不变
- **悬浮窗**：关闭、横条（与 USB 屏幕相同）或方块，大小为 1920 × 400 或
  400 × 400 点的 75%、50%、25%。它总在其他窗口之上、不抢焦点，没接长条屏也能用。
  用鼠标拖到任意位置，靠近屏幕边缘时会吸附上去；在上面左右滑动可以切换桌面；在悬浮窗上
  右键（或按住 Control 点按）也能打开这个菜单
- **桌面**：列出所有桌面，可以选一个，或者切到上一个、下一个，还能 **新建桌面…**，
  见[桌面](#桌面)
- **编辑布局…**：排列小组件、管理桌面，见[小组件和布局](#小组件和布局)
- **Claude Code**：Claude Code 会话回复时发送系统通知或播放提示音，默认都不开
- **Codex**：Codex 会话回复时同样可以发通知或播放提示音
- **外观**：跟随系统、浅色、深色
- **语言**：跟随系统、English、简体中文
- **编辑设置…**：打开设置文件，保存后几秒内生效
- **登录时自动启动**

同一时间只能有一个程序驱动屏幕，请先退出其他屏幕软件。

## 设置文件

设置文件在 `~/.config/fleetstrip/settings.toml`，App 和 `fleetstrip` 命令读的是同一份。
（旧版本放在 `~/Library/Application Support/FleetStrip` 里的设置会自动复制过来一次。）

```toml
language = "auto"      # auto（跟随系统）、en、zh-Hans
appearance = "auto"    # auto（跟随系统）、light、dark

[sparkdash]
enabled = true
address = "http://127.0.0.1:5555"

[display]
orientation = "horizontal"   # horizontal（横向）、vertical（竖向）
rotate_180 = false
output_height = 400          # 其他型号的 Trofeo Vision 屏可能需要改这个高度
brightness = 90              # 亮度，10～100（百分比）
smooth_video = true          # false：视频每秒 10 帧，色彩保持清晰

[window]
show = "off"           # off（关闭）、strip（横条）、square（方块）
size = 50              # 75、50、25
```

单个小组件的设置写在下面各个小组件里。

## 机群

FleetStrip 用下面两种方式之一读取其他机器。机群数据源没运行、或者哪台机器都连不上时，
“机群”桌面会换成“本机”桌面（见[桌面](#桌面)）。

### 通过 SSH 读取机器

FleetStrip 自己读取每台机器，不需要再运行别的程序。每台机器加一段 `[[machines]]`：

```toml
[[machines]]
name = "DGX-Spark0"        # 屏幕上显示的名字，默认取主机名
ssh = "me@spark0.local"    # 写法同 ssh 命令：~/.ssh/config 里的 Host，或 user@host
head = true                # 集群的主节点
llm_ports = [8000]         # 这台机器上的 LLM 服务端口

[[machines]]
name = "RTX5090"
ssh = "me@gaming-pc"
os = "windows"             # linux（默认）或 windows
```

每台机器都要能用密钥免交互登录：先在终端里确认 `ssh me@spark0.local true` 能成功。
Windows 需要装好 OpenSSH 服务器。`fleetstrip snapshot out.png live` 会逐台显示在线，
或者给出 ssh 的报错。

每台机器只保持一条 `ssh` 连接，用的是你自己的 `~/.ssh/config` 和密钥（不会弹出密码询问），
在机器上运行一个只读的小脚本，每两秒输出一次读数：

- Linux（DGX Spark 等 NVIDIA 机器）：`nvidia-smi`、`/proc/stat`、`/proc/meminfo`。
- Windows：通过 PowerShell 读 `nvidia-smi` 和 CIM。
- 你列出的端口上的 LLM 服务：在机器本地用 `curl` 读它的 Prometheus `/metrics`
  和 `/v1/models`（vLLM、SGLang、llama.cpp 等提供 token 计数器的服务）。

超过 5 台机器时轮流显示。

告警沿用 sparkDash 的规则：GPU 温度 85 °C 警告、90 °C 严重；可用内存低于 3 GB 警告、
低于 1.5 GB 严重。Spark 的整机功耗沿用 sparkDash 的估算：GPU + 20 W。

### sparkDash

没有列出机器时，FleetStrip 读 sparkDash 的 REST 接口（`GET /api/sparks` 和
`GET /api/sparks/:id/metrics`），默认地址 `http://127.0.0.1:5555`，目前只支持 http。

## 桌面

桌面是一组有名字的小组件：长条屏横放时一套布局，竖放时一套，悬浮窗的方块一套。长条屏和
悬浮窗始终显示同一个桌面。FleetStrip 自带两个桌面：**机群**（本机和各台机器）和**本机**
（只有本机）。你可以再加任意多个，比如一个专门看 Claude Code 会话，一个放相册。

- **切换**：在菜单的 **桌面** 子菜单里选，或者在悬浮窗上用两指左右滑动（鼠标滚轮也行）：
  手指往左滑、或滚轮往下滚，是下一个桌面。旧画面会淡出，屏幕底部短暂显示新桌面的名字，
  下面每个桌面一个小圆点。
- **机器都连不上时**，一个桌面可以换成另一个桌面显示：“机群”默认换成“本机”，和以前一样；
  机器恢复后自动切回。这时桌面子菜单里会注明。编辑布局时，任何桌面都可以在
  **桌面 ▸ 机器都连不上时显示** 里设置。
- **新建**：在菜单的 **桌面 ▸ 新建桌面…** 里。新桌面是空的，建好后直接打开编辑，
  可以马上添加小组件。
- **复制、重命名、删除、调整顺序**：编辑布局时，在右键菜单的 **桌面** 子菜单里；
  那里也能新建。

## 小组件和布局

每个画面都是一格格接近正方形的格子：横放的屏幕 20 × 4，竖放 4 × 20，悬浮窗的方块
4 × 4。小组件占一块格子，大小只能是它设计好的几种，彼此不重叠。每个桌面的每个画面
各有一套布局。

| 小组件 | 尺寸（列 × 行） |
|---|---|
| 时钟 | 2×1、2×2、4×2、4×4 |
| 圆盘时钟：表盘和指针，带秒针 | 2×2、3×3、4×2、4×4 |
| CPU | 2×2、4×2、3×4、4×4、5×4、4×5 |
| GPU | 2×2、4×2、4×3、3×4、4×4 |
| 内存 | 2×2、4×2、3×4、4×4 |
| 温度与功耗 | 4×1、2×2、4×2 |
| 网络 | 2×2、4×2、4×3（带磁盘） |
| 磁盘 | 4×1、2×2 |
| 本机概要：时间和负载放在一张卡里 | 4×4、5×4、4×5 |
| 机群概况 | 4×1、4×2，以及一行 6 到 20 格宽 |
| 单台机器：按名字指定一台 | 2×2、3×3、4×3 |
| 其余机器：放不下时轮流显示 | 不小于 2×2 的任意尺寸 |
| LLM 推理 | 4×1、2×2、4×2、4×3、4×4 |
| 天气 | 2×2、4×2、4×4 |
| 股票 | 2×1、4×1、2×2、4×2、4×3、4×4 |
| Claude Code | 4×1、2×2、4×2、4×3、4×4、4×6、8×2、8×3、8×4 |
| Claude 用量 | 2×1、4×1、2×2、4×2、4×3、4×4 |
| Claude Token 数 | 2×1、4×1、2×2、4×2、4×3、4×4 |
| Codex | 4×1、2×2、4×2、4×3、4×4、4×6、8×2、8×3、8×4 |
| Codex 用量 | 2×1、4×1、2×2、4×2、4×3、4×4 |
| Codex Token 数 | 2×1、4×1、2×2、4×2、4×3、4×4 |
| 图片和视频 | 不小于 2×2 的任意尺寸 |

### 编辑布局

在菜单里选 **编辑布局…**。悬浮窗会放大显示当前桌面在长条屏上的画面（悬浮窗正显示方块时
就是方块），每一步改动屏幕都会跟着变：

- 拖动小组件可以移动；拖它右下角的圆点可以调大小。
- 鼠标移到小组件上时，右上角会出现 ×，点一下就移除。
- 在空格子上右键可以添加小组件；在小组件上右键可以改尺寸、改选项（哪台机器、城市、
  股票代码、图片）或移除。
- 同一个菜单里还能切换到其他桌面或画面、管理桌面、把画面恢复成“机群”或“本机”的默认布局
  或者清空、完成编辑。

### 什么时候读取数据

小组件背后的数据（天气、行情、Claude 用量和 Token 数、Claude Code 会话、Codex 的会话、用量和
Token 数、图片和视频）只在
它正在显示时才读取：在正显示的桌面上，连着长条屏时它在长条屏的画面里，悬浮窗开着时它在悬浮窗
的画面里，或者它在正在编辑的布局里。不在任何显示中画面上的小组件什么也不读。离开一个桌面后，
它的小组件还会继续读 5 分钟，切回来时数据已经准备好；图片和视频则立刻停下，切回来时接着
停下的地方继续。很久没显示过的桌面，切过去后数据要几秒钟才到。本机读数和机群的读取一直在
进行：它们开销很小，而且机器连不连得上决定了显示哪个桌面。

### 在设置文件里写布局

桌面和布局保存在设置文件里：每个桌面一段，后面跟着它的每个小组件一段，也可以手写：

```toml
current_desktop = "行情"     # 当前选中的桌面

[[desktops]]
name = "行情"
fallback = "本机"            # 机器都连不上时改显示的桌面；不写则不切换
                             # preset = "fleet" 或 "alone"：没写的画面用哪套自带布局

[[desktops.strip]]           # 画面：strip、standing 或 square
widget = "weather"
city = "上海"                # 不写则用本机时区所在的城市
at = [0, 0]                  # 左上角的格子：[列, 行]
size = [4, 4]                # [列数, 行数]

[[desktops.strip]]
widget = "stocks"
symbols = ["AAPL", "NVDA", "^GSPC", "600519.SS"]
at = [4, 0]
size = [4, 4]
```

旧版本写的布局（`[[layout.strip.fleet]]` 这类）会在新版本第一次运行时转进“机群”和
“本机”两个桌面。

## 各个小组件

### LLM 推理

<img src="images/widgets/llm.webp" alt="LLM 推理" width="400">

汇总机群里的 LLM 服务（每台机器的 `llm_ports`，或者 sparkDash 里的）：

- 每秒生成多少 token，附近 5 分钟的曲线，以及每秒读入多少 token；
- 正在处理和排队的请求，有请求排队时卡片边框会亮起；
- 服务的 `/metrics` 提供相应数据时：近 5 分钟的平均首字延迟、提示词中由缓存提供的比例，
  以及 KV 缓存的占用（vLLM、SGLang、llama.cpp）或正在处理的请求占了多少上下文 token。

大尺寸会逐台列出各个服务的模型和所在机器。

### 图片和视频

<img src="images/widgets/media.webp" alt="图片和视频" width="400">

显示一个文件夹里的图片和视频，按文件名顺序（或随机）轮流显示，也可以只显示一个文件。
编辑布局时在它上面右键，可以选择文件夹或文件、每张图片显示多久（默认 10 秒）、填充方式和
播放速度。图片之间会淡入淡出。每轮都会重新读一遍文件夹，所以新放进去的图片也会显示出来。

- **填充方式**：铺满卡片，裁掉多出的边（默认）；完整显示，旁边或上下留空；拉伸铺满；
  或者完整显示，用它自己模糊后的画面铺满背景。
- **播放速度**：2×、1.5×、1×（默认）、0.5× 或 0.25×，对视频和动图有效。每个组件各自设置。
- **接着播放**：不在显示中的组件（切到了别的桌面，或者长条屏没接、悬浮窗也关着）什么也不读；
  再显示时从同一张图片、视频的同一时刻继续，并立刻显示离开时的最后一帧。FleetStrip 运行期间
  一直记得。

```toml
[[desktops.strip]]
widget = "media"
path = "~/Pictures/Panel"    # 文件夹，或单个文件
seconds = 30                 # 每张图片显示几秒；不写为 10
fit = "blur"                 # "fill"（不写）、"whole"、"stretch" 或 "blur"
speed = 0.5                  # 视频半速播放；0.25 到 2，不写为 1
shuffle = true               # 随机顺序
at = [0, 0]
size = [8, 4]
```

- **图片**由 macOS 自己的 ImageIO 读取（JPEG、PNG、HEIC、GIF、TIFF、WebP 等），读的时候
  就缩小到组件的大小，并按拍摄时的方向摆正。动图（GIF、动态 PNG 和 WebP）按它自己的节奏动。
- **视频**也由 macOS 自己的 AVFoundation 读取（MP4、MOV、M4V；H.264、HEVC、ProRes 等
  macOS 能播放的格式），用硬件解码，缩放到组件的大小并摆正，以每秒 20 帧、按组件的播放速度、
  无声播放到结束；只有一个视频时会循环播放。
- macOS 播放不了的格式（MKV、WebM、AVI 等）会被跳过，转成 MP4 就能显示。

画面在动的时候，长条屏和悬浮窗每秒重画 20 次，平时是每秒 1 次；这时发给长条屏的画面把色彩
降到一半分辨率（JPEG 4:2:0），屏幕解码快一倍，彩色文字会稍微发虚，画面一停就恢复清晰。
在 `[display]` 里设 `smooth_video = false`，色彩始终保持全分辨率，画面每秒动 10 次。

### 天气

<img src="images/widgets/weather.webp" alt="天气" width="400">

来自 [Open-Meteo](https://open-meteo.com)，不需要密钥：先按名字查到地点，再每 15 分钟
读一次预报。

```toml
[weather]
unit = "auto"    # auto（跟随系统的“语言与地区”）、celsius、fahrenheit
```

### 股票

<img src="images/widgets/stocks.webp" alt="股票" width="400">

来自 Yahoo 财经的行情接口，不需要密钥。代码按 Yahoo 的写法：`AAPL`、`^GSPC`（标普 500）、
`600519.SS`（上交所）、`0700.HK`、`BTC-USD`。Mac 自带的“股市” App 把自选股存在其他程序
读不到的地方，所以小组件有自己的列表。开盘时每分钟刷新，休市时每十分钟刷新，部分交易所的
行情有延迟。

```toml
[stocks]
rising = "auto"  # 上涨的颜色：auto（中文时红色，和国内行情软件一样，否则绿色）、green、red
```

天气和行情都用系统自带的 `curl` 通过 https 读取，而且只在这类小组件正在显示时才读取。

### Claude Code

<img src="images/widgets/claude.webp" alt="Claude Code" width="400">

列出本机正在运行的 Claude Code 会话，不管是在终端、VS Code 还是别处，数据来自
Claude Code 自己在 `~/.claude/sessions` 里的登记：每个会话的标题、文件夹、在哪里运行、
是否在工作。只读这些登记，不读对话内容，也不发到别处。

会话从工作中停下来，就是回复了：这一行和整张卡片的边框会亮起，头 10 秒闪烁，直到你再给它
发消息，或者在悬浮窗里点一下它，最多亮半小时。点一下还会把它所在的 App 切到前面（编辑器会切到这个会话
所在文件夹的窗口）。菜单里的 **Claude Code** 子菜单可以在每次回复时加一条系统通知或提示音：

```toml
[claude]
notify = false   # 会话回复时发送系统通知
sound = false    # 会话回复时播放提示音
```

这份登记是 Claude Code 内部使用的，没有公开文档，以后的版本可能会改；读不懂的会话不会显示。

### Claude 用量

<img src="images/widgets/claude-usage.webp" alt="Claude 用量" width="400">

显示的就是 Pro 或 Max 套餐下 Claude Code 的 `/usage`：5 小时时段和本周各用了多少，套餐有
单个模型的周上限时也显示，以及各自什么时候重置。每根进度条上有一条细竖线，标出这个时段已经
过去多少：进度条跑到竖线前面，说明用得比恢复得快。到 75% 进度条变成琥珀色，到 90% 变红，
卡片边框也跟着变（这是 Claude Code 自己用的分界）。

Claude Code 把最近一次查到的用量存在 `~/.claude.json` 里，FleetStrip 只读这一项。为了让它
保持最新，本机有会话在工作时每 5 分钟运行一次 `claude -p /usage`，否则每 60 分钟一次。这是
Claude Code 自己的命令，用的是 Claude Code 自己的登录：不调用模型，不占用量，不保存会话，
也不运行你的 hooks。FleetStrip 从不读取登录信息本身。`claude` 从安装程序放的位置、`PATH`
里，或者正在运行的会话所用的程序（比如 VS Code 扩展里带的那个）找到。

用量算的是这个套餐下所有 Claude 应用，不只是这台 Mac。`/usage` 没带回新数据时，FleetStrip
会用 `claude auth status` 问一下原因：没登录时小组件会显示“Claude Code 未登录”（这时
`claude -p /usage` 不会要求登录，也不会打开任何窗口）；用 API key 登录时没有套餐上限可显示。

### Claude Token 数

<img src="images/widgets/claude-tokens.webp" alt="Claude Token 数" width="400">

统计本机的 Claude Code 今天和过去七天每天用了多少 token，数据来自 Claude Code 存在
`~/.claude/projects` 里的对话记录（包括子代理的）：输入、输出、缓存写入、缓存读取，以及按
API 价格算要花多少钱，价格表用的是 Claude Code 自己存在 `~/.claude.json` 里的那份。套餐不按
token 计费，所以这个金额只是个参照。

只读每条回复的 token 数、模型和时间，从不读对话内容。这些文件在单独的线程里以低优先级读取：
一开始读一周的，之后每 10 秒只读新增的部分。Claude Code 以外的 Claude 应用和其他电脑不算在内。

大部分 token 是缓存读取：每次请求都会从缓存里重新读一遍之前的对话，价格是正常输入的十分之一
甚至更低。

### Codex

<img src="images/widgets/codex.webp" alt="Codex" width="400">

列出最近一天在本机用过的 Codex 会话，不管是在 Codex 桌面版、终端还是 VS Code 里，数据来自
Codex 自己保存的记录：会话的标题、文件夹、在哪里运行，读自 Codex 的数据库
（`~/.codex/state_5.sqlite`，用系统自带的 `sqlite3` 只读打开）；是否在工作，读自 Codex 给每个
会话保存的文件，而且只看其中“任务开始”和“任务结束”的那几行。不保留任何对话内容，也不发到别处。

会话的任务结束，就是回复了，和 Claude Code 小组件一样：这一行和整张卡片的边框会亮起，头 10
秒闪烁，直到你给它新的任务，或者在悬浮窗里点一下它，最多亮半小时。点一下还会在 Codex 桌面版
里打开这个会话。菜单里的 **Codex** 子菜单可以在每次回复时加一条系统通知或提示音：

```toml
[codex]
notify = false   # 会话回复时发送系统通知
sound = false    # 会话回复时播放提示音
```

半小时没有写入任何内容的任务算作已结束（Codex 在工作时被退出了）。这些文件是 Codex 内部使用的，
没有公开文档，以后的版本可能会改；读不懂的会话不会显示。

### Codex 用量

<img src="images/widgets/codex-usage.webp" alt="Codex 用量" width="400">

显示 ChatGPT 套餐的 Codex 上限用了多少，和 Codex 里看到的一样：付费套餐是 5 小时时段和本周，
免费套餐是 30 天，以及各自什么时候重置。进度条、上面的竖线和颜色的含义与
[Claude 用量](#claude-用量)相同。

FleetStrip 直接问 Codex：运行 `codex app-server`（Codex 自己的桌面版和编辑器插件用的就是这个
接口），问它登录的是哪个账号、上限用了多少，然后把它停掉；本机有 Codex 会话在工作时每 5 分钟
问一次，否则每 60 分钟一次。回答用的是 Codex 自己的登录，FleetStrip 从不读取登录信息本身，
也不调用模型。`codex` 从安装程序放的位置、`PATH` 或 Codex 桌面版里找。没登录或者用 API key
登录时，小组件会说明原因。用量算的是这个套餐下所有的 Codex，不只是这台 Mac。

### Codex Token 数

<img src="images/widgets/codex-tokens.webp" alt="Codex Token 数" width="400">

统计本机的 Codex 今天和过去七天每天用了多少 token，数据来自 Codex 在 `~/.codex/sessions`
（以及 `archived_sessions`）里给每个会话保存的文件：输入、输出、缓存读取，并按模型分，模型名
和 Codex 里显示的一样。OpenAI 把从缓存读取的部分也算进输入，这里只算作缓存读取。Codex 没有
价格表，所以不显示金额。

和 Claude Token 数一样，只读每次响应的 token 数、模型和时间，从不读对话内容，在单独的线程里
以低优先级读取。
