cask "openarc" do
  arch arm: "arm64", intel: "x64"

  version "0.6.14,66"
  sha256 arm:   "8a4f0c6566c3060c4cec4a9f2f5af1a7be587c3f0e73528fc3012070423a4f42",
         intel: "dcfc729126d0c01339026ee6c577341cb47ca4b176131d54db70901f7c5b9d06"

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
