# Comment fonctionne MxBattery

[README](../README.fr.md) · [English](technical.md)

## Parler à l'appareil

Les appareils Logitech parlent **HID++**, un protocole transporté par des rapports HID ordinaires de 20 octets. MxBattery cherche les interfaces HID qui le portent : page `0xFF00`, usage `0x0002` pour les récepteurs, et `0xFF43`, usage `0xXX02` pour les appareils reliés sans récepteur. Il les ouvre en mode partagé, et peut donc tourner en même temps que Logi Options+ ou G HUB.

Un récepteur a six places. Windows ne signale pas d'erreur pour une place vide : elle ne répond jamais, c'est tout. MxBattery interroge donc toutes les places de tous les récepteurs à la fois et n'attend qu'une fois, deux secondes. Chaque appareil est affiché dès qu'il a répondu.

Chaque demande porte un numéro de 1 à 15. Une réponse tardive à une demande précédente, ou destinée à un autre programme, est reconnue et ignorée.

MxBattery ne fait que lire. Il ne change aucun réglage de l'appareil ni du récepteur.

## Trois façons d'annoncer une batterie

| Fonctionnalité | Contenu | Remarques |
|---|---|---|
| `0x1004` Unified Battery | Pourcentage, palier, état | Quelques appareils ne donnent qu'un palier : affiché comme 100, 60, 20 ou 5 %. |
| `0x1000` Battery Status | Pourcentage, état | Annonce 0 pendant la charge, ce qui veut dire « inconnu » et non « vide ». Le dernier niveau connu reste affiché. |
| `0x1001` Battery Voltage | Millivolts, indicateurs | Le niveau est interpolé sur une courbe de décharge typique d'une cellule lithium-polymère de 3,7 V. |

## Mise à jour immédiate

Une lecture est toujours en attente sur chaque interface. Quand un appareil annonce un changement de batterie, Windows réveille MxBattery, et l'annonce contient déjà le nouveau niveau : aucune demande n'est envoyée. Le même mécanisme signale un récepteur débranché, et le retour d'un appareil endormi.

Une recherche complète a tout de même lieu toutes les 5 minutes. Elle passe à une minute tant qu'un appareil affiché est en charge ou ne répond pas. Elle a lieu aussi à la sortie de veille et quand un appareil Logitech est branché.

## Reconnaître un appareil

Les appareils sont identifiés par les numéros de modèle et d'unité qu'ils donnent, pas par leur place. La même souris garde son icône et son historique en passant d'un récepteur au Bluetooth, et une souris neuve associée à la place d'une ancienne n'est pas confondue avec elle. L'identité est relue à chaque recherche.

Chaque appareil garde aussi le même numéro d'icône, car Windows s'en sert pour retenir les icônes que vous avez placées à côté de l'horloge.

## Autonomie restante

MxBattery note chaque changement de niveau avec son heure dans `%LOCALAPPDATA%\MxBattery\history.csv`, pendant 60 jours au plus.

- Le temps se mesure entre deux changements, jamais depuis la première lecture : personne ne sait depuis quand le premier niveau durait.
- Les nuits et les jours sans usage comptent : le résultat est en jours réels, pas en heures d'utilisation.
- La décharge la plus récente passe d'abord. Les plus anciennes ne font que la compléter, jusqu'à 20 % de baisse observée.
- Un changement survenu PC éteint est placé au milieu de l'absence.
- Rien n'est affiché en dessous de 3 % de baisse observée, ou de 6 heures.

## Interface

L'icône est dessinée avec GDI+ à la taille de la barre des tâches, qui a sa propre mise à l'échelle. Le menu est un vrai menu Windows dont MxBattery dessine les lignes : le clavier et les lecteurs d'écran fonctionnent toujours.

Windows n'a pas de fonction publique pour assombrir le cadre d'un menu. MxBattery utilise celle dont se sert l'Explorateur, présente depuis Windows 10 1903. Si elle disparaissait, seul le fin cadre garderait sa couleur par défaut.

## Tests

`cargo test` lance 45 tests, sans matériel Logitech. Ils couvrent :

- la lecture des trois types de batterie ;
- des récepteurs et appareils simulés : veille, réveil, remplacement, débranchement, autres programmes qui parlent en même temps ;
- les vrais appels d'entrée et de sortie de Windows, à travers un tube nommé qui joue le récepteur ;
- l'estimation de l'autonomie, les alertes, le dessin et les fichiers de langue.

Ils ne remplacent pas un essai sur chaque vrai modèle.

## Fichiers

| Fichier | Rôle |
|---|---|
| `hidpp.rs` | Trames HID++ et lecture de la batterie |
| `monitor.rs` | Recherche, lecture, événements |
| `hid.rs` | Entrées et sorties HID de Windows |
| `history.rs` | Historique et autonomie |
| `app.rs` | Icônes, alertes, minuteries |
| `menu.rs`, `gfx.rs` | Menu et dessin |
| `lang.rs`, `Lang/*.ini` | Textes |
| `settings.rs`, `win.rs` | Réglages, outils Windows |
| `sim.rs`, `demo.rs` | Appareils simulés |
