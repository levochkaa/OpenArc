OpenArc 0.6.1 manté el vídeo a la vista quan surts de la finestra, torna a executar extensions Manifest V2 i et deixa triar una edició a Windows i Linux.

## A tots els ordinadors

- Surt de la finestra mentre es reprodueix un vídeo, i el vídeo passa a Pantalla en pantalla. Quan hi tornes, el vídeo retorna a la seva pestanya. Una opció a Avançat ho desactiva.
- El botó Torna a la pestanya de Pantalla en pantalla ara porta la finestra d’OpenArc al davant.
- Les extensions Manifest V2 continuen funcionant, inclosa la versió completa d’uBlock Origin.
- Els panells laterals d’extensions que canvien d’una pestanya a l’altra es tornen a obrir, i les finestres emergents que es tanquen soles ara desapareixen. Les extensions fixades i els botons de la barra d’eines comparteixen la mateixa forma i el mateix efecte en passar-hi el cursor.
- Els agents poden iniciar la sessió amb les credencials del teu 1Password. Per a les contrasenyes desades a OpenArc, ho confirmes un cop al dia per a cada agent.
- Les pestanyes en segon pla amb gràfics 3D alliberen la memòria de vídeo.
- Les icones dels llocs es mantenen a la barra lateral quan es talla la connexió.
- Les lletres amb traç descendent, com la g i la y, ja no es tallen a les etiquetes ni als camps de text.
- Hem revisat la interfície en 46 idiomes, hem corregit termes erronis i hem traduït el que encara era en anglès.

## Mac

- Utilitza les claus d’accés del clauer de l’iCloud i de 1Password a través de la finestra de Google Chrome. OpenArc ofereix primer la seva pròpia clau d’accés. L’opció està activada si Google Chrome està instal·lat.
- Els Mac amb xip d’Apple i els Mac amb Intel tenen ara baixades separades, cadascuna d’aproximadament la meitat de la mida. Encara hi ha disponible una imatge de disc universal, i les actualitzacions trien la versió adequada per al teu Mac.
- Instal·la’l amb Homebrew: `brew install levochkaa/tap/openarc`.

## Windows i Linux

- Tria una edició a Configuració ▸ General. La predeterminada només porta el motor de Chrome i la baixada és més petita. L’edició Completa hi afegeix Ladybird. Dues edicions més porten només Ladybird o només la vista web del sistema.
- Les instal·lacions de Windows i AppImage anteriors a aquesta versió continuen a l’edició Completa. El paquet `openarc` per a apt i dnf ja no inclou Ladybird: instal·la `openarc-full` per conservar-lo.

## Linux

- A Linux, també pots instal·lar OpenArc amb Flatpak, Nix o el PKGBUILD d’Arch.
- La importació troba les noves carpetes de perfil de Firefox i LibreWolf a Linux.
