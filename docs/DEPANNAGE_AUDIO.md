# Guide de dépannage audio

Les journaux se trouvent dans **Paramètres → Général → Ouvrir le dossier des journaux** (`engine.log`, `engine-stderr.log`).

## Aucun son

1. Le voyant en haut à gauche est-il **orange** (« Sortie silencieuse ») ? Le périphérique n’a pas pu être ouvert. Ouvrez Paramètres → Audio, cliquez ⟳ Actualiser, choisissez le périphérique, Appliquer.
2. Testez avec **Son test 440 Hz** : s’il est inaudible, le problème est en dehors de NEXUS DJ (volume système, câble, autre application en mode exclusif).
3. Vérifiez : fader de volume de la voie levé, crossfader du bon côté, Master > 0, voie non coupée par les EQ (KILL affiché en rouge).
4. Les VU-mètres bougent mais rien ne sort : mauvais **canaux Master** (ex. une carte 4 sorties où les enceintes sont branchées sur 3-4).

## Craquements, coupures

- Augmentez la **taille du buffer** (256 → 512 → 1024).
- Regardez l’indicateur **DSP** en haut : un pic supérieur à 70 % signale une machine surchargée (fermez les applications lourdes, désactivez le key lock et les effets sur une platine pour comparer).
- Windows : profil d’alimentation « Performances élevées », pilotes à jour, désactivez les « améliorations audio » du périphérique.
- Ordinateur portable : branchez le secteur ; certains modes d’économie d’énergie provoquent des coupures.
- Préécoute sur un **second périphérique** : deux horloges indépendantes sont réconciliées par suppression/répétition d’échantillons ; de légers artefacts sont possibles. Préférez une carte multicanale.

## Latence trop élevée

Latence affichée en haut (ex. « 5.3 ms ») = taille du buffer / fréquence. Diminuez le buffer (128 ou 256) si la machine le permet. ASIO n’est pas pris en charge dans cette version (Windows utilise WASAPI).

## La préécoute (casque) n’est pas indépendante

Il faut **4 sorties** (2 pour le Master, 2 pour le casque) : une carte son DJ / interface multicanale, ou un second périphérique (ex. adaptateur USB casque). Réglez Paramètres → Audio → **Sortie casque**. Si la configuration est impossible, le message « Pas de sortie casque dédiée » reste affiché : c’est volontaire, NEXUS DJ ne prétend pas que la préécoute fonctionne.

Astuce sans carte multicanale : activez **Split** (préécoute à gauche, master à droite) avec un casque branché sur la sortie principale.

## Le périphérique a été débranché

NEXUS DJ détecte la perte, bascule sur le périphérique par défaut (ou en sortie silencieuse) et revient automatiquement sur le périphérique choisi dès qu’il est rebranché. Les platines conservent leur position.

## Fréquence d’échantillonnage

Changer de fréquence recharge les morceaux à la même position (quelques secondes). Utilisez la même fréquence que celle configurée dans le système (Windows : Panneau de configuration son → Propriétés → Avancé ; macOS : Configuration audio et MIDI).

## Son déformé / saturé

- Le limiteur Master empêche tout dépassement de 0 dBFS, mais un niveau trop poussé l’oblige à compresser (indicateur **LIM** orange) : baissez les gains ou le Master.
- Les LED de saturation des voies (rouge en haut des VU) signalent un gain trop fort : réduisez le Gain.

## Un fichier ne se charge pas

Message « Fichier introuvable » : le support est déconnecté ou le fichier déplacé (Paramètres → Bibliothèque → Rechercher les fichiers déplacés). « Format non pris en charge » / « fichier corrompu » : le fichier est illisible (ex. HE-AAC, DRM, fichier tronqué). Convertissez-le en FLAC/MP3.

## macOS : autorisations

Au premier lancement, ouvrez l’application par clic droit → Ouvrir (application non notarisée). Si un pilote audio demande l’accès au micro, NEXUS DJ n’enregistre rien.

## Diagnostic avancé

```bash
# liste des périphériques vus par le moteur
nexus-engine --list-devices
# moteur seul, en ligne de commande (JSON-lines sur stdin)
echo '{"id":1,"cmd":"audio.devices"}' | nexus-engine --data-dir /tmp/nx
```
