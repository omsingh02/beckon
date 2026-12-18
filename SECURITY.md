# Security Policy

Beckon lets a phone type on, and move the mouse of, a computer. A flaw in it can be serious, so please report problems privately and give us a chance to fix them before they are public.

## Reporting a vulnerability

Use GitHub's private reporting: open the repository's **Security** tab and choose **Report a vulnerability**. Please do not open a public issue or pull request for a security problem.

Tell us what you found, how to reproduce it, which versions are affected and what an attacker gains. A short proof of concept helps. We aim to reply within a week, to keep you posted while we work on a fix, and to credit you in the release notes if you would like that.

## Supported versions

Security fixes go into the latest release. Version 1 (the Windows-only C server) accepted every phone that could reach it, so anyone on the same network could control the computer; if you still run it, please upgrade.

## What Beckon protects, and what it does not

### It protects against

- **Eavesdropping and tampering on your network.** Wi-Fi traffic is encrypted and authenticated from end to end with the Noise protocol (`Noise_IK_25519_ChaChaPoly_BLAKE2s`). Other devices on the network cannot read what you type or inject input of their own, and a recorded packet cannot be played back a second time.
- **Strangers controlling your PC.** The server only accepts phones that have been *paired*. A phone can pair in one of two ways. It can scan the **QR code** the PC shows (on the first run, after **Pair a phone…** in the tray app's menu, and after you type `pair` or `qr` in the console server): the code holds a one-time token that works for one phone, once, for five minutes, and is carried inside the encrypted handshake, so other devices on the network cannot read it. Or it can pair while a **pairing window** is open: the first five minutes of the very first run, or after `pair` (or `--pair`). The window closes by itself as soon as one phone has paired, and when its time is up.
- **Something pretending to be your PC.** The phone remembers each PC by its public key. That key comes from the QR code scanned inside the app (which was on the PC's own screen, so a fake PC cannot supply its own), or from you comparing the fingerprint the phone shows with the one on the PC. A `beckon://pair` link opened from outside the app (a message, a web page, another app) is never used to pair a new PC, because anyone can send one and it proves nothing about where it came from: for a PC that is not already paired the phone contacts nothing and changes nothing, and asks you to scan the code in the app instead. If a PC later answers with a different key, the phone warns you and does not connect silently.
- **Leaks through logs.** The desktop app's log file (`beckon.log`, readable by you only, small and rotated) records what the program did, never what was typed or copied: an error names the kind of message that failed, not its content, and a test keeps it so. It does hold your PC's name and the addresses of your phones, so look through it before you share it in a bug report.
- **A tampered update.** Updating from inside the app fetches the new version from this repository's GitHub releases only (the program refuses any other address, and any connection that is not HTTPS), and installs nothing whose SHA-256 differs from the one in the `SHA256SUMS` published with that release; a file that does not match is deleted. That list is trusted only if it carries a signature by Beckon's release key, which the program carries and which is kept off GitHub (on the owner's computer, never in the release workflow), so changing a file *and* its checksum together on the release page is not enough: the update is refused. `install.sh` makes the same check before it installs anything. On Linux, installing a system package asks for your password through the system's own prompt, and the privileged step copies the package to a place only root can reach and checks the checksum again there, immediately before the package manager reads it, so nothing that runs as you can swap the file in between. On Android, the system installer also refuses any APK that is not signed with the same key as the installed app. A copy that an app store, Homebrew or Obtainium installed is updated by that tool, not by Beckon.
- **Secrets at rest.** The phone's own key and its list of paired PCs are stored encrypted, with a key kept in the Android Keystore, and are excluded from backups. The PC's identity key is protected with DPAPI on Windows and readable only by your user (file mode `0600`) on Linux and macOS.

### It does not protect against

- **A bad release that the owner signs.** The release key is what Beckon's self-update and `install.sh` rely on, so whoever holds it (and its password) can sign an update that every copy installs, and a release built from bad source and then signed is a bad release. Someone who only gets into the GitHub account or its release workflow cannot make a copy of Beckon accept anything: they cannot sign. They can still withhold or delay updates, and put files on the release page for people who download by hand without checking them. There is no way to revoke the key from outside; if it is lost or stolen, copies in the field have to be moved to a new one by an update signed before the loss (see [docs/code-signing.md](docs/code-signing.md), *Changing the key*). The first update that carries the key to a copy that has none is itself checked only the old way (SHA-256), so that one step is as strong as GitHub. The Android app is protected by its signing key, which Android checks.
- **Anyone on your network while a pairing window is open.** Pairing by window is approved by *opening the window*, not by confirming each phone on the PC: while it is open, any device that reaches the server can pair. That is why it is short, closes after one phone, and is closed by default. The QR code is the safer way, because only a phone that has seen the code can use it. Open a window only when you are about to pair, on a network you trust. The server console prints each phone it pairs, and `list` shows who is paired.
- **Anyone who can see the QR code.** Whoever can read your screen, or a photo of it, while the code is showing can pair a phone with your PC, once, within five minutes. Do not show the code on a shared screen or a stream, and type `close` or restart the server to withdraw it. Typing `qr` or `pair` again replaces it with a new code, and the old one stops working.
- **A fingerprint you do not compare.** When you do not scan the QR code inside the app (you pick a PC from the list or add it by address), the check that stops a fake PC is you comparing the code on the phone with the code on the PC. Tapping *They match* without looking gives that protection up. (The code is 80 bits of a hash of the key, so a look-alike key cannot be found in practice.)
- **Other programs running as you, and the tray app's page.** The tray app shows its QR code on a web page that it serves itself. The page is built to be of no use to anyone but you: it listens on `127.0.0.1` only, on a random port; every address starts with a secret of 128 random bits (so another page in your browser, or another user of the computer, cannot ask for the code or the buttons); a request whose `Host` is not that address is refused (against DNS rebinding); a request that changes something must come from the page itself; and a strict content policy lets the page load nothing from anywhere else. The secret address is kept in `panel.url` in Beckon's folder (readable by you only: mode `0600` on Linux and macOS, your profile's own folder on Windows) so that starting Beckon again can open the page of the copy that is running; the file is only trusted after that page answers, and only an address of exactly the shape Beckon writes is ever opened. Anything that can read your files can read that address, and can also read the identity key, so this gives up nothing that malware running as you did not already have. What the page can do is what its menu can: show a new code (which pairs one phone, once), switch starting at login on and off, and quit.
- **A compromised phone or PC.** Malware on the phone can use the paired connection. Malware on the PC runs as you, so it can read the identity key and, of course, already controls the machine.
- **Someone holding your unlocked phone.** A remote control is a remote control; Beckon adds no lock of its own. Use your phone's screen lock.
- **Losing a phone.** Today the PC can only forget *every* paired phone at once (`forget` in the server console); then pair the phones you still use again. The phone side can replace its own key under *Settings → Privacy and security*.
- **Network-level denial of service.** Anyone on your network can jam Wi-Fi or send junk to the server's UDP port. The server drops what does not authenticate and limits how many sessions it keeps, but does not promise to stay responsive under a deliberate flood.
- **The internet.** Beckon is meant for a trusted local network. Do not forward UDP port 5000 to the internet.
- **Being noticed.** Discovery is unauthenticated: anyone on the network can learn that a PC runs Beckon, its name and its public key. The public key is not a secret.
- **Bluetooth mode.** There, security is whatever the Bluetooth link between the phone and the PC negotiated (ordinary Bluetooth pairing and link encryption). Beckon adds nothing to it.
- **What you send to the PC's clipboard.** It is sent only when you press the button, and encrypted on the way, but once it is on the PC's clipboard, other programs on the PC can read it.

## Where the keys live

| | Location |
| :--- | :--- |
| PC identity key | Windows `%APPDATA%\Beckon\identity.key` (DPAPI); macOS `~/Library/Application Support/Beckon/identity.key`; Linux `$XDG_CONFIG_HOME/beckon/identity.key` (default `~/.config/beckon/`), mode `0600`. Override the folder with `--key-dir`. |
| Paired phones (PC side) | `trusted_clients.json` in the same folder: the phones' public keys, nothing secret. |
| The desktop app's log | `beckon.log` (and `beckon.log.1`, the older half) in the same folder; mode `0600`. What the program did, never what was typed. |
| The tray app's page address | `panel.url` in the same folder while the tray app runs (a secret address; mode `0600`). Removed when Beckon quits. |
| Phone's key and paired PCs | In the app's private storage, encrypted with `EncryptedSharedPreferences` and an Android Keystore key. |

Deleting `identity.key` gives the PC a new identity: every phone will then warn that the PC *has a new identity*, and you will compare the fingerprint again.

## Hardening tips

- Leave the default pairing policy alone. `--insecure-accept-any-client` accepts every phone forever and exists only for networks you completely control.
- Allow UDP port 5000 only from your local network in the PC's firewall.
- Download Beckon only from this repository's [releases](https://github.com/omsingh02/beckon/releases) and check what you downloaded (`SHA256SUMS`, which is signed with Beckon's release key, `minisign -Vm SHA256SUMS -P RWQBNRYsHCxiyBjLenvaa//Q5+e5MeRObalxIcJfjYHTs2gpL2hRZ6Ut`, and `gh attestation verify <file> --repo omsingh02/beckon`, which proves GitHub's build produced it from this repository). Until the Windows and macOS builds are code-signed ([docs/code-signing.md](docs/code-signing.md)) their first-start warnings are expected; a warning on a file whose attestation does not verify is not.
- Pair by scanning the QR code. If you pair by picking the PC in the list, compare the fingerprints: it takes five seconds, once per PC.
- After a phone is lost or sold, type `forget` on each PC it was paired with.
