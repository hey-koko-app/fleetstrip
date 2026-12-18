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
- **也能放在 Mac 屏幕上**：可选的悬浮窗显示和长条屏一样的画面，或者只显示本机的方块，
  可按 75%、50%、25% 缩放。它总在其他窗口之上、不抢焦点，拖到屏幕边缘会吸附，
  没接长条屏也能用。
- **占用低**：每秒刷新一帧，实测约占单核 CPU 的 2%、内存约 22 MB（Mac mini）。
- **免驱动、免管理员权限**：直接在用户态和屏幕通信，对数据源和各台机器只读不写。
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
- **悬浮窗**：关闭、横条（与 USB 屏幕相同）或方块（仅本机），大小为 1920 × 400 或
  400 × 400 点的 75%、50%、25%。用鼠标拖到任意位置，靠近屏幕边缘时会吸附上去；
  在悬浮窗上右键（或按住 Control 点按）也能打开这个菜单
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

## 开发

```sh
cargo test
cargo run --release -- snapshot out.png live    # 不连屏幕，把画面存成图片
cargo run --release -- snapshot out.png square --scale 1.5   # 悬浮窗的方块画面
cargo run --release -- snapshot out.png demo --vertical      # 屏幕竖放时的画面
```

## 许可证

MIT 或 Apache-2.0，任选其一。

Thermalright 和 Trofeo 是其各自所有者的商标。FleetStrip 是独立项目，与 Thermalright
没有关联，也未获其认可。
