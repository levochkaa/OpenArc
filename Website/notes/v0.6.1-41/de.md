Mit OpenArc 0.6.1 bleibt Ihr Video sichtbar, wenn Sie das Fenster verlassen, Erweiterungen mit Manifest V2 laufen wieder, und unter Windows und Linux können Sie eine Edition wählen.

## Auf allen Desktop-Systemen

- Verlassen Sie das Fenster, während ein Video läuft, wechselt es zu „Bild im Bild“. Kommen Sie zurück, kehrt es in seinen Tab zurück. Eine Einstellung unter „Erweitert“ schaltet das aus.
- „Zurück zum Tab“ in „Bild im Bild“ holt jetzt das OpenArc-Fenster nach vorn.
- Erweiterungen mit Manifest V2 funktionieren weiterhin, auch das vollständige uBlock Origin.
- Seitenbereiche von Erweiterungen, die sich von Tab zu Tab ändern, lassen sich wieder öffnen, und Pop-ups, die sich selbst schließen, verschwinden auch. Angeheftete Erweiterungen und die Tasten der Symbolleiste haben jetzt dieselbe Form und denselben Hover-Effekt.
- Agenten können sich mit Anmeldedaten aus Ihrem 1Password anmelden. Bei Passwörtern, die in OpenArc gespeichert sind, bestätigen Sie einmal am Tag für jeden Agenten.
- Hintergrund-Tabs mit 3D-Grafik geben ihren Videospeicher wieder frei.
- Website-Symbole bleiben nach einem Verbindungsabbruch in der Seitenleiste.
- Buchstaben mit Unterlängen wie g und y werden in Beschriftungen und Textfeldern nicht mehr abgeschnitten.
- Wir haben die Oberfläche in 46 Sprachen durchgesehen, falsche Begriffe korrigiert und übersetzt, was noch auf Englisch war.

## Mac

- Verwenden Sie Passkeys aus dem iCloud-Schlüsselbund und aus 1Password über das Fenster von Google Chrome. OpenArc bietet zuerst den eigenen Passkey an. Die Einstellung ist aktiviert, wenn Google Chrome installiert ist.
- Für Apple Chip und Intel gibt es jetzt getrennte Downloads, jeder etwa halb so groß. Ein universelles Disk-Image ist weiterhin verfügbar, und Updates wählen die richtige Version für Ihren Mac.
- Installation mit Homebrew: `brew install levochkaa/tap/openarc`.

## Windows und Linux

- Wählen Sie unter „Einstellungen“ ▸ „Allgemein“ eine Edition. Der Standard enthält nur die Chrome-Engine und ist ein kleinerer Download. „Vollständig“ enthält zusätzlich Ladybird. Zwei weitere Editionen enthalten nur Ladybird oder nur die Webansicht des Systems.
- Windows- und AppImage-Installationen aus der Zeit vor dieser Version bleiben bei „Vollständig“. Das Paket `openarc` für apt und dnf enthält Ladybird nicht mehr: Installieren Sie `openarc-full`, um es zu behalten.

## Linux

- Unter Linux können Sie OpenArc auch mit Flatpak, Nix oder dem Arch PKGBUILD installieren.
- Der Import findet unter Linux die neueren Profilordner von Firefox und LibreWolf.
