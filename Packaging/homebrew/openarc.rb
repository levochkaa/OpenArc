cask "openarc" do
  arch arm: "arm64", intel: "x64"

  version "0.6.13,65"
  sha256 arm:   "5edc8c4e353295f4e4053662db872a66b9b83052af58af006f024d6c0ca87f24",
         intel: "d2725f3846111a2ca46d1d39dd74e597aad7256ecf88a8b3ab00cf406a11a1f9"

  url "https://github.com/levochkaa/OpenArc/releases/download/v#{version.csv.first}-#{version.csv.second}/OpenArc-Chrome-#{version.csv.first}-#{version.csv.second}-#{arch}.dmg"
  name "OpenArc"
  desc "Web browser with a sidebar of Spaces and tabs"
  homepage "https://openarcbrowser.app/"

  livecheck do
    url :url
    regex(/^v?(\d+(?:\.\d+)+)-(\d+)$/i)
    strategy :github_latest do |json, regex|
      match = json["tag_name"]&.match(regex)
      next if match.blank?

      "#{match[1]},#{match[2]}"
    end
  end

  auto_updates true
  depends_on macos: :ventura

  app "OpenArc.app"
  binary "#{appdir}/OpenArc.app/Contents/Resources/bin/openarc"

  zap trash: [
    "~/.config/openarc",
    "~/.local/bin/openarc",
    "~/Library/Application Support/OpenArc",
    "~/Library/Caches/com.levochkaa.OpenArc",
    "~/Library/HTTPStorages/com.levochkaa.OpenArc",
    "~/Library/HTTPStorages/com.levochkaa.OpenArc.binarycookies",
    "~/Library/Preferences/com.levochkaa.OpenArc.plist",
    "~/Library/Saved Application State/com.levochkaa.OpenArc.savedState",
    "~/Library/WebKit/com.levochkaa.OpenArc",
  ]
end
