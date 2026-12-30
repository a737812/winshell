# WinShell

**在 Android 私有目录里搭一套 Windows 运行环境** —— 类 Termux 的 prefix（`io.win`），
原生高性能跑 `.exe`，多架构（ARM64 / x64 / x86），向 `.sys` 驱动加载与用户态 NT 内核模拟推进。
自带自研 shell **winsh**（不打包微软 `cmd.exe`，行为对齐 cmd）。

> 状态：**M0 骨架**。App 终端 + prefix 目录布局 + winsh 骨架 + GitHub Actions 构建已就绪；
> Wine ARM64EC + FEX 运行时在 M1 接入。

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

## 目录结构

```
winshell/
├── app/                  Android 工程（包名 io.win，纯原生 View，零 androidx）
│   └── src/main/
│       ├── java/io/win/  MainActivity / TerminalView / Session / Prefix / Version
│       └── res/mipmap-*  自绘图标（多密度 + adaptive icon）
├── shell/                winsh（Rust，编译为多架构 Windows PE）
├── docs/PLAN.md          完整规划
├── artwork/              图标源图
└── .github/workflows/    android.yml（APK）/ winsh.yml（PE 交叉编译）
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

所有构建都在 GitHub Actions 完成（本地不装工具链）：

- **Android APK**：`Actions → Android APK → Run workflow`，产物 `WinShell-debug-apk`
- **winsh PE**：`Actions → winsh (cmd shell)`，产物 `winsh-x86_64-pc-windows-gnu` / `winsh-i686-pc-windows-gnu`

## 路线图

| 阶段 | 内容 | 状态 |
|---|---|---|
| M0 | 仓库骨架、终端 App、prefix、winsh 骨架、CI | ✅ |
| M1 | Wine ARM64EC 三 pass 交叉编译 + FEX，`wineboot` 跑通，winsh 接进环境 | ⏳ |
| M2 | winsh 完整 cmd 语义 + 差分测试（真 cmd.exe 行为基线） | ⏳ |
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
