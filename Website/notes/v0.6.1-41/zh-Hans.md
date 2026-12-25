OpenArc 0.6.1 让视频在您离开窗口后依然可见，重新支持 Manifest V2 扩展，并让您在 Windows 和 Linux 上选择版本。

## 桌面端

- 视频播放时离开窗口，视频会转为画中画；回来后，它会回到原来的标签页。在“高级”中关闭一项设置即可停用。
- 现在，点按画中画中的“返回标签页”会将 OpenArc 窗口移到最前面。
- Manifest V2 扩展可以继续使用，包括完整的 uBlock Origin。
- 内容随标签页变化的扩展侧面板又能打开了，会自行关闭的弹出窗口也会正常消失。固定的扩展和工具栏按钮采用统一的形状和悬停效果。
- 智能体可以使用您 1Password 中的登录信息登录。对于存储在 OpenArc 中的密码，每个智能体每天只需您确认一次。
- 使用 3D 图形的后台标签页会释放占用的显存。
- 连接中断后，网站图标仍会保留在侧边栏中。
- g 和 y 等带下伸笔画的字母，在标签和文本框中不会再被截断。
- 我们检查了 46 种语言的界面，更正了错误的用语，并翻译了仍为英文的内容。

## Mac

- 可以通过 Google Chrome 的窗口使用 iCloud 钥匙串和 1Password 中的通行密钥。OpenArc 会先提供自己的通行密钥。如果已安装 Google Chrome，此设置会处于开启状态。
- Apple 芯片版和 Intel 版现在分开下载，大小均约为原来的一半。通用磁盘映像仍可下载，更新时会为您的 Mac 选择合适的构建。
- 使用 Homebrew 安装：`brew install levochkaa/tap/openarc`。

## Windows 和 Linux

- 在“设置”▸“通用”中选择版本。默认版本只包含 Chrome 引擎，下载文件更小。“完整版”增加了 Ladybird。另外还有两个版本：一个只包含 Ladybird，另一个只使用系统网页视图。
- 在 0.6.1 之前安装的 Windows 版和 AppImage 版会继续使用“完整版”。apt 和 dnf 的 `openarc` 软件包不再包含 Ladybird：如需保留，请安装 `openarc-full`。

## Linux

- 在 Linux 上，还可以通过 Flatpak、Nix 或 Arch PKGBUILD 安装 OpenArc。
- 在 Linux 上导入时，可以找到 Firefox 和 LibreWolf 较新的配置文件文件夹。
