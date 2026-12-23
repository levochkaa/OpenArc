# OpenArc from the release's .deb, its libraries taken from nixpkgs.
{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  dpkg,
  wrapGAppsHook3,
  alsa-lib,
  at-spi2-core,
  cairo,
  cups,
  curl,
  dbus,
  expat,
  gdk-pixbuf,
  glib,
  gtk3,
  libdrm,
  libgbm,
  libGL,
  libpulseaudio,
  libva,
  libx11,
  libxcb,
  libxcomposite,
  libxdamage,
  libxext,
  libxfixes,
  libxkbcommon,
  libxrandr,
  makeWrapper,
  mesa,
  nspr,
  nss,
  pango,
  pciutils,
  pipewire,
  systemdLibs,
  vulkan-loader,
  wayland,
  webkitgtk_4_1,
  xdg-utils,
  xorg-server,
  # The system web view, a third engine beside the bundled Chromium and Ladybird.
  withWebKitGTK ? false,
}:

let
  release = lib.importJSON ./release.json;
  packageVersion = "${release.version}.${release.build}";
in
stdenv.mkDerivation (finalAttrs: {
  pname = "openarc";
  version = "${release.version}-${release.build}";

  src = fetchurl {
    url = "https://github.com/levochkaa/OpenArc/releases/download/v${finalAttrs.version}/openarc_${packageVersion}-1_amd64.deb";
    inherit (release) sha256;
  };

  nativeBuildInputs = [
    autoPatchelfHook
    dpkg
    makeWrapper
    wrapGAppsHook3
  ];

  buildInputs = [
    alsa-lib
    at-spi2-core
    cairo
    cups
    glib
    gtk3
    libdrm
    libgbm
    libpulseaudio
    libx11
    libxcb
    libxcomposite
    libxdamage
    libxext
    libxfixes
    libxkbcommon
    libxrandr
    nspr
    nss
    pango
    pipewire
    stdenv.cc.cc.lib
    systemdLibs
  ];

  # Opened with dlopen, by the program and by libraries, so every file gets them.
  appendRunpaths = [
    (lib.makeLibraryPath (
      [
        curl
        dbus
        expat
        gdk-pixbuf
        gtk3
        libGL
        libpulseaudio
        libva
        pciutils
        pipewire
        vulkan-loader
        wayland
      ]
      ++ lib.optional withWebKitGTK webkitgtk_4_1
    ))
  ];

  dontConfigure = true;
  dontBuild = true;
  dontStrip = true;
  dontWrapGApps = true;

  installPhase = ''
    runHook preInstall

    mkdir -p $out/bin $out/share
    cp -r opt $out/opt
    cp -r usr/share/{applications,icons,metainfo} $out/share/
    app=$out/opt/openarc
    chmod -R u+rwX,go+rX,go-w $app

    # Nothing in the store is setuid: Chrome's sandbox uses user namespaces.
    rm $app/chrome-engine/chrome-sandbox
    # Where AppArmor restricts those, the app shows the command that installs this profile.
    install -m 644 ${./apparmor-openarc} $app/apparmor-openarc
    # nixpkgs' loader finds NixOS's drivers.
    ln -sf ${lib.getLib vulkan-loader}/lib/libvulkan.so.1 $app/chrome-engine/libvulkan.so.1
    # The app leaves updates to Nix.
    echo nix > $app/install-kind
    ln -s $app/openarc $out/bin/openarc

    runHook postInstall
  '';

  # In place: the app looks for `openarc` beside its engine to register itself as the default browser.
  # Outside NixOS nixpkgs' GL and Vulkan loaders find no drivers: Mesa's stand in there.
  postFixup = ''
    wrapProgramShell $out/opt/openarc/openarc "''${gappsWrapperArgs[@]}" \
      --run '[ -e /run/opengl-driver ] || {
        export __EGL_VENDOR_LIBRARY_DIRS="''${__EGL_VENDOR_LIBRARY_DIRS:-${mesa}/share/glvnd/egl_vendor.d}"
        export LIBGL_DRIVERS_PATH="''${LIBGL_DRIVERS_PATH:-${mesa}/lib/dri}"
        export GBM_BACKENDS_PATH="''${GBM_BACKENDS_PATH:-${mesa}/lib/gbm}"
        export VK_DRIVER_FILES="''${VK_DRIVER_FILES:-$(echo ${mesa}/share/vulkan/icd.d/*.json | tr " " :)}"
      }' \
      --suffix PATH : ${
        lib.makeBinPath [
          xdg-utils
          xorg-server
        ]
      }
  '';

  meta = {
    description = "Web browser with a sidebar of Spaces and tabs";
    homepage = "https://openarcbrowser.app";
    changelog = "https://github.com/levochkaa/OpenArc/releases/tag/v${finalAttrs.version}";
    license = lib.licenses.mit;
    mainProgram = "openarc";
    platforms = [ "x86_64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})
