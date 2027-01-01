# Changelog / Historique

## 0.2.0

First public version, based on MxAkku 1.4.0. / Première version publique, à partir de MxAkku 1.4.0.

**English**

Added:
- One icon per device.
- Battery changes shown as soon as the device reports them.
- Estimated time left.
- Logitech G mice that only report a voltage (`0x1001`).
- Automatic, light or dark theme, chosen in the menu.
- English and French, in text files that can be edited and translated (`Lang` folder).

Handled differently from MxAkku:
- A device replaced by another one on the same receiver no longer keeps the old name until restart.
- Older models (`0x1000`) no longer look asleep while charging, and slow charging is recognized.
- *Start with Windows* follows the program when it is moved.
- Two devices of the same model always keep the same number.

**Français**

Ajouts :
- Une icône par appareil.
- Changements de batterie affichés dès que l'appareil les signale.
- Autonomie restante estimée.
- Souris Logitech G qui ne donnent qu'une tension (`0x1001`).
- Thème automatique, clair ou sombre, choisi dans le menu.
- Français et anglais, dans des fichiers texte modifiables et traduisibles (dossier `Lang`).

Traité autrement que dans MxAkku :
- Un appareil remplacé par un autre sur le même récepteur ne garde plus l'ancien nom jusqu'au redémarrage.
- Les anciens modèles (`0x1000`) ne paraissent plus endormis pendant la charge, et la charge lente est reconnue.
- *Démarrer avec Windows* suit le programme quand il est déplacé.
- Deux appareils du même modèle gardent toujours le même numéro.
