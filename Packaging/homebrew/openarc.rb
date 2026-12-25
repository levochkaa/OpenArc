cask "openarc" do
  arch arm: "arm64", intel: "x64"

  version "0.6.2,48"
  sha256 arm:   "dcab1ecca06cd72d42f2d3bce7799d42275f725490ddc9444b18991e9e348f9d",
         intel: "f198712c579d73b8f4c5e95bd52091c12c10ca087cccd5b7822359ef796b78bc"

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
