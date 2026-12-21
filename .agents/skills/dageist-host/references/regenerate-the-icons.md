# Regenerate The Icons

`crates/dageist-tauri/icons/icon.svg` is the source of every raster icon. After
a change to it, regenerate the icons with the command-line tool of Tauri 2,
which is installed as the `cargo tauri` subcommand. This procedure is the one
that needs the tool, and it runs from the directory of the host:

```sh
cd crates/dageist-tauri
cargo tauri icon icons/icon.svg -o icons
```

The tool also writes mobile icons and Windows Store icons. The desktop bundle
does not use them. Remove them, so that `icons/` holds these files:

- `icon.svg`
- `icon.png`
- `32x32.png`
- `128x128.png`
- `128x128@2x.png`
- `icon.icns`
- `icon.ico`

```sh
rm -rf icons/android icons/ios icons/64x64.png icons/Square*.png icons/StoreLogo.png
```

The list `bundle.icon` in
[tauri.conf.json](../../../../crates/dageist-tauri/tauri.conf.json) names the
files that the bundle uses.
