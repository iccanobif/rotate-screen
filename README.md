# rotate-screen

A small Windows-only Rust CLI that lists the connected desktop displays, lets you choose one, and applies a rotation using the Windows API.

## Features
- Enumerates the available screens
- Lets you select a display interactively
- Supports `0°`, `90°`, `180°`, and `270°` rotation
- Uses `EnumDisplayDevicesW`, `EnumDisplaySettingsExW`, and `ChangeDisplaySettingsExW`

## Requirements
- Windows
- Rust toolchain (`cargo`, `rustc`)

## Run
```powershell
cargo run
```

The app will:
1. show the available screens
2. ask which screen to rotate
3. ask which orientation to apply

Enter `q` at any prompt to exit without making changes.

## Notes
- Some monitors or GPU drivers do not support every rotation.
- If Windows rejects a mode, the CLI prints a clear error message instead of crashing.
- Rotating a screen can temporarily rearrange the desktop while the new mode is applied.
