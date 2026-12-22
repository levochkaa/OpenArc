#!/bin/sh
# Flatpak runs this in /app/extra on the person's computer, once it has downloaded and checked the .deb.
set -e
bsdtar -xOf openarc.deb 'data.tar*' |
  bsdtar -xf - --no-same-owner --strip-components=2 --exclude './opt/openarc/apparmor-openarc' ./opt/openarc
rm openarc.deb
chmod -R u+rwX,go+rX,go-w openarc
cd openarc
mv chrome-engine/chrome chrome-engine/chrome.bin
ln -s /app/bin/openarc-chrome chrome-engine/chrome
# Zypak takes the sandbox helper's place; Chromium only looks for the file.
printf '#!/bin/sh\nexit 1\n' > chrome-engine/chrome-sandbox
chmod 755 chrome-engine/chrome-sandbox
# The app leaves updates to Flatpak.
echo flatpak > install-kind
