# OpenArc with Nix

```bash
nix run github:levochkaa/OpenArc                # run it once
nix profile install github:levochkaa/OpenArc    # or install it; `nix profile upgrade OpenArc` updates it
```

Both need the `nix-command` and `flakes` features. x86_64 Linux only. The computer needs at least one font installed:
desktops have them, a minimal server may not (`sudo apt install fonts-dejavu-core`).

## Ubuntu 23.10 and later

Ubuntu lets only programs with an AppArmor profile make the user namespaces that Chrome's sandbox needs. The .deb
installs such a profile; Nix cannot write to `/etc`. Until the profile is there, OpenArc shows the command that installs
it from the package, in the terminal and in a window with Copy, and does not start. The same by hand, once (0.6.0 and
older need it: they end with `No usable sandbox!` in the log):

```bash
sudo tee /etc/apparmor.d/openarc-nix > /dev/null <<'PROFILE'
abi <abi/4.0>,
include <tunables/global>

profile openarc-nix /nix/store/*-openarc-*/opt/openarc/chrome-engine/chrome flags=(unconfined) {
  userns,
}
PROFILE
sudo apparmor_parser -r /etc/apparmor.d/openarc-nix
```

Then start OpenArc again. The profile holds for every later version from Nix and loads at each boot. It restricts
nothing: it only allows Chrome in the OpenArc package to make its sandbox. Do not turn the sandbox off with
`--no-sandbox` instead.

To undo it:

```bash
sudo apparmor_parser -R /etc/apparmor.d/openarc-nix
sudo rm /etc/apparmor.d/openarc-nix
```

NixOS and distributions without this restriction (Fedora, Arch, Debian) need none of this. How the package is made is in
[releasing.md](releasing.md#nix).
