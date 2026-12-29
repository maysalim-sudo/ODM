ODM 0.6.0 takes better care of big downloads. It checks that everything fits before your drive fills up, turns Google Drive's split zips into one row that extracts with one click, and can slow down while you need the internet for something else.

## New

- **Room to finish:** ODM checks that the whole queue fits on your drive. If it doesn't, it says how much is missing and offers **Save on another drive**. Downloads that don't fit wait instead of failing, and start by themselves once there is room.
- **Google Drive's zips as one row:** when Google splits a folder into many zips, ODM shows them together with their total progress, and tells you when one is missing.
- **Extract:** when all the zips are done, one click puts everything into one folder. Every file is checked, and the zips stay until you delete them.
- **Polite mode:** ODM slows down while your other apps or devices need the connection, and speeds up when they're done. Turn it on under Settings, Downloads. Torrents aren't slowed yet.
- **Update extension:** when the extension is loaded from ODM's folder, ODM can reload it for you.

## Changed

- "Remove finished downloads" keeps a set of zips in the list until all of it has finished.

## Fixed

- When the login behind a link ran out, ODM could save the website's sign-in page as part of your file. It now says the link expired and keeps what was already downloaded.

## Install or update

**Update the app and the extension together.** Until you update the extension, ODM will say it is older. If you loaded it from a folder, reload it once by hand on your browser's extensions page; from then on ODM can do it for you.

- **Windows:** ODM offers the update itself. Your downloads pause and continue afterwards.
- **Linux:** a copy of 0.4.3 or newer offers the update itself: an AppImage replaces itself, and a .deb or .rpm copy asks for your system password. From an older version, install the new package from this page once.
- **New install:** download **ODM-setup.exe** below and run it. The installer isn't code-signed yet, so Windows SmartScreen may show "Windows protected your PC". Choose **More info → Run anyway**.

## Browser extension

- **Chrome, Edge, Brave, Vivaldi, Opera:** load `odm-extension-chromium.zip` unpacked (Developer mode → Load unpacked) until the store listing updates.
- **Firefox and Floorp:** use `odm-extension-firefox.zip` until the add-on update is approved.

Full list: [CHANGELOG.md](https://github.com/maysalim-sudo/ODM/blob/master/CHANGELOG.md)

## Files

| File | What it is |
|---|---|
| `ODM-setup.exe` | The Windows installer (the same file as `ODM_0.6.0_x64-setup.exe`) |
| `ODM_0.6.0_x64-setup.exe` and its `.sig` | The installer under its versioned name, and its update signature |
| `ODM-amd64.deb`, `ODM-x86_64.rpm`, `ODM-x86_64.AppImage` | The Linux packages |
| `ODM_0.6.0_amd64.deb`, `ODM_0.6.0_x86_64.rpm`, `ODM_0.6.0_amd64.AppImage` and their `.sig` | The same Linux packages under versioned names, used by ODM's updater |
| `latest.json` | Used by ODM's updater; you don't need it |
| `odm-extension-chromium.zip` | The extension for Chromium browsers (load unpacked) |
| `odm-extension-firefox.zip` | The extension for Firefox and Floorp |
| `odm-extension-source.zip` | The extension's source code |
| `SHA256SUMS.txt` | Checksums of the files above |

Only download what you have the right to, and respect each site's terms.
