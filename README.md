# Luna Settings

The Luna desktop and system settings application, built entirely on libLuna without GTK or
libadwaita. It covers appearance, displays, network, Bluetooth, sound, power, input,
shortcuts, printers, accounts, accessibility, notifications, wallpapers, languages and
system information.

## Building and running

```sh
cargo run
cargo test

# render a preview to PNG without Wayland
cargo run --bin preview -- --dark /tmp/luna-settings.png
```

Full documentation: [`docs/settings.md`](https://github.com/LunaDesktop/monorepo/blob/main/docs/settings.md).

## Demo

![Luna Settings](docs/images/demo-settings.gif)

## Screenshots

![Appearance settings](docs/images/luna-settings-appearance.png)

![General settings](docs/images/luna-settings-general.png)

![Network settings](docs/images/luna-settings-network.png)

![Sound settings](docs/images/luna-settings-sound.png)

![Display settings](docs/images/luna-settings-displays.png)

![Shortcuts](docs/images/luna-settings-shortcuts.png)

![Accounts](docs/images/luna-settings-users.png)

## License

GNU GPL v3.0 or later (`GPL-3.0-or-later`) — full text in [`LICENSE`](LICENSE).
© 2026 Luna Project.
