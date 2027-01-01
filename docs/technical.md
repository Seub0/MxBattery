# How MxBattery works

[README](../README.md) · [Français](technical.fr.md)

## Talking to the device

Logitech devices speak **HID++**, a protocol carried by ordinary HID reports of 20 bytes. MxBattery looks for the HID interfaces that carry it: usage page `0xFF00`, usage `0x0002` for receivers, and `0xFF43`, usage `0xXX02` for devices connected without a receiver. It opens them in shared mode, so it can run alongside Logi Options+ or G HUB.

A receiver has six slots. Windows gives no error for an empty one: it simply never answers. MxBattery therefore questions all slots of all receivers together and waits once, for two seconds. Each device is displayed as soon as it has answered.

Every request carries a number from 1 to 15. A late answer to an earlier request, or an answer meant for another program, is recognized and ignored.

MxBattery only reads. It changes no setting on the device or the receiver.

## Three ways to report a battery

| Feature | Content | Notes |
|---|---|---|
| `0x1004` Unified Battery | Percentage, step, status | A few devices only give a step: shown as 100, 60, 20 or 5%. |
| `0x1000` Battery Status | Percentage, status | Reports 0 while charging, which means "unknown", not "empty". The last known level stays on screen. |
| `0x1001` Battery Voltage | Millivolts, flags | The level is interpolated on a typical discharge curve of a 3.7 V lithium-polymer cell. |

## Instant updates

A read is always pending on each interface. When a device announces a battery change, Windows wakes MxBattery up, and the announcement already contains the new level: no request is sent. The same mechanism reports an unplugged receiver, and tells that a sleeping device is back.

A full search still takes place every 5 minutes. It runs every minute while a displayed device is charging or does not answer, after standby, and when a Logitech device is plugged in.

## Recognizing a device

Devices are identified by the model and unit numbers they report, not by their slot. The same mouse keeps its icon and its history when it moves from a receiver to Bluetooth, and a new mouse paired in the slot of an old one is not mistaken for it. The identity is read again at each search.

Each device also keeps the same icon number, because Windows uses it to remember which icons you moved next to the clock.

## Time left

MxBattery records each level change with its time in `%LOCALAPPDATA%\MxBattery\history.csv`, for 60 days at most.

- Time is measured between two changes, never from the first reading: nobody knows how long the first level had already lasted.
- Nights and days without use count, so the result is in real days, not hours of use.
- The most recent discharge comes first. Older ones only complete it, until 20% of drop has been observed.
- A change that happened while the PC was off is placed in the middle of the absence.
- Nothing is shown below 3% of observed drop, or under 6 hours.

## Interface

The icon is drawn with GDI+ at the size of the taskbar, which has its own scaling. The menu is a real Windows menu whose lines are drawn by MxBattery, so the keyboard and screen readers still work.

Windows has no public function to darken the frame of a menu. MxBattery uses the one File Explorer relies on, available since Windows 10 1903. If it disappeared, only the thin frame would keep its default color.

## Tests

`cargo test` runs 45 tests, with no Logitech hardware needed. They cover:

- the decoding of the three kinds of battery;
- simulated receivers and devices: sleep, wake-up, replacement, unplugging, other programs talking at the same time;
- real Windows input and output calls, through a named pipe that plays the part of a receiver;
- the time estimate, the alerts, the drawing and the language files.

They do not replace a try on each real model.

## Files

| File | Role |
|---|---|
| `hidpp.rs` | HID++ frames and battery decoding |
| `monitor.rs` | Search, reading, events |
| `hid.rs` | Windows HID input and output |
| `history.rs` | History and time left |
| `app.rs` | Icons, alerts, timers |
| `menu.rs`, `gfx.rs` | Menu and drawing |
| `lang.rs`, `Lang/*.ini` | Texts |
| `settings.rs`, `win.rs` | Settings, Windows helpers |
| `sim.rs`, `demo.rs` | Simulated devices |
