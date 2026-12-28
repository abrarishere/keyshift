# Keyshift

Turn your letter keys into something else, without moving your hands.

Out of the box it types numbers and symbols. Press **Ctrl+Alt+N** to switch it on, and again to get normal typing back. You can also left-click the tray icon.

Press **Ctrl+Alt+K** to keep the layout on screen while you learn it, and again to hide it.

## Not just numbers

A "layer" is simply a list of which key types what. Make your own for arrow keys, math symbols, brackets for coding, anything you like.

Right-click the tray icon, choose **Edit settings**, and add a layer next to `number`:

```json
"arrows": {
  "I": "Up", "J": "Left", "K": "Down", "L": "Right",
  "U": "Home", "O": "End"
}
```

Save, choose **Reload settings**, and press **Ctrl+Alt+L** to flip between layers.

A key can type one character, or be `Enter`, `Backspace`, `Delete`, `Escape`, `Tab`, `Space`, `Left`, `Right`, `Up`, `Down`, `Home`, `End`, `PageUp` or `PageDown`.

## Make it yours

Same settings file, under `overlay`:

- `theme`: `dark`, `light` or `auto`
- `colors`: your own, like `"accent": "#FF7A59"`. You can set `background`, `key`, `number`, `unused`, `text`, `muted` and `accent`. Leave one empty to keep the theme's.
- `opacity` (30 to 100) and `scale` (0.7 to 2.0)
- `position`: `bottom-right`, `top-center` and so on
- `duration_ms`: how long the popup stays
- `enabled`: `false` if you never want the popup

## Build it

```powershell
cargo build --release
```

The app lands in `target\release\keyshift.exe`. Windows 10 and 11.
