OpenArc 0.6.1 garde votre vidéo à l’écran quand vous quittez la fenêtre, fait de nouveau fonctionner les extensions Manifest V2 et vous laisse choisir une édition sous Windows et Linux.

## Sur tous les ordinateurs

- Quittez la fenêtre pendant la lecture d’une vidéo, et celle-ci passe en mode Image dans l’image. Revenez, et elle retourne dans son onglet. Un réglage dans Avancé désactive ce comportement.
- En mode Image dans l’image, le bouton Retour à l’onglet ramène maintenant la fenêtre d’OpenArc au premier plan.
- Les extensions Manifest V2 continuent de fonctionner, y compris la version complète d’uBlock Origin.
- Les panneaux latéraux d’extensions qui changent d’un onglet à l’autre s’ouvrent à nouveau, et les fenêtres contextuelles qui se ferment d’elles-mêmes disparaissent bien. Les extensions épinglées et les boutons de la barre d’outils ont la même forme et le même effet au survol.
- Les agents peuvent se connecter avec les identifiants de votre 1Password. Pour les mots de passe enregistrés dans OpenArc, vous confirmez une fois par jour pour chaque agent.
- Les onglets en arrière-plan qui affichent des graphiques 3D libèrent leur mémoire vidéo.
- Les icônes des sites restent dans la barre latérale après une perte de connexion.
- Les lettres à jambage, comme g et y, ne sont plus coupées dans les étiquettes et les champs de texte.
- Nous avons révisé l’interface en 46 langues, corrigé les termes erronés et traduit ce qui était resté en anglais.

## Mac

- Utilisez les clés d’accès du trousseau iCloud et de 1Password par la fenêtre de Google Chrome. OpenArc propose d’abord sa propre clé d’accès. Le réglage est activé si Google Chrome est installé.
- Les Mac avec puce Apple et les Mac Intel ont maintenant des téléchargements distincts, chacun environ deux fois plus léger. Une image disque universelle reste offerte, et les mises à jour choisissent la version adaptée à votre Mac.
- Installez OpenArc avec Homebrew : `brew install levochkaa/tap/openarc`.

## Windows et Linux

- Choisissez une édition dans Paramètres ▸ Général. L’édition par défaut ne contient que le moteur de Chrome et son téléchargement est plus léger. L’édition Complète ajoute Ladybird. Deux autres éditions contiennent uniquement Ladybird ou uniquement la vue web du système.
- Les installations Windows et AppImage antérieures à cette version restent sur l’édition Complète. Le paquet `openarc` pour apt et dnf ne contient plus Ladybird : installez `openarc-full` pour le garder.

## Linux

- Sous Linux, vous pouvez aussi installer OpenArc avec Flatpak, Nix ou le PKGBUILD pour Arch.
- L’importation trouve les nouveaux dossiers de profil de Firefox et de LibreWolf sous Linux.
