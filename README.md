# TopicBench

[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/topicbench/)

Free, open-source MQTT explorer and monitor for builders and testers.

<p align="center">
  <img src="docs/images/topicbench.png" alt="TopicBench main window" width="900">
</p>

## Why TopicBench

I use MQTT brokers every day for apps and controls. Existing tools never quite delivered easy navigation, multi-broker handling, data simulation, highlighting and searching content, or flexible windowing — moving panels around and keeping multiple topic trees in view. TopicBench’s features grew from those daily needs.

I'm happy with the performance: among the MQTT desktop tools I've tried, TopicBench stays ahead on CPU, memory, and small download size — a native Rust app that keeps large topic trees responsive without a heavy footprint.

<p align="center">
  <img src="docs/images/topicbench-xray.png" alt="TopicBench process footprint in X-Ray: 0.1% CPU, 138.6 MiB, 23 threads" width="780">
</p>

- **Simultaneous multi-broker** — connect to several brokers at once and monitor or search their topics in a single window
- **Multi-broker profiles** — save hosts, TLS/WSS options, and credentials (passwords in the OS keyring)
- **Live topic tree** — subscribe with wildcards and browse traffic as it arrives; keep multiple trees in view
- **Filter by recency or retain** — show only topics updated in the last 5 s – 5 min, or only retained topics, on top of the text search
- **Flexible windowing** — move panels and arrange the layout for how you work
- **Search & highlight** — find topics and payloads without leaving the desktop UI
- **Live traffic** — full-width message stream with its own filter, match highlighting, next / previous match, and scroll-back through the last 500 messages
- **Publish & recent** — send messages quickly and keep recent payloads handy
- **Sparkplug B decoding** — Sparkplug B birth, data and death messages decode into readable JSON in the tree and Payload panel
- **Payload inspect** — clear views for JSON and plain text
- **Stickies & graphs** — pin important topics and watch values over time
- **Free & open source** — use it, report issues, contribute
- **Updates via GitHub Releases** — in-app check for every install; bare Linux/Windows binaries self-replace (Linux elevates via `pkexec`/`sudo` when installed under root-owned paths such as `/usr/bin`)
- **100% Rust** — built entirely in Rust for efficient memory and CPU use on large topic trees and lists

## Features

- Connection profiles (MQTT TCP / WebSocket, optional TLS) with auto-save and collapsible Connection / Credentials / Last Will / Subscriptions sections
- Concurrent live sessions across brokers in one window
- Topic subscriptions with `+` / `#`
- Shared sticky board across profiles
- Publish with QoS and retain
- Sparkplug B (`spBv1.0/…`) payloads decoded automatically — NBIRTH / NDATA / NDEATH / DBIRTH / DDATA / DDEATH and NCMD / DCMD, with metric names resolved from the birth certificate
- Full keyboard shortcuts & navigation — F1 / `?` help, panel toggles, search focus, and more

## What's new

### 1.5.1

- **Fixed slow Settings window and sluggish UI on Windows.** Opening Settings (and Check for updates) no longer blocks the UI while probing the Pro sidecar; the probe now runs in the background.

### 1.5.0

- **Sparkplug B support (read)** — Sparkplug B protobuf payloads are now decoded into readable JSON in the topic tree and Payload panel, so stickies, search and graphs work on Sparkplug topics. Aliases in DATA messages resolve to metric names from the matching BIRTH. `STATE` messages pass through untouched.
- **Pro:** full Sparkplug B simulation and publishing — see [Sparkplug B simulator](#sparkplug-b-simulator) below.

## Download

Latest free release: **[v1.5.1](https://github.com/unipsycho/topicbench/releases/tag/v1.5.1)** — typical asset sizes below (from that release).

| | | Typical size |
|:--|:--|:--|
| **Windows** portable (x64) | [TopicBench-windows-x64-portable.zip](https://github.com/unipsycho/topicbench/releases/download/v1.5.1/TopicBench-windows-x64-portable.zip) | ~20 MB |
| **Windows** exe (x64) | [topicbench-windows-x64.exe](https://github.com/unipsycho/topicbench/releases/download/v1.5.1/topicbench-windows-x64.exe) | ~40 MB |
| **Linux** binary (x64) | [topicbench-linux-x64](https://github.com/unipsycho/topicbench/releases/download/v1.5.1/topicbench-linux-x64) | ~30 MB |
| **Debian / Ubuntu** package (amd64) | [topicbench_1.5.1-1_amd64.deb](https://github.com/unipsycho/topicbench/releases/download/v1.5.1/topicbench_1.5.1-1_amd64.deb) | ~18 MB |
| SHA-256 checksums | [SHA256SUMS](https://github.com/unipsycho/topicbench/releases/download/v1.5.1/SHA256SUMS) | |

Windows: unzip the portable zip and run `TopicBench.exe`, or use the standalone `.exe`.
Linux: canonical download is the bare **`topicbench-linux-x64`** binary (glibc **2.35+** — Ubuntu 22.04 / Debian 12 and newer). Debian / Ubuntu: `sudo apt install ./topicbench_1.5.1-1_amd64.deb`.

**Updates:** the bare **Linux binary** and **Windows** portable / bare `.exe` can apply updates in place (download → verify SHA-256 → replace their own files).

[All releases](https://github.com/unipsycho/topicbench/releases) · [Source on GitHub](https://github.com/unipsycho/topicbench)

## TopicBench Pro

Paid extras for teams that outgrow the free explorer — same app, unlock Pro when you need them. Standalone download for licensed customers; the free app stays unrestricted for base features. Product page: **[TopicBench Pro](https://www.agileautomation.ca/products/topic-bench)**.

- **MCP server** — connect, subscribe, publish, and wait from Cursor / CI against live sessions
- **Sparkplug B simulator** — virtual edge nodes and devices with their own connections, metrics and generators (reading Sparkplug B is free)
- **Topic & payload simulation** — generators and formulas for whole payloads or JSON fields
- **Record → simulate** — capture live traffic, then suggest Simulate rows from the tape
- **Scenarios** — multi-step publish / wait scripts that drive or simulate hardware reactions
- **Combined multi-topic graph** — shared time axis across Graph stickies
- **History scrubber** — scrub per-topic history in the Payload panel
- **Topic bookmarks** — jump list into deep trees
- **Custom color rules** — paint tree rows by topic / payload predicates
- **UI themes** — pick a look that’s easier on the eyes or fits your environment
- **Topic tree export & import** — JSON hierarchy out, republish onto a target broker
- **CSV recording** — time-series dumps for Excel

Video summaries — click a thumbnail to watch:

<p align="center">
  <a href="https://www.agileautomation.ca/videos/topicbench-scenario-color.mp4"><img src="https://www.agileautomation.ca/images/products/topicbench-video-scenario.jpg" alt="Scenario player & color rules" width="280"></a>
  &nbsp;
  <a href="https://www.agileautomation.ca/videos/topicbench-simulation-mcp.mp4"><img src="https://www.agileautomation.ca/images/products/topicbench-video-simulation-mcp.jpg" alt="Simulation & MCP agent" width="280"></a>
  &nbsp;
  <a href="https://www.agileautomation.ca/videos/topicbench-themes.mp4"><img src="https://www.agileautomation.ca/images/products/topicbench-video-themes.jpg" alt="Themes" width="280"></a>
</p>
<p align="center">
  <a href="https://www.agileautomation.ca/videos/topicbench-scenario-color.mp4">Scenario player & color rules</a>
  ·
  <a href="https://www.agileautomation.ca/videos/topicbench-simulation-mcp.mp4">Simulation & MCP agent</a>
  ·
  <a href="https://www.agileautomation.ca/videos/topicbench-themes.mp4">Themes</a>
</p>

### Scenarios

Scenarios play back authored multi-step scripts against your live sessions — publish, wait, then react — so you can exercise real hardware responses or stand in for devices that aren’t on the bench. Each step can target a broker profile, delay for a fixed or randomized interval, or wait until a topic or JSON field matches before continuing. Organize related runs into groups, import and export the set, and control playback with pause, stop, or loop.

### Combined graphs

Combined graphs let you overlay multiple channels on a single time-logged graph — useful for correlating data across topics and even across brokers.

<p align="center">
  <img src="docs/images/pro/combined-graph.png" alt="TopicBench Pro combined multi-topic graph" width="880">
</p>

### Simulation

Simulation publishes scripted MQTT data into your live sessions. You can also auto-create simulations from recorded sessions to replicate datasets with a best-guess prediction of the observed series.

<p align="center">
  <img src="docs/images/pro/simulation.png" alt="TopicBench Pro Simulation panel" width="880">
</p>

### Sparkplug B simulator

Building or testing anything that consumes Sparkplug B — SCADA, MES, historians, UNS or dashboards — normally means a real PLC or edge gateway on the bench, or waiting for a plant window. The Pro simulator replaces that hardware: run several virtual edge nodes, each with its own MQTT connection and a Last Will that carries the NDEATH, and add devices with metrics (Int64, Float, Boolean, …) driven by generators such as counter, sine, random walk, gaussian and constant. Start, stop, kill, rebirth, skip sequence numbers or delete each node individually, or start and stop them all, and watch the decoded result live in the tree. Simulation saves time on bench setups, integration tests, demos and training without expensive hardware.

<p align="center">
  <img src="docs/images/pro/sparkplug-simulator.png" alt="TopicBench Pro Sparkplug B simulator with edge nodes, devices and metrics beside the decoded Sparkplug topic tree" width="880">
</p>

### Color rules

Color rules highlight topics in the tree based on payload matches, topic matches, and individual values within payloads.

<p align="center">
  <img src="docs/images/pro/color-rules.png" alt="TopicBench Pro color rules" width="880">
</p>

### Bookmarks

Bookmarks jump you anywhere in a tree and auto-expand that topic for immediate access.

<p align="center">
  <img src="docs/images/pro/bookmarks.png" alt="TopicBench Pro bookmarks" width="880">
</p>

<p align="center">
  <a href="https://www.agileautomation.ca/products/topic-bench"><strong style="font-size: 1.5em">Learn about TopicBench Pro →</strong></a>
</p>

## Build from source

**Requirements:** Rust stable ≥ 1.80 (`rustup update stable`), plus Linux GUI libs (typically `libxcb`, `libxkbcommon`, and a Vulkan/GL stack).

```bash
git clone https://github.com/unipsycho/topicbench.git
cd topicbench
cargo run --release
```

Profiles: `~/.config/topicbench/profiles.json`  
Settings: `~/.config/topicbench/settings.json`

**Windows:** native `cargo build --release` on Windows works; the Windows icon is embedded via `winres` (MinGW `windres` when cross-compiling from Linux — see `scripts/build-windows-mingw.sh` and `packaging/README.md`).

## License

MIT OR Apache-2.0. See [`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).

Bundled fonts are under the SIL Open Font License 1.1: Adwaita Sans (Inter-derived) and JetBrains Mono, subset to Latin glyphs — see [`assets/fonts/`](assets/fonts/). Icons are [Phosphor](https://phosphoricons.com) (MIT) via the `egui-phosphor` crate.
