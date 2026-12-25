OpenArc 0.6.0 bringer den stabile computerbrowser til Windows og Linux. Mac-appen deler nu sin brugerflade i Rust og GPUI med dem begge.

## På alle computere

- Fold et Rum sammen uden at miste den aktuelle fane af syne, selv inde i en mappe. Træk en fastgjort fane ned under “Ny fane” for at frigøre den, også når listen er tom.
- Vælg et tema under opsætningen. Justér farverne i den samme editor, som du senere bruger i dit Rum.
- Hold markøren over Chat for at se en forhåndsvisning. Her kan du skrive, starte en samtale eller åbne en tidligere igen. Brug Cmd+B på Mac eller Ctrl+B på Windows og Linux til at holde Chat åben.
- Faner, som en agent åbner, vises samlet i sidebjælken. Den valgfri assistent bruger pi 1.11.0.
- Find “Rapporter et problem” i kommandofeltet. Du vælger selv, om du vil vedhæfte en diagnosticeringslog for den aktuelle session. Loggen indeholder ingen webadresser.
- Vi har skåret ned på arbejdet ved faneskift, sidebjælkens animationer og inaktivitet. Udvidelsesbutikken nævner nu OpenArc på knapperne til installation og fjernelse.

## Mac

- Den nye brugerflade bevarer din profil, dine Rum og dine faner. Den universelle version kører på Apple silicon og Intel.
- Vælg i Indstillinger, hvordan beskyttet video afspilles. Den eksperimentelle FairPlay-mulighed holder understøttede sider i Chromium med dine udvidelser. WebKit er der som reserve.
- Overskrifterne i udvidelsernes anmodninger forbliver nu synlige, og bekræftelsen bliver på skærmen.
- Udgaver med Ladybird indeholder Ladybird 2026.51.1.

## Windows

- Der er separate installationsprogrammer til x64 og Arm64.

## Linux

- OpenArc til x86_64 fås som AppImage, Debian-pakke og RPM. Den understøtter X11 og indbygget Wayland.
- Brug `openarc serve` til at køre browseren uden skærm. Fra kommandolinjen kan du logge ind, åbne sider og hente filer.

## Faner, søgning og synkronisering

- Når synkronisering er slået fra, beholder nye profiler fanerne, indtil du lukker dem. Eksisterende intervaller for automatisk arkivering bliver, som du har indstillet dem.
- Egne webstedssøgninger synkroniseres mellem enheder på samme konto. Kataloget har fået arXiv, Apple Developer og Yelp.
- Når du logger ind, beholder du dit eksisterende Rum. Åbne og sammenfoldede mapper følger dig på tværs af enheder.

