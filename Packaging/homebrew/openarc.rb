cask "openarc" do
  arch arm: "arm64", intel: "x64"

  version "0.6.12,63"
  sha256 arm:   "338de890e2088e32fb4b2701dec93b179b4c87735f7f830a1c8f29a5d67afda1",
         intel: "3615c55b02159d3b4c4fba2d6c6e10a24d0040bfb029a2016a00319d59b226c7"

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
