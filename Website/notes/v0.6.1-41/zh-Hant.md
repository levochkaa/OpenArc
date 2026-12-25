OpenArc 0.6.1 讓影片在您離開視窗後依然看得到，重新支援 Manifest V2 擴充功能，並讓您在 Windows 和 Linux 上選擇版本。

## 桌面版

- 影片播放時離開視窗，影片會切換為子母畫面；回來後，它會回到原本的分頁。在「進階」中關閉一項設定即可停用。
- 現在，點按子母畫面中的「返回分頁」會將 OpenArc 視窗移到最前面。
- Manifest V2 擴充功能可以繼續使用，包括完整的 uBlock Origin。
- 內容隨分頁變化的擴充功能側邊面板又能開啟了，會自行關閉的彈出視窗也會正常消失。固定的擴充功能和工具列按鈕採用一致的形狀和游標停留效果。
- 代理程式可以使用您 1Password 中的登入資訊登入。對於儲存在 OpenArc 中的密碼，每個代理程式每天只需要您確認一次。
- 使用 3D 圖形的背景分頁會釋放占用的視訊記憶體。
- 連線中斷後，網站圖示仍會保留在側邊欄中。
- g 和 y 等筆畫向下延伸的字母，在標籤和文字欄位中不會再被截斷。
- 我們檢查了 46 種語言的介面，更正了錯誤的用語，並翻譯了仍是英文的內容。

## Mac

- 可以透過 Google Chrome 的視窗使用 iCloud 鑰匙圈和 1Password 中的通行密鑰。OpenArc 會先提供自己的通行密鑰。如果已安裝 Google Chrome，此設定會是開啟狀態。
- Apple 晶片版和 Intel 版現在分開下載，大小都約為原來的一半。通用磁碟映像檔仍可下載，更新時會為您的 Mac 選擇合適的組建。
- 使用 Homebrew 安裝：`brew install levochkaa/tap/openarc`。

## Windows 和 Linux

- 在「設定」▸「一般」中選擇版本。預設版本只包含 Chrome 引擎，下載檔案較小。「完整版」加上了 Ladybird。另外還有兩個版本：一個只包含 Ladybird，另一個只使用系統網頁檢視。
- 在 0.6.1 之前安裝的 Windows 版和 AppImage 版會繼續使用「完整版」。apt 和 dnf 的 `openarc` 套件不再包含 Ladybird：如要保留，請安裝 `openarc-full`。

## Linux

- 在 Linux 上，還可以透過 Flatpak、Nix 或 Arch PKGBUILD 安裝 OpenArc。
- 在 Linux 上匯入時，可以找到 Firefox 和 LibreWolf 較新的設定檔資料夾。
