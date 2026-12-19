# FleetStrip

把 USB 长条副屏变成 Mac 和身边每台机器的实时状态窗。FleetStrip 在 macOS 上驱动
**Thermalright Trofeo Vision 11.3"** 这类 USB 液晶长条屏，同时显示这台 Mac 和你的
其他机器，比如一组 NVIDIA DGX Spark。

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/fleet-light.png">
  <img src="docs/images/fleet-dark.png" alt="FleetStrip 在 1920 × 400 屏上：Mac mini 加四台 DGX Spark 和一台 RTX 5090 PC" width="100%">
</picture>

<sub>1920 × 400 的 Trofeo Vision 屏上，这台 Mac 和五台机器并排显示。图中为示例数据，由 <code>fleetstrip snapshot out.png demo</code> 生成。</sub>

[English](README.md)

- **本机**：时钟、各类 CPU 核心、GPU、内存和内存压力、温度、功耗、风扇、网络、磁盘。
- **机群**：每台机器的 GPU 负载、温度、功耗、内存、CPU、健康告警，以及大模型推理吞吐，
  通过 SSH 直接读取，或从 sparkDash 读取。超过 5 台时轮流显示。
- **自动切换**：机群数据源没运行、或者哪台机器都连不上时，本机状态占满整条屏。
- **小组件自由排列**：每个画面都是一格格的小组件，在悬浮窗里拖动就能移动、调大小、
  添加和移除，还有[天气、股票、你的 Claude Code 会话、Claude 用量和 Token 数](#小组件)。
- **也能放在 Mac 屏幕上**：可选的悬浮窗显示和长条屏一样的画面，或者一块方形的小组件，
  可按 75%、50%、25% 缩放。它总在其他窗口之上、不抢焦点，拖到屏幕边缘会吸附，
  没接长条屏也能用。
- **占用低**：每秒刷新一帧，实测约占单核 CPU 的 2%、内存约 22 MB（Mac mini）。
- **免驱动、免管理员权限**：直接在用户态和屏幕通信，对数据源和各台机器只读不写。
  只有加了天气或股票小组件之后才会联网。
- **多语言、深浅色**：支持英文和简体中文、浅色和深色，默认跟随系统，也可以手动选择。

> 屏幕自带的官方软件 TRCC 只支持 Windows。Mac 上不运行 FleetStrip 时，屏幕只显示 logo。

## 支持的屏幕

| 屏幕 | 状态 |
|---|---|
| Thermalright Trofeo Vision 11.3"（USB `0416:5408`） | 已测试，1920 × 400 |
| 使用同一协议的其他 Trofeo Vision 屏 | 未测试，可能需要调整 `output_height` |

通信协议见 [docs/protocol.md](docs/protocol.md)。

## 机群数据源

- **SSH**：FleetStrip 自己读取每台机器，不需要再运行别的程序。在设置文件里列出机器
  （见[使用](#使用)）。每台机器只保持一条 `ssh` 连接，用的是你自己的 `~/.ssh/config`
  和密钥（不会弹出密码询问），在机器上运行一个只读的小脚本，每两秒输出一次读数：
  - Linux（DGX Spark 等 NVIDIA 机器）：`nvidia-smi`、`/proc/stat`、`/proc/meminfo`。
  - Windows：通过 PowerShell 读 `nvidia-smi` 和 CIM。
  - 你列出的端口上的 LLM 服务：在机器本地用 `curl` 读它的 Prometheus `/metrics`
    和 `/v1/models`（vLLM、SGLang、llama.cpp 等提供 token 计数器的服务）。

  告警沿用 sparkDash 的规则：GPU 温度 85 °C 警告、90 °C 严重；可用内存低于 3 GB 警告、
  低于 1.5 GB 严重。Spark 的整机功耗沿用 sparkDash 的估算：GPU + 20 W。
- **sparkDash**：REST 接口，默认地址 `http://127.0.0.1:5555`，目前只支持 http。
  没有列出机器时使用。

## 系统要求

- macOS 13 及以上，Apple 芯片。Intel Mac 未测试。

## 安装

还没有发布签名的安装包。从源码编译需要先装 [Rust](https://rustup.rs) 和 Xcode 命令行工具：

```sh
git clone https://github.com/hey-koko-app/fleetstrip.git
cd fleetstrip
scripts/bundle-macos.sh
open target/release/FleetStrip.app
```

想长期使用，把 `FleetStrip.app` 拷到“应用程序”文件夹。同一时间只能有一个程序驱动屏幕，
请先退出其他屏幕软件。

## 使用

FleetStrip 只在菜单栏显示一个图标，菜单里有：

- 屏幕和各台机器（或 sparkDash）的连接状态
- **显示校准画面（15 秒）**：四边各三条彩线和向上的箭头，用来检查画面是否完整、方向是否正确
- **屏幕方向**：横向（默认），或竖向（屏幕竖着放）。竖向时画面为 400 × 1920：
  本机在上，下面是机群汇总和每台机器的卡片，从上往下排。默认屏幕是从横放顺时针转了
  90 度；如果是逆时针转的，再勾上「画面旋转 180°」
- **画面旋转 180°**：屏幕倒装时使用
- **悬浮窗**：关闭、横条（与 USB 屏幕相同）或方块，大小为 1920 × 400 或
  400 × 400 点的 75%、50%、25%。用鼠标拖到任意位置，靠近屏幕边缘时会吸附上去；
  在悬浮窗上右键（或按住 Control 点按）也能打开这个菜单
- **编辑布局…**：排列小组件，见[小组件](#小组件)
- **Claude Code**：Claude Code 会话回复时发送系统通知或播放提示音，默认都不开
- **外观**：跟随系统、浅色、深色
- **语言**：跟随系统、English、简体中文
- **编辑设置…**：打开设置文件，保存后几秒内生效
- **登录时自动启动**

设置文件在 `~/.config/fleetstrip/settings.toml`，App 和 `fleetstrip` 命令读的是同一份。
（旧版本放在 `~/Library/Application Support/FleetStrip` 里的设置会自动复制过来一次。）

```toml
[display]
orientation = "horizontal"   # horizontal（横向）、vertical（竖向）

[window]
show = "off"           # off（关闭）、strip（横条）、square（方块）
size = 50              # 75、50、25
```

想不经 sparkDash、直接读取机器，就每台机器加一段 `[[machines]]`。只要列了机器，
就不再使用 sparkDash。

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

## 小组件

每个画面都是一格格接近正方形的格子：横放的屏幕 20 × 4，竖放 4 × 20，悬浮窗的方块
4 × 4。小组件占一块格子，大小只能是它设计好的几种，彼此不重叠。每个画面有两套布局：
有机群时一套，仅本机时一套；没改过的话就是上面图里的样子。

| 小组件 | 尺寸（列 × 行） |
|---|---|
| 时钟 | 2×1、2×2、4×2、4×4 |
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
| LLM 推理：机群里的模型服务在做什么 | 4×1、2×2、4×2、4×3、4×4 |
| 天气 | 2×2、4×2、4×4 |
| 股票 | 2×1、4×1、2×2、4×2、4×3、4×4 |
| Claude Code：本机的会话，以及哪些回复了 | 4×1、2×2、4×2、4×3、4×4、4×6、8×2、8×3、8×4 |
| Claude 用量：套餐的 5 小时和每周上限用了多少 | 2×1、4×1、2×2、4×2、4×3、4×4 |
| Claude Token 数：本机的 Claude Code 今天和这一周用了多少 token | 2×1、4×1、2×2、4×2、4×3、4×4 |
| 图片和视频：一个文件夹里的图片和视频轮流显示，或者单个文件 | 不小于 2×2 的任意尺寸 |

要改布局，在菜单里选 **编辑布局…**。悬浮窗会放大显示屏幕的画面（悬浮窗正显示方块时
就是方块），每一步改动屏幕都会跟着变：

- 拖动小组件可以移动；拖它右下角的圆点可以调大小。
- 在空格子上右键可以添加小组件；在小组件上右键可以改尺寸、改选项（哪台机器、城市、
  股票代码）或移除。
- 同一个菜单里还能切换到其他画面和布局、恢复默认布局、完成编辑。

小组件背后的数据（天气、行情、Claude 用量和 Token 数、Claude Code 会话、图片和视频）只在它正在显示时
才读取：连着长条屏时它在长条屏的布局里，悬浮窗开着时它在悬浮窗的布局里，或者它在正在编辑的
布局里。只放在没显示的布局里的小组件什么也不读；它所在的布局显示出来后，数据要几秒钟才到。
本机读数和机群的读取一直在进行：它们开销很小，而且显示哪套布局要靠机群来决定。

布局保存在设置文件里，每个小组件一段，也可以手写：

```toml
[[layout.strip.alone]]       # 画面：strip、standing 或 square；布局：fleet 或 alone
widget = "weather"
city = "上海"                # 不写则用本机时区所在的城市
at = [0, 0]                  # 左上角的格子：[列, 行]
size = [4, 4]                # [列数, 行数]

[[layout.strip.alone]]
widget = "stocks"
symbols = ["AAPL", "NVDA", "^GSPC", "600519.SS"]
at = [4, 0]
size = [4, 4]
```

**LLM 推理**汇总机群里的 LLM 服务（每台机器的 `llm_ports`，或者 sparkDash 里的）：每秒生成
多少 token，附近 5 分钟的曲线，以及每秒读入多少 token；正在处理和排队的请求，有请求排队时
卡片边框会亮起；服务的 `/metrics` 提供相应数据时，还会显示近 5 分钟的平均首字延迟、提示词中
由缓存提供的比例，以及 KV 缓存的占用（vLLM、SGLang、llama.cpp）或正在处理的请求占了多少
上下文 token。大尺寸会逐台列出各个服务的模型和所在机器。

**图片和视频**显示一个文件夹里的图片和视频，按文件名顺序（或随机）轮流显示，也可以只显示
一个文件。编辑布局时在它上面右键，可以选择文件夹或文件、每张图片显示多久（默认 10 秒）、
铺满卡片还是完整显示。图片之间会淡入淡出。图片由 macOS 自己的 ImageIO 读取（JPEG、PNG、
HEIC、GIF、TIFF、WebP 等），读的时候就缩小到组件的大小，并按拍摄时的方向摆正；动图（GIF、
动态 PNG 和 WebP）按它自己的节奏动。视频也由 macOS 自己的 AVFoundation 读取（MP4、MOV、
M4V；H.264、HEVC、ProRes 等 macOS 能播放的格式），用硬件解码，缩放到组件的大小并摆正，
以每秒 10 帧、无声播放到结束；只有一个视频时会循环播放。macOS 播放不了的格式（MKV、WebM、
AVI 等）会被跳过，转成 MP4 就能显示。画面在动的时候，长条屏和悬浮窗每秒重画 10 次，平时是
每秒 1 次。每轮都会重新读一遍文件夹，所以新放进去的图片也会显示出来。

```toml
[[layout.strip.alone]]
widget = "media"
path = "~/Pictures/Panel"    # 文件夹，或单个文件
seconds = 30                 # 每张图片显示几秒；不写为 10
fit = true                   # 完整显示，不裁切
shuffle = true               # 随机顺序
at = [0, 0]
size = [8, 4]
```

**天气**来自 [Open-Meteo](https://open-meteo.com)，不需要密钥：先按名字查到地点，再每
15 分钟读一次预报。`[weather] unit` 可以是 `auto`（跟随系统的“语言与地区”）、
`celsius` 或 `fahrenheit`。

**股票**来自 Yahoo 财经的行情接口，不需要密钥。代码按 Yahoo 的写法：`AAPL`、
`^GSPC`（标普 500）、`600519.SS`（上交所）、`0700.HK`、`BTC-USD`。Mac 自带的“股市”
App 把自选股存在其他程序读不到的地方，所以小组件有自己的列表。开盘时每分钟刷新，
休市时每十分钟刷新，部分交易所的行情有延迟。`[stocks] rising` 是上涨的颜色：
`auto`（中文时红色，和国内行情软件一样，否则绿色）、`green` 或 `red`。

两者都用系统自带的 `curl` 通过 https 读取，而且只在这类小组件正在显示时才读取。

**Claude Code** 列出本机正在运行的 Claude Code 会话，不管是在终端、VS Code 还是别处，
数据来自 Claude Code 自己在 `~/.claude/sessions` 里的登记：每个会话的标题、文件夹、
在哪里运行、是否在工作。只读这些登记，不读对话内容，也不发到别处。会话从工作中停下来，
就是回复了：这一行和整张卡片的边框会亮起，头 10 秒闪烁，直到你再给它发消息，或者在
悬浮窗里点一下它。点一下还会把它所在的 App 切到前面（编辑器会切到这个会话所在文件夹的
窗口）。菜单里的 **Claude Code** 子菜单可以在每次回复时加一条系统通知或提示音：

```toml
[claude]
notify = false   # 会话回复时发送系统通知
sound = false    # 会话回复时播放提示音
```

这份登记是 Claude Code 内部使用的，没有公开文档，以后的版本可能会改；读不懂的会话不会显示。

**Claude 用量** 显示的就是 Pro 或 Max 套餐下 Claude Code 的 `/usage`：5 小时时段和本周
各用了多少，套餐有单个模型的周上限时也显示，以及各自什么时候重置。每根进度条上有一条细竖线，
标出这个时段已经过去多少：进度条跑到竖线前面，说明用得比恢复得快。到 75% 进度条变成琥珀色，
到 90% 变红，卡片边框也跟着变（这是 Claude Code 自己用的分界）。

Claude Code 把最近一次查到的用量存在 `~/.claude.json` 里，FleetStrip 只读这一项。为了让它
保持最新，本机有会话在工作时每 5 分钟运行一次 `claude -p /usage`，否则每 60 分钟一次。这是
Claude Code 自己的命令，用的是 Claude Code 自己的登录：不调用模型，不占用量，不保存会话，
也不运行你的 hooks。FleetStrip 从不读取登录信息本身。`claude` 从安装程序放的位置、`PATH`
里，或者正在运行的会话所用的程序（比如 VS Code 扩展里带的那个）找到。用量算的是这个套餐下
所有 Claude 应用，不只是这台 Mac。`/usage` 没带回新数据时，FleetStrip 会用
`claude auth status` 问一下原因：没登录时小组件会显示“Claude Code 未登录”（这时
`claude -p /usage` 不会要求登录，也不会打开任何窗口）；用 API key 登录时没有套餐上限可显示。

**Claude Token 数** 统计本机的 Claude Code 今天和过去七天每天用了多少 token，数据来自
Claude Code 存在 `~/.claude/projects` 里的对话记录（包括子代理的）：输入、输出、缓存写入、
缓存读取，以及按 API 价格算要花多少钱，价格表用的是 Claude Code 自己存在 `~/.claude.json`
里的那份。套餐不按 token 计费，所以这个金额只是个参照。只读每条回复的 token 数、模型和时间，
从不读对话内容。这些文件在单独的线程里以低优先级读取：一开始读一周的，之后每 10 秒只读新增的
部分。Claude Code 以外的 Claude 应用和其他电脑不算在内。大部分 token 是缓存读取：每次请求都会
从缓存里重新读一遍之前的对话，价格是正常输入的十分之一甚至更低。

## 开发

```sh
cargo test
cargo run --release -- snapshot out.png live    # 不连屏幕，把画面存成图片
cargo run --release -- snapshot out.png square --scale 1.5   # 悬浮窗的方块画面
cargo run --release -- snapshot out.png demo --vertical      # 屏幕竖放时的画面
cargo run --release -- snapshot out.png demo-widgets --edit  # 每种小组件，带编辑标记
```

## 许可证

MIT 或 Apache-2.0，任选其一。

Thermalright 和 Trofeo 是其各自所有者的商标。FleetStrip 是独立项目，与 Thermalright
没有关联，也未获其认可。
