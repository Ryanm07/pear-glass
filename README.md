# Pear Glass: liquid glass for Windows 11

[Português](README.pt-BR.md)

**Pear Glass is a free, open source app that gives Windows 11 a liquid glass look, with an optional macOS-style dock.** The original taskbar, volume control, Start menu, search, quick settings, calendar, right-click menus, File Explorer and the Settings app turn into real glass that shows and bends what is behind it.

![Pear Glass on Windows 11: glass dock with icon magnification, genie effect when minimizing a window, and a glass right-click menu](imagens/demo.gif)

There is no installer and no system file is changed. Open it and it applies. Quit, and Windows goes back to how it was. It is written in Rust and draws on the graphics card.

**This is a beta.** It has been tested on a single computer: 64-bit Windows 11 Pro, build 26300, with an NVIDIA card. It may fail on other versions. If something breaks, open an issue with the log (icon near the clock > **Open log folder**).

## How it is different

- **It keeps the real Windows 11 taskbar.** Many glass taskbars replace it with one of their own. Here the glass goes behind the original, so its buttons, menus and notifications keep working.
- **It covers more than the taskbar.** Start menu, search, volume, quick settings, calendar, window previews, right-click menus, File Explorer and the Settings app share the same glass.
- **The dock is optional.** Use only the glass, only the dock with the genie effect, or both.
- **It is a single program.** It needs neither Windhawk nor any other tool.

## At a glance

| | |
|---|---|
| **Price and license** | Free, open source, GPL-3.0 |
| **Requires** | 64-bit Windows 11, version 22H2 or newer |
| **Memory when idle** | About 70 MB of RAM, under 1% of a PC with 8 GB |
| **Video memory when idle** | About 60 to 85 MB, taken from RAM on PCs without a dedicated card |
| **Installer** | None: one `PearGlass.exe` file |
| **Languages** | English, Português, Español, Français, Deutsch, Русский, 日本語, 简体中文 |
| **Internet access** | None |
| **Made with** | Rust, Direct3D 11 and DirectComposition |

Memory was measured on Windows 11 build 26300 with an RTX 3060 Ti, a 2560x1440 and a 1440x2560 monitor, and the dock on both.

## What it does

There are two parts, each with its own switch in the settings. Use either one or both.

### Liquid glass on Windows 11 (on by default)

- **Taskbar** in glass, whole or as islands. It is the real Windows taskbar, not a copy on top of it.
- **Volume** that grows out of the taskbar like a drop and flows back into it.
- **System panels**: quick settings, calendar and notifications, hidden icons, window previews and tooltips.
- **Start menu and search**, with their own transparency.
- **Right-click menus**, on the desktop, in folders and on the taskbar.
- **File Explorer and the Windows Settings app** in frosted glass that stays easy to read, with a slider for how frosted it is. Both are off by default and need the Windows dark theme.
- **Music on the taskbar**: cover, title and buttons for any player that talks to Windows.
- **Live wallpaper**: the glass follows Wallpaper Engine as it moves.
- **Light that follows the mouse** across the glass. Turn it off if you prefer still glass.
- **Settings** for transparency, curve, depth, color and shine, applied as you change them.

### Dock for Windows 11 (off by default)

- **macOS-style dock** in place of the taskbar: bottom, top or either side, on the main monitor, the other one or both.
- **Size**, icon magnification, search and keyboard language are up to you.
- **Genie effect** like the one on the Mac: a window flows into its dock icon when minimized and comes back out of it. It has its own switch and is also off by default.

Pear Glass speaks 8 languages: English, Portuguese, Spanish, French, German, Russian, Japanese and Simplified Chinese. It follows the language of Windows, and you can pick another one in the settings.

## Using it

1. Open `PearGlass.exe`. There is no installer.
2. Click the icon near the clock to open the settings.
3. To undo, right-click the icon and choose **Undo and quit**.

To remove everything, run the command below and then delete `PearGlass.exe`:

```powershell
.\PearGlass.exe --remover
```

It closes the program, turns off start with Windows and deletes the files it created in `%USERPROFILE%\.liquid-windows`.

Requires 64-bit Windows 11, version 22H2 or newer. A DirectX 11 graphics card is recommended: without one it runs on the processor and uses a lot more of it.

## Questions

### How do I get liquid glass on Windows 11?

Download Pear Glass, open `PearGlass.exe` and the glass is applied to the taskbar, Start menu, panels and menus. No other program is needed.

### Does it make the Windows 11 taskbar transparent?

Yes, and more than that. A transparent taskbar only shows the wallpaper. Pear Glass bends the image at the edges, blurs it, colors it and reflects light, and it also shows the windows behind the glass. The transparency slider goes from frosted to clear.

### Can I have a macOS dock on Windows 11 without the glass?

Yes. Turn on **Dock** and turn off **Pear Glass** in the settings. The genie effect has a switch of its own.

### Does it replace the taskbar or Windows files?

No files are replaced. The glass goes behind the real Windows taskbar. With the dock on, the taskbar is only hidden, and it comes back when you turn the dock off or quit.

### How much memory does it use?

About 70 MB of RAM when idle on the test computer, which is under 1% of a PC with 8 GB. With the settings window open it reaches about 80 MB. It also uses 60 to 85 MB of video memory, which comes out of RAM on PCs without a dedicated graphics card.

### Does it work on Windows 10?

No. It needs Windows 11, version 22H2 or newer.

### Which languages does it support?

English, Portuguese, Spanish, French, German, Russian, Japanese and Simplified Chinese. The program follows the language of Windows. To change it, open the settings and click the language name at the top. If a translation reads wrong, open an issue.

### Is it free?

Yes. It is free software under the GPL, with no ads, account or paid version.

## Windows and antivirus warnings

The program is **not signed**, so SmartScreen may warn you the first time. Your antivirus may be suspicious too, and for a real reason: to replace the background of the taskbar and panels, Pear Glass loads a DLL into Explorer and into the Start menu, search and panel processes, and into the Settings app if you turn on its glass. Some malware uses the same technique.

Do not turn off your protection because of it. If in doubt, read the code and build it yourself.

## If something goes wrong

- If Explorer crashes three times in a row, Pear Glass stops by itself, restores the original taskbar and no longer starts with Windows. Opening it by hand clears this.
- If the program is killed, the taskbar goes back to normal by itself.

## Known limits

- Right-click menus are glass on the taskbar, the Start button, app icons, the desktop and in folders. The menu of a folder opened by another program in a separate Explorer keeps the Windows look, and so does the classic "Show more options" menu.
- The genie effect covers the minimize button, clicking the dock and, with fullscreen video in the browser, the Windows+↓ shortcut. Windows+D, Windows+M and Windows+↓ on ordinary windows keep the Windows animation, and games are left out.
- With the dock at the top or on a side, Start and the Windows panels still open at the bottom.
- The glass on the Settings app is new. Other Windows apps keep their own look.
- Not tested: high contrast, auto-hiding taskbar, touch, AMD and Intel graphics and other Windows 11 versions.
- A Windows update can change the panels internally and leave one of them without glass.
- It may conflict with other programs that modify the taskbar or the Start menu.

## Privacy

Pear Glass does not access the internet and collects nothing. The image behind the glass is read from the screen, used on the graphics card and discarded. Settings and log stay in `%USERPROFILE%\.liquid-windows`.

## Building

You need [Rust](https://rustup.rs) and the Microsoft C++ tools, which the Rust installer offers.

```powershell
powershell -ExecutionPolicy Bypass -File construir.ps1
```

The program is written to `target\release\PearGlass.exe`. Tests:

```powershell
cargo test --release
```

There are two parts: `app` draws the glass, and `tap` is the DLL that hides the Windows backgrounds and gives them back on exit.

## License

Copyright (C) 2026 Ryanm07

Free software under the [GNU GPL, version 3](LICENSE). You may use, study and change it. If you share a copy or a version based on this code, you must keep the copyright notice, publish the full source code under the same license and say what you changed.

The name "Pear Glass" and its icon are not covered by that license. Modified versions need a different name and icon.

It comes with no warranty. The libraries it uses are listed in [TERCEIROS.txt](TERCEIROS.txt).

Pear Glass is not affiliated with Microsoft or Apple.
