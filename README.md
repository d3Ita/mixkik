# mixkik

Un mixeur audio léger et indépendant pour streamer sous Windows, écrit en
Rust. Pas de pilote maison, et il consomme moins de 1 % d'un cœur de
processeur.

```
 Micro ── effets ───────────┐
 chaque appli qui sort du   ├──► Casque   (volume de chaque appli réglé par mixkik)
 son, détectée toute seule ─┴──► Stream ──► CABLE Input ──► OBS
```

## Ce que ça fait

- **Chaque appli a sa tranche, toute seule** : dès qu'un programme sort du
  son (jeu, Discord, Spotify, navigateur…), il apparaît dans le mixeur avec
  son nom ; quand il s'arrête, sa tranche disparaît. Rien à déclarer, rien de
  préréglé.
- **Le micro** : celui choisi dans Windows, ou un autre au choix.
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

Une appli qui apparaît pour la première fois **n'est envoyée nulle part
ailleurs que dans ton casque** : c'est toi qui choisis ce qui part au stream,
d'un clic sur « Stream ». Tout ce qui passe par VB-Cable arrive sur les mêmes
pistes, VOD comprise : laisse Spotify hors du stream et garde la source
Spotify d'OBS que tu as déjà, uniquement sur la piste 1 (live).

## Utilisation

- **Faders** : de -∞ à +12 dB, plus précis autour de 0 dB. Glisser pour
  régler (avec Maj : réglage fin), molette : ±0,5 dB, double-clic : 0 dB.
- **Envois** : sous chaque entrée, un bouton et un petit fader par sortie.
  Le bouton allume ou coupe l'envoi, le fader règle son niveau.
- **Muet** : coupe une entrée ou une sortie, en douceur (pas de clic).
- **Effets micro** : l'onglet du même nom règle gate, égaliseur, compresseur
  et limiteur en direct. Le témoin « gate » s'allume quand tu parles.
- **Réglages** : choix du micro et des sorties, applis retenues, lancement
  avec Windows.
- **La croix** cache la fenêtre : le mixeur continue de tourner. Pour quitter,
  clic droit sur l'icône dans la zone de notification → *Quitter*.

### Les applis

- mixkik regarde chaque seconde quels programmes ont du son
  ouvert dans Windows. Chacun prend sa tranche, avec le nom du programme
  (« Discord », « Call of Duty »…) et un voyant : vert quand il joue, gris
  quand il est silencieux.
- Une appli qui lance plusieurs processus (Discord, Spotify, les
  navigateurs) n'a qu'une tranche. Windows sépare le son par programme, pas
  par fenêtre ni par onglet : tous les onglets d'un navigateur partagent sa
  tranche.
- **mixkik retient ce que tu règles** sur une appli (niveau, muet, envois) et
  le réapplique à chaque fois qu'elle revient. *Réglages → Applis retenues*
  permet d'en oublier une.
- Jusqu'à 24 applis en même temps.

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
mixkik --list-apps         # applis détectées en ce moment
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
| `crates/engine`  | Moteur audio WASAPI, détection des applis, volume casque. |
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
- **Capture par application** (Windows 10 2004+) : le son de chaque appli est
  lu directement, sans câble virtuel supplémentaire.
- **Détection automatique** : un thread de contrôle liste les sessions audio
  de Windows (toutes les sorties), regroupe les processus d'une même appli et
  la range dans un emplacement libre. Les emplacements et leurs files sont
  préparés au démarrage : l'arrivée d'une appli ne provoque aucune
  allocation dans les threads audio.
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
