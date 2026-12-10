# Syncing a vault

Rustidian does not include a synchronization service, an account or a phone app. Because a vault is an ordinary folder of Markdown files and attachments, a file synchronization tool can keep copies of it on several computers. [Syncthing](https://syncthing.net/) is the tested option.

Syncthing synchronizes directly between devices that approve each other; its connections are encrypted. It can work on a home network without storing notes with a cloud provider. A home server can join the folder as an always-on device, and it does not need Rustidian installed. Syncthing also runs on macOS and Windows, so a vault can be kept ready there while Rustidian itself remains Linux-only.

## Set up Syncthing

1. Install Syncthing on every computer that should keep a copy.
2. On the first computer, choose **Add Folder** and select the vault's root folder. Use **Send & Receive**.
3. Add the second computer as a remote device and share the folder with it. Approve the device and folder prompts on both sides.
4. On the second computer, choose where its copy of the vault should live.
5. Open the folder's [File Versioning](https://docs.syncthing.net/users/versioning) options and enable **Simple** or **Trash Can** versioning. Do this on every computer whose old copies you want to protect: versioning is local, and it applies when a change arrives from another device.
6. Wait until both sides report **Up to Date** before editing the same note on two computers.

When the computers are on the same network, Syncthing can usually connect directly. Across different networks, [Tailscale](https://tailscale.com/) is an optional private network layer that can make the devices reachable without changing router port-forwarding rules. It is not required for a home network.

## What synchronizes

Syncthing synchronizes the vault folder itself: notes, attachments, subfolders, creations, edits, renames and deletions. Files such as `.obsidian` settings inside the vault also synchronize because they are ordinary files, although Rustidian reads only selected Obsidian settings.

Rustidian's own settings, open tabs, workspaces, recovery snapshots and Agent sessions live outside the vault and do not synchronize. Each computer keeps its own application state. Unsaved editor buffers cannot synchronize because they exist only in memory.

## When the same note changes elsewhere

Rustidian treats a synchronized write like any other outside change:

- If the open note has no unsaved edits, Rustidian picks up the incoming content.
- If the note has unsaved edits, Rustidian keeps your buffer and does not overwrite the synchronized file. **Ctrl+S** refuses the overwrite and offers **Save a copy**; save your version under another name, then merge the two versions manually.

Syncthing does not merge simultaneous edits. If two devices change the same note before they synchronize, one version becomes the normal file and the other is preserved beside it as an ordinary Markdown file named like `Note.sync-conflict-YYYYMMDD-HHMMSS-deviceid.md`. Rustidian opens that conflict copy like any other note. Compare both versions, combine the text you want in the normal note, then remove or rename the conflict copy.

This is file synchronization, not real-time collaborative editing. The reliable rule is: let Syncthing become **Up to Date** before editing the same note on another computer.

## Safety limits

- Deletions synchronize too. Enable file versioning and keep separate backups.
- Versioning archives copies under the hidden `.stversions` folder when a change from another device replaces or deletes a file. It does not protect every local mistake, and it is not a backup.
- A normal synchronized copy on a home server is readable by anyone who can read that server's files. Protect the server with ordinary user permissions and disk encryption where appropriate.
- Synchronizing a vault to a phone does not make Rustidian run there. You still need a separate Markdown editor on that device.
