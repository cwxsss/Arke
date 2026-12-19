# What Arke changes on your system

Nothing unless you ask. This page lists what each choice changes and how it is undone.

## Files and shortcuts

- Settings live in `%APPDATA%\Arke`; the search index, the log and downloaded updates in
  `%LOCALAPPDATA%\Arke`.
- "Start when I sign in to Windows" is a shortcut in your Startup folder, and "Show Arke in the Start
  menu" one in your Start menu folder.
- Passwords for SFTP and WebDAV locations go to Windows Credential Manager, and only when you tick
  "Remember".

## The installer

The installer, if you use it, adds the uninstall entry Windows lists in Settings › Apps, for your
account, or for all users when you install it there. Only an all-users install asks for administrator
approval; it also writes the COM class described below.

## The search service

Settings › Search › Live updates installs a small Windows service, with administrator approval. It
reads only the file system's change journal and master file table, never file contents, and never
reports names inside other users' profile folders. Windows keeps it under
`HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\ArkeIndex`. You can remove it from the same
place.

## Default file manager and Win+E

In Settings › Integration, **Set as default file manager** and **Win+E global shortcut** are
independent. Each enables background operation. Turning off background operation disables both.

**Set as default file manager** registers the `open`, `explore` and `opennewwindow` verbs of
`Folder` under `HKEY_CURRENT_USER\Software\Classes`. It sets the default verb of `Folder\shell`
to `open` so “Show in folder” can open the directory and select the requested file.
If a directory or drive has a more specific handler, Arke can add `shell\Arke\command` under
`Directory` or `Drive` and select `Arke` as its default verb. The other program's own command stays
in place. Windows still handles virtual locations such as Control Panel.

**For programs running as administrator**, such as Task Manager's "Open file location": they don't
read per-user registrations, so turning the setting on also asks once for administrator approval to
register Arke's folder-open COM class under `HKEY_LOCAL_MACHINE\Software\Classes` (`CLSID` and `AppID`
`{8F3B6C21-4E7A-4D2B-9C5E-A1D04F7E3340}`, with "run as the signed-in user", so Arke never runs as
administrator). Declined, only those programs keep using File Explorer.

**Undoing it.** Whatever was there before is saved to `%APPDATA%\Arke\folder-handler-backup.json` and
put back exactly when you turn the setting off or run `arke --restore-explorer`. Turning it off or
removing Arke asks to remove the COM class again.

While Arke is the default file manager it also watches for new File Explorer windows, including
requests made with `explorer.exe /select,...`.

**Win+E global shortcut** registers `arke.exe --home` for the current user's
`CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command`.
Some File Explorer shortcuts share that command. While running, Arke also uses a keyboard hook
for Win+E because Windows and other file managers can bypass the registered command. It does
not record what you type. Windows may withhold key events from elevated applications. Other
programs with the same shortcut can also react to it. Some versions of Windows always open
File Explorer from its taskbar icon.

Choose whether Win+E brings the last used window forward, keeping its active tab and folder,
or opens a new window every time. When there is no window, either choice opens Arke using the
configured start location. This choice is independent of single-window mode.

## Folders you have no permission to open

A folder whose permissions refuse your account says so, with **Get access permanently…**, as File
Explorer's "Click Continue to permanently get access to this folder" does. After administrator
approval it adds your account to the folder's permissions with Full control, passed on to its
subfolders and files: the same change File Explorer makes. It stays after Arke is removed; take it
back in the folder's Properties › Security. Windows' own folders (System Volume Information,
WindowsApps, the Windows folder, and other folders that are both hidden and system) get no button.

**On Linux**, the setting makes Arke the app that opens folders (`inode/directory`) in your
`mimeapps.list` under `~/.config` (the desktop's own, such as `kde-mimeapps.list`, where it has
one), and lets Arke answer for the desktop's file manager on the session bus
(`org.freedesktop.FileManager1`), which browsers' "Show in folder" and the desktops' own tools call.
With no Arke running, the bus starts one for the call, through an activation file under
`~/.local/share/dbus-1/services`. Turning the setting off puts back what was there before. Nothing
outside your home folder changes.

GNOME's Home folder key (Super+E) opens whatever app opens folders, so it opens Arke with the
setting on. KDE Plasma's Meta+E is a shortcut of Dolphin itself and keeps opening it. To have it
open Arke: System Settings › Keyboard › Shortcuts, find Dolphin and remove Meta+E from it, then
Add New › Application, choose Arke, and give it Meta+E.

## Network access

Arke goes online only to check GitHub for a new version (about once an hour, can be turned off in
Settings › About and updates), to download one, and to reach the network shares, SFTP and WebDAV
locations you open yourself.

If GitHub is slow or blocked where you are, Settings › About and updates › Download route sends update
checks and downloads through a mirror (an `https://` address put in front of GitHub's) or an HTTP
proxy (`host:port`) you choose. Arke ships none of its own and uses one only if you type it in.
Whoever runs it sees your IP address and which Arke version you check for or download; nothing else
goes through it. When it fails, Arke asks GitHub directly and says so under the setting. Arke installs
only downloads signed with its own key, so a mirror or proxy can't slip in a changed or older version.

## Removing Arke

Settings › About and updates › **Remove Arke from this PC**. It disables both shell integrations and
puts the previous folder handler back, removes the search service if you installed it (Windows asks
for administrator approval for that part), the shortcuts, saved SFTP and WebDAV passwords, the jump
list, `%LOCALAPPDATA%\Arke`, `%APPDATA%\Arke` (unless you tick "Keep my settings") and finally the exe
itself, then shows what it removed.

From a terminal or a script: `arke --uninstall`, with `--keep-settings`, `--quiet` (no dialogs, only
the administrator prompt) or `--dry-run` (only lists what it would remove). Installed with Scoop?
`arke --uninstall` leaves the exe to it; remove it with `scoop uninstall arke`.

Removing Arke by hand instead? Turn both shell integrations off (or run `arke --restore-explorer`)
**before** deleting the exe, so folders keep opening in File Explorer. Already deleted it and folders
don't open? Run `arke --restore-explorer` with any copy of Arke, a portable one too.
