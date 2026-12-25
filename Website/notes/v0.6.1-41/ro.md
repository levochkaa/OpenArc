OpenArc 0.6.1 păstrează videoclipul la vedere când ieși din fereastră, rulează din nou extensii Manifest V2 și te lasă să alegi o ediție pe Windows și Linux.

## Pe toate computerele

- Ieși din fereastră în timp ce rulează un videoclip și acesta trece în modul Imagine în imagine. Când revii, se întoarce în fila lui. O setare din Avansat dezactivează acest comportament.
- Butonul Înapoi la filă din Imagine în imagine aduce acum fereastra OpenArc în prim-plan.
- Extensiile Manifest V2 funcționează în continuare, inclusiv versiunea completă uBlock Origin.
- Panourile laterale ale extensiilor care se schimbă de la o filă la alta se deschid din nou, iar ferestrele pop-up care se închid singure dispar acum. Extensiile fixate și butoanele din bara de instrumente au aceeași formă și același efect la trecerea cursorului.
- Agenții se pot conecta cu datele tale de autentificare din 1Password. Pentru parolele salvate în OpenArc, confirmi o dată pe zi pentru fiecare agent.
- Filele din fundal cu grafică 3D își eliberează memoria video.
- Pictogramele site-urilor rămân în bara laterală după o întrerupere a conexiunii.
- Literele cu codiță, cum ar fi g și y, nu mai apar tăiate în etichete și în câmpurile de text.
- Am revizuit interfața în 46 de limbi, am corectat termenii greșiți și am tradus ce rămăsese în engleză.

## Mac

- Folosește cheile de acces din Portchei iCloud și din 1Password prin fereastra Google Chrome. OpenArc oferă mai întâi propria cheie de acces. Setarea este activată dacă Google Chrome este instalat.
- Mac-urile cu cip Apple și cele cu Intel au acum descărcări separate, fiecare cam de două ori mai mică. O imagine de disc universală este disponibilă în continuare, iar actualizările aleg versiunea potrivită pentru Mac-ul tău.
- Instalează cu Homebrew: `brew install levochkaa/tap/openarc`.

## Windows și Linux

- Alege o ediție în Setări ▸ General. Cea prestabilită are doar motorul Chrome și o descărcare mai mică. Ediția Completă adaugă Ladybird. Alte două ediții conțin doar Ladybird sau doar componenta web a sistemului.
- Instalările Windows și AppImage dinaintea acestei versiuni rămân pe ediția Completă. Pachetul `openarc` pentru apt și dnf nu mai include Ladybird: instalează `openarc-full` ca să îl păstrezi.

## Linux

- Pe Linux, poți instala OpenArc și cu Flatpak, Nix sau PKGBUILD-ul pentru Arch.
- Importul găsește noile dosare de profil Firefox și LibreWolf pe Linux.
