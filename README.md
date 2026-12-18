# mixkik

Un mixeur audio léger et indépendant pour streamer sous Windows, écrit en
Rust. Pas de pilote maison, et il consomme moins de 1 % d'un cœur de
processeur.

```
 Micro (fifine) ── effets ──┐
 Jeu      (capté direct) ───┼──► Casque   (volume de chaque appli réglé par mixkik)
 Discord  (capté direct) ───┤
 Spotify  (capté direct) ───┴──► Stream ──► CABLE Input ──► OBS
```

## Ce que ça fait

- **Entrées** : le micro, et le son de n'importe quelle appli (jeu, Discord,
  Spotify…) capté directement, sans câble virtuel ni réglage dans Windows.
- **Effets micro** : noise gate, égaliseur 3 bandes, compresseur, limiteur.
- **Sorties** : le casque, et un mix « stream » envoyé à OBS par VB-Cable.
- **Deux mix séparés** : chaque entrée a son propre niveau vers le casque et
  vers le stream. Baisser Discord dans ton casque ne change rien pour tes
  viewers, et inversement.
- **Interface façon table de mixage** : faders gradués, vumètres stéréo avec
  maintien de crête, voyant de gate et de compression.
- **Discret** : démarre avec Windows (option), se cache dans la zone de
  notification, retient tous les réglages.

## Pourquoi c'est sûr avec les anti-triches

mixkik n'installe **aucun pilote**. Il utilise seulement :

- les fonctions audio standard de Windows (WASAPI) ;
- [VB-Cable](https://vb-audio.com/Cable/), un câble virtuel gratuit et signé
  par Microsoft, pour passer le son à OBS.

Pas besoin du « mode test » de Windows, donc pas de souci avec Ricochet
(Call of Duty) ni avec les autres anti-triches.

## Installation

1. **Installer VB-Cable** (à faire une seule fois, ça demande les droits
   administrateur) : télécharger le pack sur
   [vb-audio.com/Cable](https://vb-audio.com/Cable/), dézipper, clic droit sur
   `VBCABLE_Setup_x64.exe` → *Exécuter en tant qu'administrateur* →
   *Install Driver*, puis redémarrer le PC.
2. **Installer mixkik** : télécharger `mixkik-…-installation.exe` dans les
   [versions publiées](https://github.com/d3Ita/mixkik/releases) et le
   lancer. Il s'installe pour ton compte seulement : **pas de droits
   administrateur**. Une case propose de le lancer avec Windows.
   Une archive `portable.zip` existe aussi, sans installation.

   > L'installateur n'est pas signé (un certificat coûte plusieurs centaines
   > d'euros par an). Windows affiche donc « Windows a protégé votre
   > ordinateur » : *Informations complémentaires* → *Exécuter quand même*.

Pour désinstaller : *Paramètres Windows → Applications*. Tes réglages sont
gardés dans `%APPDATA%\mixkik`.

## Brancher OBS

1. Dans OBS, ajouter une source **Capture audio (entrée)** et choisir
   **CABLE Output (VB-Audio Virtual Cable)**.
2. Dans *Propriétés audio avancées*, cocher les pistes voulues pour cette
   source (par exemple pistes 1 et 2 : live et VOD).
3. Retirer des pistes 1 et 2 les anciennes sources micro, jeu et Discord
   d'OBS, sinon on les entend en double.

### Spotify et les DMCA

Par défaut, **Spotify n'est pas envoyé au stream** : tout ce qui passe par
VB-Cable arrive sur les mêmes pistes, VOD comprise. Garde la source Spotify
d'OBS que tu as déjà, uniquement sur la piste 1 (live). mixkik règle quand
même son volume dans ton casque ; un clic sur « Stream » l'envoie au stream
si tu ne tiens pas à la séparation live / VOD.

## Utilisation

- **Faders** : de -∞ à +12 dB, plus précis autour de 0 dB. Glisser pour
  régler (avec Maj : réglage fin), molette : ±0,5 dB, double-clic : 0 dB.
- **Envois** : sous chaque entrée, un bouton et un petit fader par sortie.
  Le bouton allume ou coupe l'envoi, le fader règle son niveau.
- **Muet** : coupe une entrée ou une sortie, en douceur (pas de clic).
- **Effets micro** : l'onglet du même nom règle gate, égaliseur, compresseur
  et limiteur en direct. Le témoin « gate » s'allume quand tu parles.
- **Réglages** : choix des périphériques, des applis à capter, ajout ou
  suppression d'entrées et de sorties, lancement avec Windows.
- **La croix** cache la fenêtre : le mixeur continue de tourner. Pour quitter,
  clic droit sur l'icône dans la zone de notification → *Quitter*.

### Le jeu

L'entrée « Jeu » capte le premier exécutable lancé parmi une liste. Par défaut :
`cod.exe`, `Warframe.x64.exe`, `RocketLeague.exe`. Si ton jeu n'est pas
reconnu, ouvre *Réglages* pendant qu'il tourne : la liste « Applis qui ont du
son ouvert en ce moment » donne le nom exact à ajouter.

### Le volume des applis dans le casque

Les applis continuent de jouer directement dans ton casque, sans détour
(aucune latence ajoutée pour le jeu). Pour régler ce que tu entends, mixkik
pilote leur volume dans le mélangeur de Windows : fader de l'entrée × envoi
« Casque » × fader du casque. Il compense exactement cette baisse dans ce
qu'il capte, donc **le stream garde son niveau**, même si tu coupes une appli
dans ton casque.

Conséquences pratiques :

- ne règle plus ces applis dans le mélangeur de volume de Windows : mixkik
  remet son propre réglage toutes les deux secondes ;
- l'envoi « Casque » d'une appli monte au maximum à 0 dB (Windows ne sait
  pas amplifier une appli) ;
- quand mixkik s'arrête, chaque appli retrouve son volume normal.

## Réglages

Tout est dans `%APPDATA%\mixkik\config.toml`, un fichier texte lisible.
L'interface l'écrit toute seule ; un fichier abîmé est mis de côté
(`config.toml.bak`) et mixkik repart des réglages par défaut.

## Dépannage en ligne de commande

```powershell
mixkik --list-devices      # périphériques audio
mixkik --list-apps         # applis qui jouent du son
mixkik --headless          # le mixeur sans interface, avec les niveaux chaque seconde
```

Pour vérifier qu'OBS reçoit bien le son, l'outil `tone.exe` (dans l'artefact
de la CI ou après compilation) joue un bip :

```powershell
tone.exe "CABLE Input" 10
```

## Compiler

Il faut [Rust](https://rustup.rs/) (1.95 ou plus récent).

```powershell
cargo build --release
```

L'exécutable est dans `target\release\mixkik.exe`.

```powershell
cargo test --workspace
```

## Organisation du code

| Dossier          | Rôle |
|------------------|------|
| `crates/dsp`     | Effets et rééchantillonnage. Pur calcul, testé, sans allocation. |
| `crates/config`  | Lecture, validation et sauvegarde des réglages. |
| `crates/engine`  | Moteur audio WASAPI : un thread par entrée et par sortie. |
| `crates/app`     | Interface egui, icône de notification, ligne de commande. |
| `packaging`      | Script de l'installateur (Inno Setup). |
| `driver`         | Réservé au futur pilote virtuel (optionnel, pas encore commencé). |

### Choix techniques

- **Temps réel strict** : aucune allocation, aucun verrou ni appel système
  dans les boucles audio. Toute la mémoire est réservée au démarrage.
- **WASAPI en mode événement**, threads enregistrés auprès du service
  « Pro Audio » de Windows (MMCSS).
- **Files sans verrou** (`rtrb`) entre chaque entrée et chaque sortie.
- **Dérive d'horloge** : le micro USB, le casque et VB-Cable n'ont pas
  exactement la même horloge. Chaque sortie mesure le remplissage de ses files
  et ajuste très légèrement la vitesse de lecture (régulateur PI +
  interpolation cubique). Windows gère déjà les conversions 44,1 / 48 kHz,
  il ne reste qu'un écart de quelques millièmes : pas besoin d'un
  rééchantillonneur lourd.
- **Capture par application** (Windows 10 2004+) : le son de Spotify, Discord
  ou du jeu est lu directement, sans câble virtuel supplémentaire.
- **Volume casque des applis** : un thread de contrôle (hors temps réel)
  règle le volume de session Windows de chaque appli. La capture par
  application passe *après* ce volume ; le thread de capture la multiplie
  donc par l'inverse du volume appliqué, avec un lissage de quelques
  millisecondes. Mesuré : casque à -20 dB ou coupé (-80 dB), stream
  inchangé à 0,1 dB près.
- **Publication** : chaque tag `v*` déclenche la CI, qui compile, construit
  l'installateur et crée la version sur GitHub.

## Licence

[GPL-3.0-or-later](LICENSE). Tu peux utiliser, modifier et redistribuer
mixkik ; une version modifiée redistribuée doit rester sous la même licence.
