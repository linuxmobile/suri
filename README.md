# Suri · 刷り

> _A quiet space between the digital page and the printed world._

**Suri** — from 刷り, the impression left on paper — is a native printing atelier for Linux. It gathers the whole ritual into one calm window: choosing a document, seeing the sheet before it exists, tuning the press, and sending it to the queue.

Built with Rust and GPUI for Wayland, Suri speaks directly to CUPS and SANE. No browser, no bundled print daemon, no detour through a PDF viewer — just paper, light, and a little patience.

## Features

- **Documents that arrive quietly** — open PDFs, images (JPEG, PNG, WebP, GIF, BMP, TIFF), and CBZ comic archives by drag and drop, file picker, or clipboard.
- **A preview before the paper** — page thumbnails, arrow-key navigation, and mouse-wheel zoom keep the sheet in sight.
- **A real print setup** — printer, paper size, orientation, duplex, pages per sheet (1, 2, 4, 6, 9, or 16), page ranges, odd/even pages, reverse order, scaling, copies, quality, color mode, media type, input slot, resolution, and the driver options the PPD exposes.
- **The printer, understood** — CUPS queues, PPD capabilities, IPP supplies and status, and active jobs in the same place.
- **Scans, without leaving** — list SANE devices, choose color, grayscale, or line art, set resolution and source, preview the scan, then send it to the queue.
- **Diagnostics that explain** — CUPS, PPD, IPP, SANE, and folder checks in plain language, ready to copy.
- **Themes in JSON** — Suri, Nord, Catppuccin, Rosé Pine, Gruvbox, Tokyo Night, and Solarized in dark and light variants; add your own to the config folder.

## Requirements

Suri runs on Wayland and expects a working CUPS installation. A scanner is optional.

- Rust (2024 edition)
- A Wayland compositor
- CUPS (`libcups`)
- Poppler GLib, Cairo, and GLib
- SANE (`libsane`), optional

On Arch Linux:

```bash
sudo pacman -S --needed base-devel pkgconf rust poppler-glib cairo glib2 cups sane
```

Make sure the CUPS service is running:

```bash
sudo systemctl enable --now cups
```

## Build and run

```bash
git clone https://github.com/linuxmobile/suri.git
cd suri
cargo build --release
./target/release/suri
```

For a development build with logs:

```bash
RUST_LOG=debug cargo run
```

## A first print

1. Drop a PDF, image, or CBZ into the window — or press `Ctrl+O`.
2. Choose a printer from the sidebar. Suri reads its PPD and IPP capabilities.
3. Tune paper, layout, color, and quality in the right-hand panel.
4. Press `Ctrl+P`.

Grayscale choices are reflected in the preview before they reach the queue.

## Keyboard

| Shortcut       | Action                              |
| -------------- | ----------------------------------- |
| `Ctrl+O`       | Open documents                      |
| `Ctrl+V`       | Paste an image or file path         |
| `Ctrl+P`       | Print                               |
| `Ctrl+R`       | Refresh printer, supplies, and jobs |
| `Ctrl+D`       | Diagnostics                         |
| `Ctrl+Shift+S` | Scan a page                         |
| `Ctrl+T`       | Themes                              |
| `←` / `→`      | Previous / next page                |
| `Esc`          | Close overlay                       |
| `Ctrl+Q`       | Quit                                |

Mouse wheel over the preview zooms in and out.

## Configuration

Suri keeps its settings in `$XDG_CONFIG_HOME/suri` (usually `~/.config/suri`):

```json
{
  "theme": "Suri Dark",
  "printer": "HP_LaserJet",
  "scan_device": "epson2:libusb:001:004"
}
```

- `themes/` holds user themes as plain JSON. A theme with the same name as a built-in replaces it.
- `$XDG_CACHE_HOME/suri` (usually `~/.cache/suri`) holds clipboard images, scans, and temporary print files.

## Under the hood

- **GPUI** draws the interface on Wayland.
- **Poppler + Cairo** render PDF pages for preview; **pdf-writer** turns images and comic pages into a temporary print-ready PDF.
- **libcups** enumerates queues and submits jobs; **IPP** fills in supplies, status, and capabilities that the PPD does not describe.
- **SANE** is called directly for scanning.

## License

MIT.
