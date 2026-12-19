# Thumbpad

**Turn a [Thumby Color](https://color.thumby.us) into a USB gamepad and a macro pad, and set it up from your desktop.**

Thumbpad is firmware for TinyCircuits' thumb-sized console, plus **Thumbpad Studio**, an app for mapping its buttons, building macros and trying them out live. All of it is written in Rust.

![Thumbpad Studio, sliding from Preview to Gamepad](docs/slide.gif)

## On the device

Pick a mode when it starts. **Gamepad** is a standard USB controller. **Macros** is a list of keystrokes to send, sorted into folders.

![The mode picker, gamepad, macro folders and a sent macro](docs/device-screens.png)

| | Gamepad | Macros |
|---|---|---|
| **D-pad** | Moves | Picks a macro |
| **A** | Button 1 | Opens a folder, or sends the macro |
| **B** | Button 2 | Back |
| **L / R** | Buttons 5 and 6 | Jump a page |
| **Menu** | Button 10 (Start); hold for 1 second to leave | |

Those are the starting Gamepad buttons. Each one can be changed.

## Thumbpad Studio

Plug in the Thumbpad and Studio loads what is on it. Change something and **Push changes** lights up; click it and the Thumbpad restarts with the new settings. If you unplug before pushing, your edits are kept while Studio stays open.

### Preview

The Thumbpad's real screen, live. Drive it with the mouse or keyboard, or press the real buttons and watch them light up. The list shows everything it does. In test mode nothing is typed, so you can try any macro safely.

![The Preview screen](docs/preview.png)

### Gamepad

Click a button, or press it on the Thumbpad to find it, and choose what it sends: a gamepad button, a key or shortcut, a macro, or nothing. The D-pad can also be arrow keys or WASD.

![The Gamepad screen, choosing a macro for R](docs/gamepad.png)

### Macros

Drag macros into folders. Build one by recording keys, pasting text, or adding steps by hand.

![The Macros screen](docs/macros.png)

## Getting started

You need a Thumby Color, a USB-C cable that carries data, [Rust](https://rustup.rs) and [picotool](https://github.com/raspberrypi/picotool) (`brew install picotool`).

> [!WARNING]
> This replaces the stock firmware, and saving macros overwrites the end of its file storage. Back up any games or saves first.

**1. Build the firmware**

```sh
rustup target add thumbv8m.main-none-eabihf
cd firmware
cargo build --release
picotool uf2 convert target/thumbv8m.main-none-eabihf/release/thumbpad-firmware -t elf \
  ../thumbpad.uf2 --family rp2350-arm-s
cd ..
```

**2. Flash it.** Switch the Thumby off, then hold **D-pad Down** while switching it on. The screen stays dark.

```sh
picotool load -v -x thumbpad.uf2
```

**3. Open Studio**

```sh
cargo run --release -p thumbpad-studio
```

To update later, hold **L + R + Menu** for 2 seconds to get back to the bootloader, or run `thumbpad bootloader`.

Studio is used and tested on macOS. It is built on cross-platform libraries, but has not been tried on Windows or Linux yet.

## Command line

The `thumbpad` tool does the same from a terminal, with settings in a text file you can keep in version control.

```sh
cargo install --path cli

thumbpad pull macros.toml     # save what is on the device
thumbpad check macros.toml    # look for mistakes, offline
thumbpad push macros.toml     # send it
thumbpad try down a           # press buttons in test mode and print what happens
thumbpad screenshot shot.png
```

```toml
[gamepad]
l = "hold cmd+z"
r = "macro Screenshot area"

[[folder]]
name = "Mac"
color = "orange"

[[macro]]
name = "Screenshot area"
folder = "Mac"
steps = ["cmd+shift+4"]

[[macro]]
name = "Open Terminal"
steps = ["cmd+space", "wait 400", "type Terminal", "wait 300", "enter"]
```

[`macros.example.toml`](macros.example.toml) explains every option. The Thumbpad holds up to 64 macros of 64 steps each, in 16 folders. Text is typed for a US keyboard layout.

## Is it safe to plug in?

- **Software can't use it to type.** Outside test mode, keystrokes only go out when someone presses a real button. Presses sent from the computer can move through menus and use gamepad buttons, nothing more.
- **Anything that can open its USB port can change its macros**, or restart it into the bootloader. There is no confirmation on the device, so treat it like any other programmable keyboard.
- **Macros are stored unencrypted.** Don't put passwords in them.

## How it fits together

| Folder | What it is |
|---|---|
| `firmware/` | The RP2350 firmware, on [Embassy](https://embassy.dev): USB, screen, buttons, storage |
| `ui/` | The device's screens and behaviour, shared by the firmware and the simulator |
| `sim/` | Draws those screens on a computer |
| `format/` | How settings are stored, and the button mapping |
| `proto/` | The USB serial protocol |
| `link/` | Talks to a Thumbpad from a computer |
| `macrofile/` | Reads and writes `macros.toml` |
| `cli/` | The `thumbpad` command |
| `studio/` | Thumbpad Studio, on [egui](https://github.com/emilk/egui) |
| `design/` | Mockups, and the script that draws the device |

`ui`, `format` and `proto` are `no_std`, so the same code runs on the device and the desktop.

## Development

```sh
# Everything that needs no device
cargo test --workspace

# Studio against the Thumbpad plugged in; puts its settings back afterwards
cargo test -p thumbpad-studio -- --ignored real_thumbpad

# The device's screens as PNGs, in shots/
cargo run -p thumbpad-sim --bin thumbpad-sim
```

`scripts/build.sh` builds the firmware on another Mac over SSH (set `THUMBPAD_BUILD_HOST`) and keeps every version in `builds/`. `scripts/flash.sh` puts the newest one, or any you name, on the device. `scripts/readme-shots.sh` redraws the pictures on this page.

If the picture on the panel looks shifted, hold **B** while switching on for an alignment test.

## License

[MIT](LICENSE).

## Credits

Studio uses the [Inter](https://rsms.me/inter/) typeface, under the SIL Open Font License. Thumby is made by [TinyCircuits](https://tinycircuits.com); this is an independent project and is not affiliated with them.
