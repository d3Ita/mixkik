# mixkik

Un mixeur audio léger et indépendant pour streamer sous Windows, écrit en
Rust. Pas de pilote maison, et il consomme moins de 1 % d'un cœur de
processeur.

```
                              ┌──► OBS : une source par appli, à 100 %
 Jeu, Discord, Spotify…       │    (tu règles le stream dans OBS)
 jouent à 100 % dans un  ─────┤
 « câble muet » (VB-Cable)    └──► mixkik : une tranche par appli ──► ton casque
                                   (tu règles ton écoute dans mixkik)
```

Le but : **le stream et ton écoute sont réglés séparément**. OBS reçoit
chaque appli à fond, sur sa propre piste, et tu fais ton mix stream dans
OBS. mixkik fait ton mix à toi : baisser Spotify dans mixkik ne le baisse
que dans ton casque, jamais sur le stream.

## Ce que ça fait

- **Chaque appli a sa tranche, toute seule** : dès qu'un programme sort du
  son (jeu, Discord, Spotify, navigateur…), il apparaît dans le mixeur avec
  son nom ; quand il s'arrête, sa tranche disparaît. Rien à déclarer, rien de
  préréglé.
- **Ton écoute, sans toucher au stream** : mixkik ne modifie jamais le volume
  des applis dans Windows. Il les capte à 100 % et les mélange lui-même dans
  ton casque.
- **Alerte** si une appli est baissée dans le mélangeur de Windows (OBS la
  recevrait moins fort), avec un bouton pour la remettre à 100 %.
- **Interface façon table de mixage** : faders gradués, vumètres stéréo avec
  maintien de crête.
- **En option** : un micro avec effets (gate, égaliseur 3 bandes,
  compresseur, limiteur) et d'autres sorties, à ajouter dans *Réglages*.
- **Discret** : démarre avec Windows (option), se cache dans la zone de
  notification, retient tous les réglages.

## Pourquoi c'est sûr avec les anti-triches

mixkik n'installe **aucun pilote**. Il utilise seulement :

- les fonctions audio standard de Windows (WASAPI) ;
- [VB-Cable](https://vb-audio.com/Cable/), un câble virtuel gratuit et signé
  par Microsoft, qui sert de « câble muet » où jouent les applis.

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

## Mise en place (une seule fois)

### 1. Windows : les applis jouent dans le câble muet

*Paramètres → Système → Son* : choisis **CABLE Input** comme périphérique de
sortie par défaut. Toutes les applis y jouent désormais à 100 %, sans que tu
les entendes directement : c'est mixkik qui te les renvoie.

Dans Discord : *Paramètres → Voix et vidéo → Périphérique de sortie* →
*Par défaut*.

### 2. mixkik : ton casque

*Réglages → Sorties* : pour « Casque », choisis **ton vrai casque** (pas
« Par défaut », qui est maintenant le câble muet), puis *Appliquer*. Les
applis qui jouent apparaissent dans le mixeur.

### 3. OBS : une source par appli

1. Désactive (ou supprime) **Audio du bureau** : il contiendrait tout le
   câble muet, donc toutes les applis mélangées.
2. Pour chaque appli à envoyer au stream : *Sources → + → Capture audio
   d'application (BÊTA)*, puis choisis la fenêtre de l'appli.
3. *Propriétés audio avancées* : coche les pistes de chaque source. Par
   exemple :
   - jeu et Discord : pistes 1 et 2 (live et VOD) ;
   - Spotify : piste 1 seulement (live), à cause des DMCA.
4. Règle le niveau de chaque source dans le mélangeur d'OBS : c'est ton mix
   stream.

### 4. Le micro

Le plus simple : une source *Capture audio (entrée)* sur ton micro dans OBS,
avec ses filtres (porte de bruit, compresseur, égaliseur, limiteur).

### Le jeu : via mixkik ou en direct

Passer par mixkik ajoute environ 10 à 30 ms de retard entre le jeu et ton
casque (*Réglages → réserve* : plus bas = moins de retard, tant que ça ne
craque pas). Si tu préfères zéro retard pour le jeu : dans le *Mélangeur de
volume* de Windows, règle la sortie du jeu sur ton casque, et coupe son envoi
« Casque » dans mixkik pour ne pas l'entendre en double. Le jeu dans ton
casque et sur le stream sont alors liés : baisse-le pour toi dans le jeu,
remonte-le pour le stream dans OBS (filtre « Gain »).

## Utilisation

- **Faders** : de -∞ à +12 dB, plus précis autour de 0 dB. Glisser pour
  régler (avec Maj : réglage fin), molette : ±0,5 dB, double-clic : 0 dB.
- **Envois** : sous chaque entrée, un bouton et un petit fader par sortie.
  Le bouton allume ou coupe l'envoi, le fader règle son niveau. Une appli
  nouvelle va dans le casque, et nulle part ailleurs.
- **Muet** : coupe une entrée ou une sortie, en douceur (pas de clic).
- **Effets micro** : l'onglet du même nom règle gate, égaliseur, compresseur
  et limiteur en direct. Le témoin « gate » s'allume quand tu parles.
- **Réglages** : sorties, micro en option, applis retenues, lancement avec
  Windows.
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

### Le volume des applis dans Windows

mixkik ne touche jamais au volume des applis dans le mélangeur de Windows :
c'est ce volume que reçoit OBS. Si une appli y est baissée, sa tranche
affiche « Windows : 40 % » en orange, avec un bouton *Remettre à 100 %*.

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

Pour vérifier le montage, l'outil `tone.exe` (dans l'artefact de la CI ou
après compilation) joue un bip dans une sortie ; il apparaît dans mixkik
comme n'importe quelle appli :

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
| `crates/engine`  | Moteur audio WASAPI, détection des applis. |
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
- **Volume Windows intact** : la capture par application passe *après* le
  volume de l'appli dans Windows, pour mixkik comme pour OBS. mixkik ne le
  modifie donc jamais ; il le lit seulement pour prévenir s'il n'est pas à
  100 %.
- **Publication** : chaque tag `v*` déclenche la CI, qui compile, construit
  l'installateur et crée la version sur GitHub.

## Licence

[GPL-3.0-or-later](LICENSE). Tu peux utiliser, modifier et redistribuer
mixkik ; une version modifiée redistribuée doit rester sous la même licence.
