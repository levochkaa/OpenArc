OpenArc 0.6.1 tiene il video in vista quando esci dalla finestra, fa funzionare di nuovo le estensioni Manifest V2 e ti lascia scegliere un’edizione su Windows e Linux.

## Su tutti i computer

- Esci dalla finestra mentre un video è in riproduzione e il video passa in Picture in Picture. Quando torni, rientra nella sua scheda. Un’impostazione in Avanzate disattiva questo comportamento.
- In Picture in Picture, il pulsante Torna alla scheda ora porta in primo piano la finestra di OpenArc.
- Le estensioni Manifest V2 continuano a funzionare, compresa la versione completa di uBlock Origin.
- I pannelli laterali delle estensioni che cambiano da una scheda all’altra si aprono di nuovo, e i popup che si chiudono da soli ora spariscono. Le estensioni fissate e i pulsanti della barra degli strumenti hanno la stessa forma e lo stesso effetto al passaggio del mouse.
- Gli agenti possono accedere con le credenziali del tuo 1Password. Per le password salvate in OpenArc, confermi una volta al giorno per ogni agente.
- Le schede in background con grafica 3D liberano la memoria video.
- Le icone dei siti restano nella barra laterale quando cade la connessione.
- Le lettere con la coda, come g e y, non vengono più tagliate nelle etichette e nei campi di testo.
- Abbiamo rivisto l’interfaccia in 46 lingue, corretto i termini sbagliati e tradotto ciò che era rimasto in inglese.

## Mac

- Usa le passkey del portachiavi iCloud e di 1Password dalla finestra di Google Chrome. OpenArc propone prima la propria passkey. L’impostazione è attiva se Google Chrome è installato.
- I Mac con chip Apple e quelli Intel ora hanno download separati, ciascuno grande circa la metà. Resta disponibile un’immagine disco universale, e gli aggiornamenti scelgono la versione giusta per il tuo Mac.
- Installa con Homebrew: `brew install levochkaa/tap/openarc`.

## Windows e Linux

- Scegli un’edizione in Impostazioni ▸ Generale. Quella predefinita contiene solo il motore di Chrome ed è più leggera da scaricare. L’edizione Completa aggiunge Ladybird. Altre due edizioni contengono solo Ladybird o solo la vista web di sistema.
- Le installazioni di Windows e AppImage precedenti a questa versione restano sull’edizione Completa. Il pacchetto `openarc` per apt e dnf non include più Ladybird: installa `openarc-full` per mantenerlo.

## Linux

- Su Linux puoi installare OpenArc anche con Flatpak, Nix o il PKGBUILD per Arch.
- L’importazione trova le nuove cartelle dei profili di Firefox e LibreWolf su Linux.
