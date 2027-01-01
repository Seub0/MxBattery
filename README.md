<p align="center"><a href="../../releases/latest"><img src="docs/banner.png" alt="MxBattery, your Logitech mouse and keyboard battery next to the Windows clock" width="100%"></a></p>

<p align="center">
  <a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/Seub0/MxBattery?label=release&color=2FAE4A" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20(64--bit)-1A7FE0" alt="Windows 10 and 11, 64-bit">
  <img src="https://img.shields.io/badge/Rust-native%20Win32-B7410E" alt="Rust, native Win32">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-6E7781" alt="MIT license"></a>
</p>

<p align="center"><b><a href="../../releases/latest">Download</a></b> &nbsp;·&nbsp; <a href="docs/technical.md">How it works</a> &nbsp;·&nbsp; <a href="CHANGELOG.md">Changelog</a> &nbsp;·&nbsp; <a href="README.fr.md">Français</a></p>

MxBattery shows the battery level of your Logitech mice and keyboards next to the Windows clock, as a large number you can read at a glance. It warns you before the battery runs out, and tells you when the cable can come off.

It is a single program of about 500 KB, written in Rust directly on the Windows API. It needs no installer, no administrator rights and no Logi Options+. It shows no ads, collects no data and never connects to the Internet.

MxBattery is a port of [MxAkku](https://github.com/JanHeinemannSH/MxAkku) by **Jan Heinemann**, who designed the icon and the original program. The [differences](#compared-with-mxakku) are listed below.

## Features

| Area | What MxBattery does |
|---|---|
| **Level at a glance** | A large number with a colored bar, drawn at the exact size your taskbar uses. |
| **One icon per device** | Mouse and keyboard side by side. Any device can be hidden from the menu. |
| **Instant updates** | The device announces its own changes: plugging in the cable shows at once. |
| **Time left** | An estimate in days, based on how your battery actually drains. |
| **Alerts** | A notification at 15% (or 10, 20, 30%), another at 5%, and one when charging is complete. |
| **Logitech G mice** | Some only report a voltage. The level is then estimated, and marked with ≈. |
| **Light and dark** | Icon and menu follow Windows, or the theme you choose. |
| **Languages** | English and French, and a text file to add another one. |

<p align="center"><img src="docs/menu.png" alt="The MxBattery menu, with the dark and the light theme" width="100%"></p>

## What the icon shows

<p align="center"><img src="docs/icons.png" alt="Every state of the icon, on a dark and on a light taskbar" width="100%"></p>

- **Gray number:** the device is asleep or switched off. This is its last known level, and the tooltip says when it was read.
- **Question mark:** no device has answered yet. Move the mouse or press a key.

Hover over the icon for details, double-click it to read the battery again, right-click it for the menu.

The time left appears once the battery has dropped enough to be estimated. This takes a few days on a mouse that lasts for weeks.

## Supported devices

| Connection | |
|---|---|
| Logi Bolt, Unifying and Lightspeed receivers | Yes |
| Bluetooth | Yes |
| USB cable | If the device speaks HID++ over the cable |

The device must speak HID++ 2.0 and report its battery in one of these ways: `0x1004` (recent models such as MX Master 3S or MX Keys), `0x1000` (older models such as MX Master) or `0x1001` (some Logitech G mice).

Has your model worked, or not? [Tell us](../../issues): see [Contributing](#contributing).

## Installation

1. Download the Zip from the [latest release](../../releases/latest) and extract it to a folder where it can stay, for example `%LOCALAPPDATA%\MxBattery`.
2. Run `MxBattery.exe`.
3. Windows often places new icons behind the `^` arrow: drag them next to the clock.
4. Right-click the icon and choose **Start with Windows**.

> [!NOTE]
> **Windows may show a warning on first launch**, because the program is not digitally signed. Click *More info*, then *Run anyway*. Each release lists the SHA-256 of its files, so you can check your download, and the full source code is in this repository.

**To remove it:** untick *Start with Windows*, choose *Exit*, then delete the program folder, `%LOCALAPPDATA%\MxBattery` and the registry key `HKCU\Software\MxBattery`. Nothing else is written to your PC.

## Adding a language

On first launch, MxBattery creates a `Lang` folder next to the program, with `en.ini` and `fr.ini`. To add a language:

1. Copy `en.ini` under the code of your language, for example `es.ini`.
2. Translate what follows each `=`.
3. Choose it in the **Language** menu. Choosing it again reloads the file.

Texts you have not translated are shown in English. Files you have edited are never overwritten by a new version. Translations are welcome in this repository.

## Compared with MxAkku

MxBattery starts from MxAkku 1.4.0 and keeps its icon, its colors and its alerts. If you want the smallest program, or German out of the box, MxAkku is an excellent choice.

| | MxAkku 1.4.0 | MxBattery |
|---|---|---|
| Language, size | C#, 97 KB, uses the .NET Framework included in Windows | Rust, about 500 KB, self-contained |
| Devices shown | One, chosen in the menu. The tooltip lists them all | One icon for each |
| Updates | Every 5 minutes | As soon as the device reports a change, plus a check every 5 minutes |
| Time left | No | Estimated |
| Mice that only report a voltage | No | Estimated level |
| Theme | Follows Windows | Follows Windows, or your choice |
| Interface | English, German | English, French, translatable |

A few cases are also handled differently: replacing a device on the same receiver, older models while they charge, and a program that has been moved after *Start with Windows* was enabled. See the [changelog](CHANGELOG.md).

## Project status

MxBattery is young, and version 0.2 is not a final version. The protocol, the battery decoding, the time estimate and the alerts are covered by automated tests with simulated devices. **Most real models have not been tried yet**, so your reports are valuable.

Known limits:

- Older devices that only speak HID++ 1.0 are not supported.
- On a mouse that reports a voltage, the level depends on battery age and temperature, and is only an estimate.
- With several icons, hover over one to see which device it belongs to.

## Building from source

Install a recent version of [Rust](https://rustup.rs) and the Visual Studio Build Tools with the Windows SDK, then:

```
cargo build --release
cargo test
cargo run --features demo
```

The last command shows the interface with three simulated devices whose battery drains and charges in fast motion. Comments in the code are in French.

## Contributing

Bug reports, ideas and translations are welcome in the [issues](../../issues), in English or French. For a device that is missing or wrong, run `MxBattery.exe --debug`: it writes `test.txt` (the result) and `debug.txt` (the raw exchanges) next to the program. `debug.txt` contains the identifiers of your devices: read it before attaching it.

## Credits

- Original program, icon and drawings: [MxAkku](https://github.com/JanHeinemannSH/MxAkku), © 2026 Jan Heinemann, MIT license.
- Port and additions directed by Seubzero, with code written with the help of an AI assistant (Claude).

MxBattery is released under the [MIT license](LICENSE). The licenses of the bundled components are in [THIRD-PARTY.txt](THIRD-PARTY.txt).

<sub>MxBattery is not affiliated with Logitech. Logitech, MX Master, MX Keys, Logi Bolt and Lightspeed are trademarks of their owners. Images show simulated devices in a test environment: fonts look slightly different on a real Windows desktop.</sub>
