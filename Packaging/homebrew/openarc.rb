cask "openarc" do
  arch arm: "arm64", intel: "x64"

  version "0.6.9,57"
  sha256 arm:   "03ef29982b000328400fb0afa558525caffc6d57935b0652b9bc5e2b3d1a4d36",
         intel: "9899500779d4dc89bed5624591bb97884790591d1911b828b81fe4366e58e961"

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
