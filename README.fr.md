<p align="center"><a href="../../releases/latest"><img src="docs/banner-fr.png" alt="MxBattery, la batterie de vos souris et claviers Logitech à côté de l'horloge de Windows" width="100%"></a></p>

<p align="center">
  <a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/Seub0/MxBattery?label=version&color=2FAE4A" alt="Dernière version"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20(64%20bits)-1A7FE0" alt="Windows 10 et 11, 64 bits">
  <img src="https://img.shields.io/badge/Rust-Win32%20natif-B7410E" alt="Rust, Win32 natif">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-6E7781" alt="Licence MIT"></a>
</p>

<p align="center"><b><a href="../../releases/latest">Télécharger</a></b> &nbsp;·&nbsp; <a href="docs/technical.fr.md">Fonctionnement</a> &nbsp;·&nbsp; <a href="CHANGELOG.md">Historique</a> &nbsp;·&nbsp; <a href="README.md">English</a></p>

MxBattery affiche la batterie de vos souris et claviers Logitech à côté de l'horloge de Windows, avec un grand nombre lisible d'un coup d'œil. Il vous prévient avant la panne, et vous dit quand le câble peut être débranché.

C'est un seul programme d'environ 500 Ko, écrit en Rust directement sur l'API de Windows. Il ne demande ni installation, ni droits administrateur, ni Logi Options+. Il n'affiche pas de publicité, ne collecte aucune donnée et ne se connecte jamais à Internet.

MxBattery est un portage de [MxAkku](https://github.com/JanHeinemannSH/MxAkku) de **Jan Heinemann**, auteur de l'icône et du programme d'origine. Les [différences](#par-rapport-à-mxakku) sont détaillées plus bas.

## Fonctions

| Domaine | Ce que fait MxBattery |
|---|---|
| **Niveau visible d'un coup d'œil** | Un grand nombre et une barre de couleur, dessinés à la taille exacte de votre barre des tâches. |
| **Une icône par appareil** | Souris et clavier côte à côte. Chaque appareil peut être masqué dans le menu. |
| **Mise à jour immédiate** | L'appareil signale lui-même ses changements : le câble branché se voit aussitôt. |
| **Autonomie restante** | Une estimation en jours, d'après la façon dont votre batterie se vide vraiment. |
| **Alertes** | Une notification à 15 % (ou 10, 20, 30 %), une autre à 5 %, et une en fin de charge. |
| **Souris Logitech G** | Certaines ne donnent qu'une tension. Le niveau est alors estimé, et marqué « ≈ ». |
| **Clair et sombre** | L'icône et le menu suivent Windows, ou le thème de votre choix. |
| **Langues** | Français et anglais, et un fichier texte pour en ajouter une autre. |

<p align="center"><img src="docs/menu-fr.png" alt="Le menu de MxBattery, avec le thème sombre et le thème clair" width="100%"></p>

## Ce que montre l'icône

<p align="center"><img src="docs/icons-fr.png" alt="Tous les états de l'icône, sur une barre des tâches sombre et sur une claire" width="100%"></p>

- **Nombre gris :** l'appareil est en veille ou éteint. C'est son dernier niveau connu, et la bulle indique l'heure de la lecture.
- **Point d'interrogation :** aucun appareil n'a encore répondu. Bougez la souris ou appuyez sur une touche.

Survolez l'icône pour les détails, double-cliquez pour relire la batterie, faites un clic droit pour le menu.

L'autonomie apparaît quand la batterie a assez baissé pour être estimée. Il faut quelques jours sur une souris qui tient des semaines.

## Appareils compatibles

| Liaison | |
|---|---|
| Récepteurs Logi Bolt, Unifying et Lightspeed | Oui |
| Bluetooth | Oui |
| Câble USB | Si l'appareil parle HID++ par le câble |

L'appareil doit parler HID++ 2.0 et annoncer sa batterie de l'une de ces façons : `0x1004` (modèles récents comme MX Master 3S ou MX Keys), `0x1000` (modèles plus anciens comme MX Master) ou `0x1001` (certaines souris Logitech G).

Votre modèle fonctionne, ou pas ? [Dites-le](../../issues) : voir [Contribuer](#contribuer).

## Installation

1. Téléchargez le Zip de la [dernière version](../../releases/latest) et extrayez-le dans un dossier où il restera, par exemple `%LOCALAPPDATA%\MxBattery`.
2. Lancez `MxBattery.exe`.
3. Windows range souvent les nouvelles icônes derrière la flèche `^` : faites-les glisser à côté de l'horloge.
4. Faites un clic droit sur l'icône et choisissez **Démarrer avec Windows**.

> [!NOTE]
> **Windows peut afficher un avertissement au premier lancement**, car le programme n'est pas signé numériquement. Cliquez sur *Informations complémentaires*, puis *Exécuter quand même*. Chaque version indique le SHA-256 de ses fichiers pour vérifier le téléchargement, et tout le code source est dans ce dépôt.

**Pour le retirer :** décochez *Démarrer avec Windows*, choisissez *Quitter*, puis supprimez le dossier du programme, `%LOCALAPPDATA%\MxBattery` et la clé de registre `HKCU\Software\MxBattery`. Rien d'autre n'est écrit sur votre PC.

## Ajouter une langue

Au premier lancement, MxBattery crée un dossier `Lang` à côté du programme, avec `fr.ini` et `en.ini`. Pour ajouter une langue :

1. Copiez `fr.ini` ou `en.ini` sous le code de la langue, par exemple `es.ini`.
2. Traduisez ce qui suit chaque `=`.
3. Choisissez-la dans le menu **Langue**. La choisir à nouveau relit le fichier.

Un texte non traduit s'affiche en anglais. Un fichier que vous avez modifié n'est jamais écrasé par une nouvelle version. Les traductions sont les bienvenues dans ce dépôt.

## Par rapport à MxAkku

MxBattery part de MxAkku 1.4.0 et garde son icône, ses couleurs et ses alertes. Si vous voulez le programme le plus petit, ou l'allemand d'origine, MxAkku est un excellent choix.

| | MxAkku 1.4.0 | MxBattery |
|---|---|---|
| Langage, taille | C#, 97 Ko, utilise le .NET Framework fourni avec Windows | Rust, environ 500 Ko, autonome |
| Appareils affichés | Un seul, choisi dans le menu. La bulle les liste tous | Une icône pour chacun |
| Mise à jour | Toutes les 5 minutes | Dès que l'appareil signale un changement, plus un contrôle toutes les 5 minutes |
| Autonomie restante | Non | Estimée |
| Souris qui ne donnent qu'une tension | Non | Niveau estimé |
| Thème | Suit Windows | Suit Windows, ou votre choix |
| Interface | Anglais, allemand | Français, anglais, traduisible |

Quelques cas sont aussi traités autrement : un appareil remplacé par un autre sur le même récepteur, les anciens modèles pendant leur charge, et un programme déplacé après avoir activé *Démarrer avec Windows*. Voir l'[historique](CHANGELOG.md).

## État du projet

MxBattery est jeune, et la version 0.2 n'est pas une version finale. Le protocole, la lecture de la batterie, l'estimation de l'autonomie et les alertes sont couverts par des tests automatiques avec des appareils simulés. **La plupart des vrais modèles n'ont pas encore été essayés** : vos retours sont précieux.

Limites connues :

- Les appareils anciens qui ne parlent que HID++ 1.0 ne sont pas pris en charge.
- Sur une souris qui donne une tension, le niveau dépend de l'âge de la batterie et de la température : ce n'est qu'une estimation.
- Avec plusieurs icônes, il faut en survoler une pour savoir à quel appareil elle correspond.

## Compiler

Installez une version récente de [Rust](https://rustup.rs) et les Build Tools de Visual Studio avec le SDK Windows, puis :

```
cargo build --release
cargo test
cargo run --features demo
```

La dernière commande montre l'interface avec trois appareils simulés, dont la batterie se vide et se recharge en accéléré. Les commentaires du code sont en français.

## Contribuer

Les signalements, les idées et les traductions sont les bienvenus dans les [issues](../../issues), en français ou en anglais. Pour un appareil absent ou mal lu, lancez `MxBattery.exe --debug` : il écrit `test.txt` (le résultat) et `debug.txt` (les échanges bruts) à côté du programme. `debug.txt` contient les identifiants de vos appareils : relisez-le avant de le joindre.

## Crédits

- Programme d'origine, icône et dessins : [MxAkku](https://github.com/JanHeinemannSH/MxAkku), © 2026 Jan Heinemann, licence MIT.
- Portage et ajouts dirigés par Seubzero, avec du code écrit à l'aide d'un assistant IA (Claude).

MxBattery est publié sous [licence MIT](LICENSE). Les licences des composants inclus sont dans [THIRD-PARTY.txt](THIRD-PARTY.txt).

<sub>MxBattery n'est pas lié à Logitech. Logitech, MX Master, MX Keys, Logi Bolt et Lightspeed sont des marques de leurs propriétaires. Les images montrent des appareils simulés dans un environnement de test : les polices diffèrent un peu sur un vrai bureau Windows.</sub>
