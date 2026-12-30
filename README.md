# WinShell

**在 Android 私有目录里搭一套 Windows 运行环境** —— 类 Termux 的 prefix（`io.win`），
原生高性能跑 `.exe`，多架构（ARM64 / x64 / x86），向 `.sys` 驱动加载与用户态 NT 内核模拟推进。
自带自研 shell **winsh**（不打包微软 `cmd.exe`，行为对齐 cmd）。

> 当前：**v0.2.0**。App 终端可用（自带 winsh 作为 shell），winsh 核心 cmd 语义已实现并通过 17 条单测；
> Wine ARM64EC + FEX 运行时（M1）在下一阶段接入。

![icon](artwork/icon-512.png)

## 架构

```
App 层 (Kotlin)   Termux 式终端 / 容器管理 / 组件安装 / 文件浏览器
Shell 层          winsh (自研, 替代 cmd.exe)   .bat/.cmd 解释器 + 内建命令
兼容层            Wine (ARM64EC) + FEX (libarm64ecfex / libwow64fex)
                  ARM64 PE → 原生    x64 → FEX    x86 → WoW64 + FEX
内核模拟层        winkrnl (用户态 NT 内核宿主)  .sys 加载 / IRP 派发
                  L2（可选）：KernelSU 桥 → Android 内核
Android           Linux kernel / bionic / Vulkan / AAudio / SELinux
```

详细规划见 [docs/PLAN.md](docs/PLAN.md)。

## App 用法

1. 从 Releases 下载 `WinShell-vX.X.X-debug.apk` 安装；
2. 打开即是终端：顶部显示 WinShell banner + 当前 shell（优先 `winsh`，不可用时自动回退 `/system/bin/sh`）；
3. 点击屏幕弹键盘，输入命令回车执行；
4. 底部按键条：`ESC CTRL TAB ↑ ↓ ← → | ⏎`，其中 `↑ ↓` 是命令历史；
5. 触摸上下拖动可滚动查看历史输出；`Ctrl+L` 清屏，`Ctrl+C` 取消当前行。

终端能力：16 色 ANSI、自动换行、行编辑（本地回显 + 退格 + 历史）、滚动回看。

## winsh（自研 cmd）

- 词法：引号、`^` 转义、重定向 token
- 连接符：`&` `&&` `||` `|`（管道：前段输出 → 后段 stdin）
- 重定向：`>` `>>` `<` `2>` `2>&1`（`nul` 特殊处理）
- 变量：`%VAR%`、`%1..%9`、`%*`、`%~dp0` 等修饰符、`!VAR!` 延迟展开
- 内建：`echo(on/off)` `cls` `ver` `exit[/b]` `set[/a]` `cd` `dir` `type` `md` `rd` `del` `copy` `ren` `move`
  `setlocal/endlocal` `pushd/popd` `shift` `goto` `call` `title` `pause` `rem`
- 控制：`if`（exist/defined/errorlevel/==/equ/neq/lss/leq/gtr/geq/not//i）、
  `for`（默认 /l /f /r /d）、`goto :label`、`call :sub`、`exit /b`
- 批处理：`.bat/.cmd`、`@` 静音、`rem` 与 `::` 注释
- 入口：`winsh`（交互 REPL）/ `winsh -c "cmd"` / `winsh script.bat [args]` / `--version`

构建产物：Android arm64（打进 APK 的 `libwinsh.so`）+ 两个 Windows PE（x86_64 / i686）。

## 目录结构

```
winshell/
├── app/                  Android 工程（包名 io.win，纯原生 View，零 androidx）
│   └── src/main/java/io/win/
│       ├── MainActivity.kt    终端 Activity + 行编辑 + 历史 + 按键条
│       ├── TerminalView.kt    终端内核（行模型 / 颜色 / 换行 / 滚动 / IME）
│       ├── Session.kt         会话（优先 winsh，回退 /system/bin/sh）
│       ├── Prefix.kt          Termux 式私有目录 prefix
│       └── Version.kt
├── shell/                winsh（Rust：src/main.rs + 内嵌单测）
├── docs/PLAN.md          完整规划
├── artwork/              图标源图
└── .github/workflows/    android.yml / winsh.yml / release.yml
```

## 私有目录（prefix）

```
/data/data/io.win/files/
├── usr/                  运行时（wine / fex / winsh / 模板）
├── containers/<id>/prefix/
│   ├── drive_c/          C:
│   └── dosdevices/       c: → ../drive_c   z: → /
├── home/  tmp/  components/
```

## 构建

全部在 GitHub Actions 完成：

- **Android APK**：`Android APK` workflow（先编 winsh arm64 → 放进 jniLibs → gradle assembleDebug）
- **winsh**：`winsh (cmd shell)` workflow（cargo test + android arm64 + x86_64/i686 PE）
- **发布**：推 `v*` tag → `Release` workflow 自动发布 APK + winsh.exe

## 路线图

| 阶段 | 内容 | 状态 |
|---|---|---|
| M0 | 仓库骨架、终端 App、prefix、winsh 骨架、CI | ✅ |
| M2 | winsh 核心 cmd 语义 + 单元测试 | ✅ |
| M1 | Wine ARM64EC 三 pass 交叉编译 + FEX，`wineboot` 跑通 | ⏳ |
| M3 | 图形：XServer → DXVK/vkd3d + Turnip | ⏳ |
| M4 | winkrnl（.sys 用户态宿主）+ KernelSU 桥 | ⏳ |
| M5 | 打磨：原生优先、启动器、剪贴板、IME、手柄、多容器 | ⏳ |

## 许可

- App / winsh / winkrnl：**Apache-2.0**（见 [LICENSE](LICENSE)）
- 第三方组件（Wine LGPL-2.1、FEX MIT、DXVK zlib、vkd3d LGPL-2.1、Turnip MIT、libadrenotools BSD-2）保留各自许可
- 本项目不分发任何微软二进制（cmd.exe / ntdll.dll / Prism）

## 参考

- [PocketNT](https://github.com/everettjf/PocketNT)（用户态 NT 内核思路）
- [Vessel](https://github.com/prskid1000/Vessel)（Wine ARM64EC on Android 的实测解法）
- [Winlator](https://github.com/brunodev85/winlator)（XServer / 组件生态）
- ReactOS（原 FreeWin95，ntoskrnl / 驱动框架参考）
