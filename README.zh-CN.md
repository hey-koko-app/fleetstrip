# <img src="docs/images/icon.webp" alt="" width="56" align="absmiddle"> FleetStrip

把 USB 长条副屏变成 Mac 和身边每台机器的实时状态窗。FleetStrip 在 macOS、Windows 或 Linux 上驱动
**Thermalright Trofeo Vision 11.3"** 这类 USB 液晶长条屏，同时显示本机和你的其他机器，
比如一组 NVIDIA DGX Spark。

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/fleet-light.webp">
  <img src="docs/images/fleet-dark.webp" alt="FleetStrip 在 1920 × 400 屏上：Mac mini 加四台 DGX Spark 和一台 RTX 5090 PC" width="100%">
</picture>

<sub>1920 × 400 的 Trofeo Vision 屏上，这台 Mac 和五台机器并排显示。图中为示例数据。</sub>

[English](README.md) · [使用说明](docs/guide.zh-CN.md)

- **本机和机群并排**：本机的 CPU、GPU、内存、温度和功耗，旁边是每台机器的 GPU、内存和
  告警，通过 SSH 读取。没有机群时，本机占满整条屏。
- **小组件自由排列**：在格子里拖动小组件，就能移动、调大小、添加和移除。
- **多个桌面**：想要几组小组件就建几个桌面，在菜单栏里切换，或者在悬浮窗上滑动切换，也可以每隔几分钟自动轮换。
- **也能放在 Mac 屏幕上**：悬浮窗显示同样的画面，或者一块方形的小组件，没接长条屏也能用。
- **也支持 Windows 和 Linux**：菜单、悬浮窗、布局编辑器和设置窗口都一样。在 Linux 上以后台服务的方式运行，
  没接显示器、没人登录的机器也能用，比如 DGX Spark。
- **占用低**：在 Mac mini 上约占单核 CPU 的 3%、内存约 40 MB。免驱动；除了在 Linux 上要加一条 udev 规则，
  都不需要管理员权限。
- **只读**：对各台机器只读不写；只有加了需要联网的小组件之后才会联网：天气、日出日落、空气质量、股票、
  Claude 和 Codex 用量，以及时钟里认不出的城市。
- **英文、简体中文和繁体中文，浅色和深色。**

## 小组件

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/widgets-light.webp">
  <img src="docs/images/widgets-dark.webp" alt="长条屏上的小组件：Claude Code 会话、Claude 用量和 Token 数、LLM 推理、天气、股票和一张图片" width="100%">
</picture>

<sub>自己排列的一组小组件（英文界面）。图中为示例数据。</sub>

每个小组件单独的样子（英文界面）：

<table>
<tr><th colspan="3" align="left">本机</th></tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/clock.webp" alt="时钟" width="75%">
<br>时钟
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/analog-clock.webp" alt="圆盘时钟" width="36%">
<br>圆盘时钟
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/world-clock.webp" alt="世界时钟" width="75%">
<br>世界时钟
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/cpu.webp" alt="CPU" width="75%">
<br>CPU
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/gpu.webp" alt="GPU" width="75%">
<br>GPU
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/memory.webp" alt="内存" width="75%">
<br>内存
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/sensors.webp" alt="温度与功耗" width="75%">
<br>温度与功耗
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/network.webp" alt="网络" width="75%">
<br>网络
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/this-mac.webp" alt="本机" width="75%">
<br>本机
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/disk.webp" alt="磁盘" width="36%">
<br>磁盘
</td>
<td width="33%"></td>
<td width="33%"></td>
</tr>
<tr><th colspan="3" align="left">机群</th></tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/fleet.webp" alt="机群概况" width="75%">
<br>机群概况
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/machines.webp" alt="其余机器" width="75%">
<br>其余机器
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/llm.webp" alt="LLM 推理" width="75%">
<br>LLM 推理
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/machine.webp" alt="单台机器" width="75%">
<br>单台机器
</td>
<td width="33%"></td>
<td width="33%"></td>
</tr>
<tr><th colspan="3" align="left">更多</th></tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/claude.webp" alt="Claude Code" width="75%">
<br>Claude Code
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/claude-usage.webp" alt="Claude 用量" width="75%">
<br>Claude 用量
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/claude-tokens.webp" alt="Claude Token 数" width="75%">
<br>Claude Token 数
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/codex.webp" alt="Codex" width="75%">
<br>Codex
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/codex-usage.webp" alt="Codex 用量" width="75%">
<br>Codex 用量
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/codex-tokens.webp" alt="Codex Token 数" width="75%">
<br>Codex Token 数
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/weather.webp" alt="天气" width="75%">
<br>天气
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/sun.webp" alt="日出日落" width="75%">
<br>日出日落
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/air-quality.webp" alt="空气质量" width="75%">
<br>空气质量
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/stocks.webp" alt="股票" width="75%">
<br>股票
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/countdown.webp" alt="倒计时" width="75%">
<br>倒计时
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/calendar.webp" alt="日历" width="75%">
<br>日历
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/lunar.webp" alt="农历" width="75%">
<br>农历
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/sky.webp" alt="星空" width="75%">
<br>星空
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/media.webp" alt="图片和视频" width="75%">
<br>图片和视频
</td>
</tr>
</table>

| 小组件 | 显示什么 |
|---|---|
| **本机** | 时钟（数字、圆盘，或几个城市一起看）、CPU、GPU、内存、温度和功耗、网络、磁盘，可以各占一张卡，也可以合在一张里 |
| **机群** | 机群概况、按名字指定的一台机器，或者其余所有机器，放不下时轮流显示 |
| **LLM 推理** | 你的模型服务：每秒生成多少 token、正在处理和排队的请求、首字延迟、缓存命中、累计输入和输出的 token 数 |
| **天气** | 任意城市的天气预报，来自 Open-Meteo |
| **日出日落** | 任意城市的日出日落时间，以及太阳此刻的位置 |
| **空气质量** | 任意城市的空气质量指数、颗粒物和气体，以及前后 24 小时的变化 |
| **股票** | 任意代码的行情，来自 Yahoo 财经 |
| **倒计时** | 距离新年、节日或你定的日期还有几天，最后一天精确到秒 |
| **日历** | 这个月的日历，标出今天；每天下面写着农历、节日或节气 |
| **农历** | 今天的农历日期、下一个节气和接下来的传统节日 |
| **星空** | 任意城市此刻头顶的天空：星星和星座、银河、当前月相的月亮和行星 |
| **Claude Code** | 本机的 Claude Code 会话，有会话回复时亮起，可选系统通知或提示音 |
| **Claude 用量** | Claude 套餐的 5 小时和每周上限用了多少，什么时候重置 |
| **Claude Token 数** | Claude Code 今天、这一周和近 30 天用了多少 token，按 API 价格算值多少钱 |
| **Codex** | 本机的 Codex 会话（Codex 桌面版、终端或 VS Code），有会话回复时亮起 |
| **Codex 用量** | ChatGPT 套餐的 Codex 上限用了多少，什么时候重置 |
| **Codex Token 数** | Codex 今天、这一周和近 30 天用了多少 token，按模型分 |
| **图片和视频** | 一个文件夹里的照片、动图和视频轮流显示 |

小组件只在正在显示时才读取数据。每个小组件的数据从哪里来，见[使用说明](docs/guide.zh-CN.md#各个小组件)。

## 支持的屏幕

| 屏幕 | 状态 |
|---|---|
| Thermalright Trofeo Vision 11.3"（USB `0416:5408`） | 已测试，1920 × 400 |
| Thermalright Trofeo Vision 1280 × 480（USB `0416:5302`） | 已测试 |
| Trofeo Vision 9.16"，1920 × 462（USB `0416:5408`），以及 USB `0416:5409` 的屏 | 未测试 |
| Thermalright 散热器上的屏，240 × 240 到 1600 × 720（USB `0416:5302`、`0416:5406`、`0418:5303`、`0418:5304`、`87ad:70db`） | 未测试 |
| 以 USB 存储设备方式连接的老款屏（USB `0402:3922`、`87cd:70db`） | 不支持：macOS 会占用这类设备 |

未测试的型号是按别人公开的协议说明写的，如果你有，欢迎告诉我们结果。可以同时接几块屏：FleetStrip
一次只用一块，在菜单里切换。每种形状的屏各有自己的布局，没改过之前，从 1920 × 400 的布局自动排出来。

屏幕自带的官方软件只支持 Windows；Mac 上不运行 FleetStrip 时，屏幕只显示 logo。
在 Windows 上，启动 FleetStrip 之前要先退出官方软件，一块屏同时只能由一个程序使用。
通信协议见 [docs/protocol.md](docs/protocol.md)。

## 安装

### macOS

需要 macOS 13 及以上、Apple 芯片。还没有发布签名的安装包；从源码编译需要先装
[Rust](https://rustup.rs) 和 Xcode 命令行工具：

```sh
git clone https://github.com/hey-koko-app/koko-fleetstrip.git
cd koko-fleetstrip
scripts/bundle-macos.sh
open target/release/FleetStrip.app
```

想长期使用，把 `FleetStrip.app` 拷到“应用程序”文件夹。

### Windows

已在 Windows 11、RTX 5090 上配合 1280 × 480 的 Trofeo Vision 试过，这块屏免驱动，也不需要管理员权限。
需要先装 [Rust](https://rustup.rs) 和它提示安装的 C++ 生成工具：

```powershell
git clone https://github.com/hey-koko-app/koko-fleetstrip.git
cd koko-fleetstrip
cargo build --release
target\release\fleetstrip.exe install
```

这会把 FleetStrip 加入“开始”菜单和已安装的应用列表，只供当前用户使用，然后启动它。试过的程序是在 Mac 上编译的，直接在
Windows 上编译还没试过。两种编译步骤，以及在 Windows 上读不到哪些数据，见 [docs/windows.md](docs/windows.md)（英文）。

### Linux

已在 DGX Spark（Ubuntu 24.04，Arm）上配合 1280 × 480 的 Trofeo Vision 试过。需要先装
[Rust](https://rustup.rs)、C 编译器和 `fontconfig`，显示中文还需要 `fonts-noto-cjk`：

```sh
git clone https://github.com/hey-koko-app/koko-fleetstrip.git
cd koko-fleetstrip
scripts/setup-linux.sh install
```

脚本会编译 FleetStrip、让普通用户能打开屏幕（需要一次 `sudo`），并作为后台服务启动。有图形桌面时，从应用菜单里启动
**FleetStrip**，就会出现图标、菜单和各个窗口。卸载用 `scripts/setup-linux.sh uninstall`。各个选项和手动安装的步骤见 [docs/linux.md](docs/linux.md)（英文）。

## 上手

在 Mac 上：

1. FleetStrip 只在菜单栏显示一个图标。插上长条屏，或者在菜单里选 **悬浮窗**，在屏幕上看。
2. 要加入你的机器，选 **设置… ▸ 通用 ▸ 编辑设置文件…** 把它们列出来。每台机器都要能用密钥 `ssh` 登录：

   ```toml
   [[machines]]
   name = "DGX-Spark0"
   ssh = "me@spark0.local"
   llm_ports = [8000]       # 可选：要显示的 LLM 服务端口
   ```

3. 要排列小组件，选 **编辑布局…**，然后拖动它们；点 **+** 可以拖入新的小组件。要再建一个桌面，选 **桌面 ▸ 新建桌面…**。

在 Windows 上，图标在任务栏角落里；在 Linux 桌面上，图标在顶栏或任务栏里。其他步骤一样。

Linux 上没有图形桌面时，也就没有菜单：在 `~/.config/fleetstrip/settings.toml` 里列出你的机器，选择和排列小组件
（[布局的写法](docs/guide.zh-CN.md#在设置文件里写布局)）。设置文件保存后几秒内生效。

所有设置和小组件的详细说明见[使用说明](docs/guide.zh-CN.md)。

## 开发

```sh
cargo test
cargo run --release -- snapshot out.png demo   # 不连屏幕，把画面存成图片
```

截图模式和代码结构见 [docs/development.md](docs/development.md)（英文）。

## 许可证

MIT 或 Apache-2.0，任选其一。

Thermalright 和 Trofeo 是其各自所有者的商标。FleetStrip 是独立项目，与 Thermalright
没有关联，也未获其认可。
