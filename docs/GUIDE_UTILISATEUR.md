# Guide utilisateur — NEXUS DJ 1.0

## 1. Premier démarrage

1. Lancez NEXUS DJ. Le voyant en haut à gauche indique l’état du moteur audio (vert : périphérique actif ; orange : sortie silencieuse ; rouge : moteur arrêté).
2. Ouvrez **Paramètres → Audio** : choisissez votre périphérique, la fréquence (44,1 ou 48 kHz) et un buffer de 256 ou 512 échantillons. Cliquez **Appliquer**, puis **Son test** pour vérifier.
3. Si vous avez une carte son à 4 sorties ou plus, réglez **Sortie casque** sur « Même périphérique, autres canaux » (sorties 3-4). Sans cela, la préécoute n’est pas indépendante et l’interface l’indique (« Casque : non dédié »).

## 2. Constituer la bibliothèque

- **Importer un dossier** : bouton 🗀 au-dessus de la liste. Le dossier devient un « dossier musical » re-scanné par ⟳.
- **Importer des fichiers** : bouton ♫.
- **Clé USB / disque externe** : la clé apparaît dans « Clés USB / disques » avec son espace libre. ⌕ pour l’explorer, ⇩ pour importer tout son contenu, ⏏ pour l’éjecter.
- Morceaux d’un disque interne : ils restent où ils sont (pas de copie inutile).
- Morceaux d’une **clé USB ou d’un disque externe** : ils sont **copiés dans NEXUS DJ** à l’import (option activée par défaut dans Paramètres → Bibliothèque), et restent donc jouables quand la clé est retirée. Clic droit → *Copier dans l’application* pour des morceaux importés auparavant. Rien n’est jamais supprimé ni modifié sur vos supports.
- L’analyse (BPM, tonalité, grille, waveform) se fait automatiquement en arrière-plan ; le compteur « Analyse : N en attente » apparaît en haut.

Formats : MP3, WAV, FLAC, AIFF, AAC (.aac/.m4a), ALAC (.m4a), OGG Vorbis. Les fichiers corrompus ou non pris en charge sont signalés au chargement, sans plantage.

## 3. Parcourir et trier

- **Tri** : cliquez un en-tête (croissant, puis décroissant, puis aucun). **Maj+clic** ajoute un tri secondaire (ex. Genre puis BPM).
- **Recherche** : titre, artiste, album, genre, commentaire, tonalité (ex. « 8A »).
- **Filtres** : BPM min/max, roue Camelot, artiste, genre, disponibles uniquement.
- **♪ A / ♪ B** : suggestions harmoniques compatibles avec le morceau de la platine (même tonalité, ±1, relative majeur/mineur, et +2/+7 si activé dans Interface), avec un tempo ±6 %. Ce sont des indications : l’oreille reste juge.
- La colonne Camelot entoure en turquoise les tonalités compatibles avec la platine active.
- **Clic droit** sur un morceau : charger sur A/B, favoris, éditer BPM/tonalité/infos, ré-analyser, ajouter à une playlist, afficher dans le dossier, retirer de la bibliothèque (le fichier est conservé).

## 4. Charger et jouer

- Double-clic : charge sur la platine active (encadrée lors du dernier clic). Glisser-déposer un morceau sur l’en-tête d’une platine fonctionne aussi.
- Une platine **en lecture refuse** un nouveau chargement (protection anti-erreur en direct) ; mettez-la en pause d’abord.
- **PLAY** ▶ / ❚❚ — **CUE** façon CDJ :
  - en lecture : retour au point de cue et arrêt ;
  - à l’arrêt hors du cue : pose le point de cue ;
  - à l’arrêt sur le cue : lecture tant que le bouton est maintenu.
- **⏮ Début** : remet la lecture au début du morceau.
- Temps écoulé / restant ; le restant passe en rouge et l’aperçu clignote dans les 30 dernières secondes.

## 5. Tempo, tonalité, sync

- **Pitch** : fader vertical (haut = plus lent, convention platine vinyle), double-clic = 0, plage ±8/16/50 %.
- **KEY** (key lock) : modifie le tempo sans changer la tonalité.
- **♭ / ♯** : transpose de ±1 demi-ton (jusqu’à ±12), indépendamment du tempo.
- **◀ ▶** (maintenir) : pitch bend temporaire de ±4 %.
- **SYNC** : aligne le tempo (et la phase) sur l’autre platine ; gère les rapports ½ et ×2. **∞** : sync permanent (suit les changements de tempo de l’autre platine).
- **Q** (quantize) : cues et boucles calés sur la grille rythmique.
- Correction de BPM ou de grille : clic droit → Éditer (boutons ÷2, ×2, Original). La valeur détectée est conservée.

## 6. Jog wheels

- **Mode VINYL** : poser la souris sur le plateau = main sur le disque (arrêt) ; tourner = **scratch réel** (le son suit le geste) ; relâcher = reprise.
- **Mode CDJ** : en lecture, tourner = pitch bend ; à l’arrêt, tourner = recherche fine audible.
- **Anneau extérieur** : pitch bend dans les deux modes. **Maj + rotation** : recherche rapide.
- On peut aussi **glisser sur la waveform** : à l’arrêt = déplacer la tête de lecture, en lecture = scratch.

## 7. Hot cues, boucles, beat jump

- 8 hot cues par morceau : clic sur un pad vide = pose ; clic sur un pad posé = saut (à l’arrêt : lecture tant que maintenu). **Maj+clic** = suppression. **Clic droit** = nom et couleur.
- Boucles automatiques 1/4 à 32 temps (re-cliquer = sortir), **IN/OUT** manuels, **RELOOP/EXIT**, **½ / ×2**, **★** mémorise la boucle (clic droit sur une boucle mémorisée = supprimer).
- **◀◀ / ▶▶** : beat jump de 1 à 32 temps (une boucle active se déplace avec).
- Hot cues, point de cue et boucles mémorisées sont enregistrés et retrouvés au prochain chargement.

## 8. Table de mixage

- Par voie : **Gain**, **High / Mid / Low** (tout à gauche = KILL), **Filter** (gauche LPF, droite HPF, centre neutre), **CUE** (préécoute), fader de volume, VU-mètre avec indicateur de saturation.
- **Crossfader** : Progressive (mix), Rapide (scratch), Perso (réglable), ⇄ inversion. Double-clic = centre.
- **Master** avec limiteur de protection (l’indicateur LIM montre la réduction de gain).
- **Casque** : Cue↔Mst (mélange préécoute / master), volume, **Split** (préécoute à gauche, master à droite).
- Double-clic sur un bouton rotatif = valeur par défaut ; Maj pendant le glisser = réglage fin ; molette = pas à pas.

## 9. Effets

Trois emplacements par platine : choisir l’effet (Echo, Delay, Reverb, Filter, Flanger, Phaser, Noise), la durée en temps (synchronisée au BPM), **Wet** (dry/wet) et deux paramètres propres à l’effet. Le bouton numéroté active/désactive ; Echo, Delay et Reverb laissent leur queue s’éteindre naturellement.

## 10. Raccourcis clavier (par défaut)

| Action | A | B |
|---|---|---|
| Play/Pause | Z | M |
| Cue (maintenir) | A | J |
| Sync | S | K |
| Charger la sélection | Maj+← | Maj+→ |
| Loop 4 temps / Reloop | Q / W | U / I |
| Beat jump −4 / +4 | E / R | O / P |
| Pitch bend − / + | D / F | H / L |
| Préécoute | C | N |
| Effet 1 | V | B |
| Hot cues 1-4 | 1 2 3 4 | 7 8 9 0 |

Espace : play/pause de la platine active. ← / → : crossfader, ↓ : crossfader au centre. Ctrl+F : recherche. F11 : plein écran. Tout se modifie dans **Paramètres → Contrôleurs** (conflits signalés en orange, combinaisons système refusées).

## 11. Clés USB

- Débrancher une clé ne fait pas planter le logiciel : un message s’affiche, ses morceaux sont marqués indisponibles (barrés), métadonnées, cues et playlists sont conservés. Un morceau déjà chargé continue de jouer (il est en mémoire).
- Au rebranchement, même avec une autre lettre de lecteur, les chemins sont restaurés automatiquement.
- **Paramètres → Bibliothèque → Identifier** écrit un petit fichier `.nexusdj-volume` à la racine pour une reconnaissance certaine (facultatif).
- **Rechercher les fichiers déplacés** retrouve des morceaux déplacés/renommés grâce à leur empreinte.

## 12. Sauvegarde

Une sauvegarde automatique quotidienne est conservée (7 dernières) dans le dossier de données. **Paramètres → Général** : sauvegarder maintenant, restaurer (une copie de sécurité de l’état actuel est faite avant restauration).

Dossier de données : Windows `%APPDATA%\NEXUS DJ\data`, macOS `~/Library/Application Support/NEXUS DJ/data`.
