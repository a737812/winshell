# WinShell（io.win）项目规划 v0.1

> 在 Android 私有目录里搭一套「类 Termux 的 Windows 运行环境」：
> 不装虚拟机、不需要 root（可选 root 增强），原生高性能跑 .exe，多架构，支持 .sys，
> 自带自研 shell 完全还原 cmd 语义，全开源，GitHub Actions 构建。

---

## 1. 定位与参考对象

| 项目 | 路线 | 我们能借鉴的 | 不照搬的 |
|---|---|---|---|
| **PocketNT** | 用户态 NT 内核：直接加载微软 ntdll/程序，seccomp 拦 `svc`，x64/x86 用 Win11 ARM 的 Prism 翻译 | 「每个 Windows 进程 = 一个 Android 进程」「从 DLL 读系统调用号，不绑版本」的思路；性能天花板 | 需要用户自备 6.4GB Win11 镜像 + 许可证；GPL-3.0；不分发微软代码 |
| **Vessel / Winlator** | Wine ARM64EC + FEX（PE 模块，进程内翻译）+ bionic 原生 + XServer + DXVK/vkd3d + Turnip | **主路线**：纯开源、无微软代码、组件化 (.wcp)、Android 实测的 SELinux/W^X 解法 | 不绑定桌面版 Wine 工具链的 galgame 特化 |
| **ReactOS**（原 FreeWin95） | 开源 NT 兼容内核 + 驱动框架 | ntoskrnl 导出表 / 对象管理器 / IRP 栈 / PnP 的参考实现（给 .sys 支持） | 不把其内核代码链进 Wine（许可隔离，独立进程） |

---

## 2. 总体架构（五层）

```
┌─────────────────────────────────────────────────────────────┐
│  App 层 (Kotlin)  Termux 式终端 / 容器管理 / 组件安装 / 文件浏览器 / 显示 │
├─────────────────────────────────────────────────────────────┤
│  Shell 层  winsh (自研, 替代 cmd.exe)  .bat/.cmd 解释器 + 内建命令   │
├─────────────────────────────────────────────────────────────┤
│  兼容层  Wine (ARM64EC 构建) + FEX (libarm64ecfex / libwow64fex) │
│          ARM64 PE → 原生    x64 → FEX    x86 → WoW64 + FEX      │
├─────────────────────────────────────────────────────────────┤
│  内核模拟层  winkrnl (用户态 NT 内核宿主)  .sys 加载 / IRP 派发     │
│             L2 可选：KernelSU 桥 → Android 内核真能力            │
├─────────────────────────────────────────────────────────────┤
│  Android  Linux kernel / bionic / Vulkan / AAudio / SELinux   │
└─────────────────────────────────────────────────────────────┘
```

---

## 3. 私有目录（Termux 式 prefix）

```
/data/data/io.win/files/
├── usr/                 # 运行时（wine、fex、winesh、XServer、prefix 模板）
│   ├── bin/wine, wineserver, wineboot, winsh
│   ├── lib/wine/…      # PE DLL + unix .so
│   └── share/wine/
├── containers/
│   └── <id>/prefix/     # 每个「电脑」一个 Wine prefix
│       ├── drive_c/     # C:
│       ├── dosdevices/  # c: z: d:
│       └── system.reg …
├── home/                # 默认用户目录
├── tmp/  cache/  components/<Type>/<ver>/
```

- **驱动器映射**：`C:` → `containers/<id>/drive_c`；`Z:` → `/`；`D:` → 手机共享存储（SAF/FUSE 桥）
- **多容器**：默认一个，可新建多个互不干扰的「Windows 环境」
- **无 root** 即可用；root（KernelSU）只是 L2 增强项
- 组件共享存储、按版本号引用（学 Vessel 的 `components/<Type>/<versionCode>`）

---

## 4. 组件清单与来源

| 组件 | 来源 | 许可 | 形态 |
|---|---|---|---|
| wine (arm64ec/aarch64/i386) | fork 上游 Wine 11.x + patches | LGPL-2.1 | unix .so（bionic）+ PE dll |
| FEX（x64/x86 翻译器） | FEX-Emu，编成 `libarm64ecfex.dll` / `libwow64fex.dll` | MIT | PE 模块，进程内 |
| **winsh** | **自研（Rust）** | Apache-2.0 | PE（aarch64 / x64 / x86） |
| XServer | vendored Winlator XServer | LGPL-2.1 | Java + sysvshm 套接字 |
| DXVK / vkd3d | 上游 | zlib / LGPL-2.1 | PE DLL |
| Turnip + libadrenotools | 上游 | MIT / BSD-2 | bionic .so |
| **winkrnl** | **自研**（参考 ReactOS 接口，不复制代码） | Apache-2.0 | bionic ELF + PE 宿主 |

**合规红线**：APK 不含微软二进制（cmd.exe / ntdll.dll / Prism），全靠 Wine 的 builtin 实现。

---

## 5. Shell 层：winsh（自研，替代 cmd.exe）

**为什么自研**：一是微软 cmd.exe 不可分发（授权/信任问题）；二是要能在 Android 终端里无缝用（VT100 + Android IME）。

**实现**：Rust 单二进制，三种架构 PE 编译（`aarch64` / `x86_64` / `i686`），console 子系统，放在 `C:\Windows\System32\winsh.exe` 并可设为默认 shell。

**要「完全还原」的 cmd 语义（差分测试驱动）**：
- 词法：引号、`^` 转义、`%VAR%`、`!VAR!` 延迟展开（`setlocal enabledelayedexpansion`）
- 控制流：`if /i /exist /defined /errorlevel`、`for /f /l /r /d`、`goto :label`、`call :sub`、`call :sub args`
- 管道 `|`、重定向 `> >> < 2>&1`、命令块 `( … )`、`&& || &`
- 批处理：`.bat/.cmd`、`%0..%9`、`%~dp0` 等修饰符、`shift`、`setlocal/endlocal`
- 内建：`echo dir cd set set/a set/p type copy xcopy move del ren mkdir rmdir cls ver title color prompt path cd pushd popd attrib start exit call shift pause findstr`
- 外部命令：`CreateProcessW` 直接拉起 .exe
- 代码页：内部 UTF-16，输出可切 `chcp 936`(GBK) / `437`
- 增强（可选开关）：tab 补全、历史、ANSI 颜色（默认关，保持 cmd 行为）

**验证方法**：GitHub Actions 里跑真 Windows runner 的 cmd.exe 生成行为基线 JSON，再在 Wine 里跑 winsh 逐条对比（diff 即 bug）。

---

## 6. 内核与 .sys 能力（winkrnl）

| 等级 | 能力 | 做法 |
|---|---|---|
| **L1 模拟型驱动** | 把 `.sys` 当 PE 载入用户态宿主：`DriverEntry → AddDevice → IRP_MJ_*` 派发、IOCTL、DPC/定时器、对象管理器、注册表、PnP 桩 | 自研 winkrnl（参考 ReactOS 的 ntoskrnl 接口 + Wine 11.18 的 ntoskrnl 进展） |
| **L2 桥接型** | 需要真机能力的请求（挂载点、设备节点、内存映射、HID 注入）→ 经 root helper / KernelSU 模块转发到 Android 内核 | KernelSU 模块 + bionic helper |
| **L3 真内核态** | 在 Android 内核直接加载 Windows .sys | **做不到**（ABI 不同），如实告知用户，给出替代方案 |

能跑通的典型：加密狗、虚拟 HID 过滤、IOCTL 通讯型反作弊、文件系统过滤驱动。

---

## 7. Android 工程要点（来自 Vessel 实测，照抄已验证的解法）

1. **targetSdk 29+ 不能 `execve` 私有目录二进制** → 走 `system_linker_exec`：
   `execve("/system/bin/linker64", ["/system/bin/linker64", "<filesDir>/usr/bin/wineserver", ...])`，并设 `WINEDLLPATH` 修正 self-location
2. **W^X / execmod**：PE 被重定位弄脏 `.text` 后无法 `mprotect RX` → Wine patch 强制「anonymous memory 加载」（`removable` 路径 / pread 每个 section）
3. **显示**：Wine 走 `winex11.drv` ↔ App 内 XServer（Winlator XServer）；`sysvshm` 用 unix socket + SCM_RIGHTS 传 fd（Android 禁 SysV shm）
4. **GPU**：DXVK / vkd3d → winevulkan → libadrenotools 重定向 Turnip（`jniLibs.useLegacyPackaging=true`、`ANDROID_STL=c++_shared`、`-z global`）
5. **组件化**：每个原生组件编成 `.wcp`（tarball + profile.json），APK 内置 sideload 版，或首次运行下载
6. **CI 只重建变化的组件**（按 pins.env / patches 路径触发）

---

## 8. 里程碑

| 阶段 | 目标 | 验收标准 |
|---|---|---|
| **M0 骨架** | 仓库、Android 终端 App（Kotlin，VT 终端 + 会话）、prefix 布局、CI 起手 | App 装上能开终端、切目录 |
| **M1 环境能跑** | Wine ARM64EC 三 pass 交叉编译（host/PE/Unix）+ FEX，`wine --version` / `wineboot` 在私有目录跑通 | 设备上 `wine cmd` 起来；winsh v0.1 能跑 `echo`/`dir` |
| **M2 shell 完整** | winsh 全 cmd 语义 + 差分测试套件 | 能直接跑 .bat 安装器 |
| **M3 图形** | XServer（vendored）→ DXVK/vkd3d + Turnip | notepad / 图形 exe 能开窗 |
| **M4 驱动** | winkrnl L1 + KSU 桥 L2 | 加载示例 .sys 跑通 IOCTL |
| **M5 打磨** | ARM64 原生优先、启动器、文件关联、剪贴板、IME、手柄、多容器、性能调优 | 一键装、一键跑 |

**并行关系**：M2（winsh）可在 M0 后立刻并行启动，不等 Wine。

---

## 9. 风险与对策

| 风险 | 对策 |
|---|---|
| Wine ARM64EC 交叉编译复杂（三 pass + bionic unix side + X11 sysroot） | 直接借鉴 Vessel/Hangover 的开源 patch 与构建脚本 |
| SELinux / W^X | 已有实测解法（见第 7 节） |
| x64 翻译性能约原生 50%+，不是 100% | 优先 ARM64 PE 原生；对 FEX 做调优；「性能模式」以后接 PocketNT 式直通（用户自备 Win11 镜像，可选插件） |
| .sys 真内核态做不到 | 分级交付，明确 L1/L2 边界，不夸大 |
| 许可传染 | Wine/ReactOS 隔离进程，winsh/winkrnl 用 Apache-2.0 |
| 微软 DLL 依赖（vcrun 等） | 平台不带微软文件，用 Wine builtin + winetricks 按需安装 |

---

## 10. 许可与合规

- App 壳 / winsh / winkrnl：**Apache-2.0**（符合「极客主义」）
- Wine / Winlator XServer：**LGPL-2.1**，动态链接 + 公开 fork 源码 + 提供构建脚本（可替换）
- FEX / DXVK / vkd3d / Turnip / libadrenotools：保留原许可
- 不分发任何微软二进制（cmd.exe / ntdll / Prism）；PocketNT 式「直通模式」仅作为用户自备资源的可选实验

---

## 11. 仓库结构（建议）

```
winshell/
├── app/            # Android (Kotlin) 终端 + 容器 + 组件管理
├── shell/          # winsh 自研，Rust（crates: lexer/parser/builtins/exec）
├── krnl/           # winkrnl 用户态 NT 内核宿主
├── patches/        # wine-android patches（linker-exec / execmod / vulkan）
├── build/          # 交叉编译脚本（host / PE / unix 三 pass）
├── dist/           # 产物 .wcp + 校验
├── docs/           # 设计文档
└── .github/workflows/
```
