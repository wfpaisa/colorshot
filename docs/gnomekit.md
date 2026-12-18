# ColorShot and GnomeKit

[GnomeKit](https://github.com/wfpaisa/GnomeKit) is a GNOME Shell extension shared by several
apps. ColorShot can use it to let the user choose an area or a point on GNOME Wayland without
its own extension. GnomeKit only reports **where** the user pointed; the pixels always come from
the desktop's Screenshot portal (`org.freedesktop.portal.Screenshot`), which has its own consent.

## Order of the paths

Each mode tries the paths below in order and moves on only when one is not available at all
(not installed, an older version, permission denied). A cancelled selection ends the command.

| Mode | 1. ColorShot extension | 2. GnomeKit + portal | 3. Without either |
| --- | --- | --- | --- |
| Capture Area, OCR | `SelectArea` | `Selection.Select` (area, magnifier) and a portal capture cut with the monitor layout | ColorShot's own selector windows and a portal capture |
| Pick Color | `PickColor` (frozen desktop, keep extra colors with a right click) | `Selection.Select` (point, hidden pointer, 8× lens) and the pixel read from a portal capture; GNOME's picker when that pixel has no single color | ColorShot's own picker over a frozen capture |
| Capture Window | window frames from the extension | — (GnomeKit has no window list) | the portal's interactive capture |
| Capture Screen, Repeat | — | — | the portal |

ColorShot's own extension stays first because it does more today: right click keeps extra
colors, the frozen color picker, window frames for Capture Window, and zone-only captures that
are faster with several HiDPI monitors. Once those are not needed, the extension can be
disabled and GnomeKit takes over area selection, OCR and color picking.

## Correct pixels or none

The selection is in global logical pixels; the portal returns the whole desktop drawn at the
largest monitor scale. ColorShot maps one into the other with GnomeKit's SDK
(`gnomekit::capture`):

- The monitor layout is read, and monitor changes are counted, **before** the selector opens.
  If a monitor is plugged, unplugged, rotated, rescaled or moved before the capture arrives,
  the capture is refused with "The monitors changed during the capture; try again".
- The capture must be exactly the layout's bounding box at one scale. Anything else, such as an
  image from a fallback tool, is refused instead of cropped.
- Without a monitor layout (GnomeKit without the `monitor-layout` feature) the selector is not
  opened at all and the next path is used.
- On a monitor whose scale is lower than the largest one, the portal upscales its pixels; the
  area is still right but not pixel-exact (logged as "resampled").
- A color is read from the capture only when every capture pixel inside the chosen logical
  pixel has the same color. Otherwise, as on a resampled monitor or at a fractional scale where
  a logical pixel spans two physical pixels, GNOME's own picker chooses the color.

The selector is gone before GnomeKit reports the result, so it is never in the capture.
ColorShot's thumbnail window stays fully transparent until the capture arrives.

## Top bar icon

With GnomeKit, ColorShot's icon and menu are drawn in the top bar by GNOME Shell, without the
AppIndicator extension (`crates/core/src/panel.rs`). A click captures an area, a middle click
repeats the last area, and the menu has the eight entries GnomeKit allows: the three captures,
**Read Text / QR**, **Pick Color**, **Color Palettes**, **Preferences…** and **Quit**. GnomeKit
menus have no submenus, so the entries under **More** stay in the SNI tray only. The labels are
fixed when the icon is registered, so ColorShot registers it again when the language changes.

The icon needs `panel.indicators` and the `indicator-actions` feature, and
`colorshot-symbolic` installed in the icon theme (`just install` and `install.sh` do it; the
AppImage does not, so it keeps the tray). Without them, or when the user does not allow the
icon, ColorShot shows the SNI tray, which needs the AppIndicator extension, and tries GnomeKit
again every 30 seconds. While GnomeKit shows the icon the SNI one is removed, so it never
appears twice.

ColorShot asks for `panel.indicators` at startup only when nothing else could show its icon
(no SNI host on the bus), and only once per run: without it the app would have no icon or menu.
Otherwise it uses what was already allowed.

## Permissions

GnomeKit asks for these when the user starts a capture or the color picker, never at startup:

| Capability | Why |
| --- | --- |
| `pointer.select` | Show the selector and receive the chosen area or point |
| `windows.overlay` | Read the monitor layout used to map the selection into the capture |

A denial is respected: ColorShot uses the next path and does not ask again on that connection.

Each capture runs in its own short-lived process, so it opens a new GnomeKit connection. GnomeKit
remembers decisions only for apps it can verify: a system package, a Flatpak, or a program
enrolled in GNOME Settings with remembering turned on. A copy installed with `just install` or
`install.sh` in `~/.local` is unverified, so GnomeKit asks on **every** capture until it is
enrolled; with its own extension enabled, ColorShot never asks. The Screenshot portal asks
separately, as before.

## Manual test

1. Disable ColorShot's extension: `gnome-extensions disable colorshot@wfelipe.com`. Make sure
   GnomeKit is enabled.
2. Run `colorshot area`. GNOME Shell asks for access; allow it. Drag an area,
   including part of the top bar. The thumbnail shows exactly that area.
3. With two monitors at different scales (for example 100 % and 200 %), select an area on each.
   Both are right; `RUST_LOG=info colorshot area` logs "resampled" for the lower-scale one.
4. Start `colorshot area`, and before releasing the mouse change the display scale or unplug a
   monitor. The capture is refused with a message instead of a wrong crop.
5. Run `colorshot color`, point at a flat color and click: the HEX value is copied. On a
   fractional scale, point at a one-pixel edge: GNOME's picker opens instead.
6. Run `colorshot ocr` on some text: the text is copied.
7. Deny access in the GnomeKit dialog (or revoke it in GNOME Settings): ColorShot falls back to
   its own selector with no error.
8. Disable GnomeKit too: everything still works with ColorShot's own selector and the portal.
9. Enable ColorShot's extension again: it is used first, as before.
10. On KDE or another desktop nothing changes: GnomeKit is not on the bus and the existing paths
    are used.
