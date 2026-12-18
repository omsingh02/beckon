# Code signing

Operating systems warn about programs they cannot tie to a known publisher: Windows shows *Windows protected your PC* (SmartScreen), macOS says it *cannot verify* the app, and Android's Play Protect asks before an app from outside the Play Store installs. A signed program shows who made it, and a notarized Mac app opens without a question. This page says what is signed today, what is not, and exactly what to set up to change that. Nothing here is needed to build or run Beckon.

## Where things stand

| File | Signed today | Effect |
| :--- | :--- | :--- |
| Android APK | **Yes**, with the project's release key | Phones can update the app in place, and a tampered APK is refused. Play Protect may still ask, because the app is not from the Play Store. |
| Windows installer and `.exe` | No | SmartScreen: *More info → Run anyway* |
| macOS `Beckon.app` and `.dmg` | Ad hoc only (what an Apple silicon Mac needs to run it at all) | Gatekeeper: *System Settings → Privacy & Security → Open Anyway*. The Accessibility permission usually has to be given again after an update. |
| Linux tarball | No (Linux has no such gatekeeper) | None |
| **Every file** | **A build attestation** and a SHA-256 in `SHA256SUMS` | Proves *which workflow run, from which commit,* built the file (see below) |
| **`SHA256SUMS`** | **A signature by the release key** (`SHA256SUMS.minisig`), made on the owner's computer | The updater and `install.sh` install nothing from a list without it: [The release key](#the-release-key) |

The release notes say, for each of Windows and macOS, whether that build was signed, and show the warning text only when it was not.

### Checking a download today

```bash
minisign -Vm SHA256SUMS -P RWQBNRYsHCxiyBjLenvaa//Q5+e5MeRObalxIcJfjYHTs2gpL2hRZ6Ut
sha256sum -c SHA256SUMS --ignore-missing
gh attestation verify beckon-windows-x86_64-setup.exe --repo omsingh02/beckon
```

The first line checks that the list of checksums is the one the owner signed; the second that the file is on the list. Do them in that order.

`gh attestation verify` checks a signature made by GitHub's own build system (Sigstore) over the file's digest: the file is the one that the `Release` workflow of this repository built, from the tagged commit. It does not make Windows or macOS stop warning; only the steps below do that.

## The release key

Everything above except the signature on `SHA256SUMS` is kept on GitHub, next to the files, so it vouches for them only as far as GitHub can be trusted: whoever can change a file on a release page (the owner's account, or the release workflow) can change its checksum too. The release key is what closes that. It is an ordinary [minisign](https://jedisct1.github.io/minisign/) (Ed25519) key pair:

- the **secret half** stays on the owner's computer (or on a hardware token, or an encrypted drive in a drawer), protected by a password, and is never given to GitHub, not even as an Actions secret: a secret in the workflow is a secret that whoever controls the workflow has;
- the **public half** is in the program (`crates/beckon-update/release-key.pub`, compiled in) and in the install script (`website/install.sh`, served from the website, not from GitHub), so someone who controls only one of GitHub, the website and a download mirror cannot make either accept a file;
- the signature is over `SHA256SUMS`, in minisign's plain form (`minisign -S -l`), which `minisign -V`, OpenSSL 3 or newer (the install script, when minisign is not installed) and the program can all check.

A release is therefore made in two halves. The **Release workflow** builds everything and leaves a **draft**, which nobody can download and no copy of Beckon can see. **`scripts/release.sh`** then calls `scripts/sign-release.sh` on your computer, which fetches the draft, checks that every file is listed with the right checksum and (unless told not to) has a build attestation from this repository's workflow, shows you what you are about to vouch for, signs `SHA256SUMS` with the key, checks the signature against the key the program carries, uploads it and publishes the release. An unsigned release that is published anyway (by hand, say) is announced by the updater as "not signed" with a link to the page, and is never installed by it; `install.sh` skips it.

### Making the key, once

Beckon's own release key is `crates/beckon-update/release-key.pub` (also written into `website/install.sh`); its secret half is not in this repository. A fork that makes its own releases has to make its own key first, which puts the public half in those same two places:

```bash
scripts/new-release-key.sh          # asks for a password; the secret key goes to ~/.minisign/beckon-release.key (an Ed25519 key: minisign 2 makes another kind unless asked with -E, and Beckon checks only Ed25519)
cargo test -p beckon-update         # checks that the program and website/install.sh carry the same key
git add crates/beckon-update/release-key.pub website/install.sh && git commit
```

Then **copy the secret key file somewhere else that is off GitHub and off your everyday computer** (a USB stick in a drawer, a password manager's file storage), and keep the password where you will find it again. Losing the key is not a disaster, but it is a nuisance: see below. `scripts/sign-release.sh` takes `--key FILE` (or `BECKON_RELEASE_KEY`) if the key lives somewhere else, such as a mounted drive.

Do this before the first release that contains the change. Copies of Beckon built *before* it have no key and go on checking SHA-256 only; they get the key by installing the first signed release, and every update after that is checked.

### Changing the key

The program accepts a signature by **any** key in `PINNED` (`crates/beckon-update/src/signature.rs`), so a key can be replaced without stranding anyone, in two releases:

1. Make the new key. Add its public file next to the old one and list both in `PINNED`, and put the new key in `website/install.sh` (it has one `RELEASE_KEY`, so install.sh moves with the second release). Release this **signed with the old key**. Copies that update now trust both.
2. When enough copies have updated, release again **signed with the new key**, with the old one removed from `PINNED` if you want it gone.

If the key is **lost** (no copy, no password), nothing can be signed that existing copies trust: they will announce releases as "not signed" and the people using them have to install the next one by hand (or with `install.sh` once it carries a new key). If it is **stolen**, that is the same as a compromised account for as long as the thief has it, and the fix is the same two releases: rotate with a release signed by a key the thief does not have. That is only possible if you still hold the old one, which is the reason to keep two copies.

### Trying it without the real key

A **development build** (not a release build) can be given a key of its own with `BECKON_DEV_UPDATE_KEY` (a minisign public key's second line) and pointed at a local fake of GitHub with `BECKON_DEV_UPDATE_ORIGIN`, to try the whole update. A release build ignores both, so no setting on someone's computer can make it trust another key.

## Turning signing on

The release workflow already contains the signing steps. Each switches on by itself when its secrets exist, and is skipped when they do not, so adding them is the whole change.

### Windows: SignPath Foundation (free for open source)

[SignPath Foundation](https://signpath.org/) signs open source projects for free, with a certificate in the Foundation's name (the publisher shows as *SignPath Foundation*). Check their current terms; at the time of writing a project needs an OSI-approved licence, to be released and actively maintained, to say how it signs, and its maintainers to use two-factor sign-in.

1. **Apply** through the *Apply* link at <https://signpath.org/> for `omsingh02/beckon`. Once the project is approved, SignPath creates an organization for it.
2. **In SignPath** (the web page of that organization): create a project with the slug `beckon`; add the GitHub repository as a *trusted build system* (SignPath explains the GitHub connector there); create two *artifact configurations* and one *signing policy*:
   - artifact configuration `programs`, for the program files:
     ```xml
     <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
       <zip-file>
         <pe-file path="beckon.exe"><authenticode-sign/></pe-file>
         <pe-file path="beckon-server.exe"><authenticode-sign/></pe-file>
       </zip-file>
     </artifact-configuration>
     ```
   - artifact configuration `installer`, for the installer built from them:
     ```xml
     <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
       <zip-file>
         <pe-file path="*-setup.exe"><authenticode-sign/></pe-file>
       </zip-file>
     </artifact-configuration>
     ```
   - signing policy `release-signing`. For the Foundation's certificate it needs a person's approval for each release; that is the SignPath email in step 4.
3. **In GitHub** (repository → Settings → Secrets and variables → Actions):

   | Kind | Name | Value |
   | :--- | :--- | :--- |
   | Secret | `SIGNPATH_API_TOKEN` | an API token of a SignPath user who may submit for this project |
   | Variable | `SIGNPATH_ORGANIZATION_ID` | the organization's id (it is in the address of SignPath's pages for the organization) |
   | Variable (optional) | `SIGNPATH_PROJECT_SLUG` | only if it is not `beckon` |
   | Variable (optional) | `SIGNPATH_SIGNING_POLICY_SLUG` | only if it is not `release-signing` |

4. **Tag a release.** The workflow submits the programs, waits for approval (an email from SignPath; up to an hour), builds the installer from the signed programs, submits that, and publishes. The release notes then leave out the Windows warning text.
5. **Tell people** how it is signed. SignPath Foundation requires a *code signing policy* on the project's download page (attribution, who the committers, reviewers and approvers are, and a privacy statement); this is the text for the README, to add *after* the application is approved:

   > **Code signing policy.** Free code signing for Windows builds is provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org). Every signed file is built by the [Release workflow](.github/workflows/release.yml) on GitHub-hosted runners from a tagged commit of this repository.
   >
   > - **Committers and reviewers:** [Om Singh](https://github.com/omsingh02) and any contributor whose pull request is merged (see the [pull requests](https://github.com/omsingh02/beckon/pulls)).
   > - **Approvers:** [Om Singh](https://github.com/omsingh02). Each release is approved by hand in SignPath before it is published.
   >
   > **Privacy policy.** This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. Beckon sends what you type and do only to the phone or PC you paired it with, over your own network, and has no accounts, analytics or ads.

Other ways to sign on Windows, if SignPath does not suit: Microsoft's **Azure Trusted Signing** (a small monthly fee; check which countries and kinds of publisher it is open to), or an **OV/EV certificate** from a certificate authority with a cloud signing service (since 2023 the key must live in hardware, so a file in a secret is not enough). Both would replace the two SignPath steps in `.github/workflows/release.yml` with their own sign step.

SmartScreen also weighs *reputation*: a newly signed program can still show a warning for a while until enough people have run it. That fades; it does not need anything more from you.

### macOS: Apple Developer ID and notarization

1. **Join the Apple Developer Program** (paid, yearly) at <https://developer.apple.com/programs/>.
2. **Make a certificate:** in *Certificates, Identifiers & Profiles*, create a **Developer ID Application** certificate (Xcode or Keychain Access make the signing request). Export it from Keychain Access as a `.p12` with a password.
3. **Make an API key for notarization:** App Store Connect → *Users and Access → Integrations → App Store Connect API*: create a key with the *Developer* role, download the `.p8` (once only), and note its **Key ID** and the **Issuer ID** at the top of the page.
4. **In GitHub** (Settings → Secrets and variables → Actions) add these secrets:

   | Secret | Value |
   | :--- | :--- |
   | `APPLE_CERTIFICATE_BASE64` | `base64 -i certificate.p12` (the whole output) |
   | `APPLE_CERTIFICATE_PASSWORD` | the password of the `.p12` |
   | `APPLE_SIGNING_IDENTITY` | the certificate's name, as `security find-identity -v -p codesigning` shows it: `Developer ID Application: Om Singh (ABCDE12345)` |
   | `APPLE_API_KEY_BASE64` | `base64 -i AuthKey_XXXXXXXXXX.p8` |
   | `APPLE_API_KEY_ID` | the key's id |
   | `APPLE_API_ISSUER_ID` | the issuer id |

5. **Tag a release.** `packaging/macos/sign-and-notarize.sh` signs the app with the hardened runtime, sends it to Apple, waits for *Accepted*, and staples the ticket; the disk image is signed, notarized and stapled too. The app then opens with no question, and the Accessibility permission survives updates. The release notes leave out the macOS warning text.

   The script can be tried on a Mac before a release: put the same names in the environment and run `packaging/macos/make-app.sh`, `sign-and-notarize.sh app`, `make-dmg.sh` by hand (see [`packaging/README.md`](../packaging/README.md)).

### Android

The APK is already signed with the release key kept in the repository's secrets (`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`). **Keep a safe copy of that keystore and its passwords outside GitHub:** an app signed with a different key cannot update the installed one, so losing it means everyone has to uninstall first. `scripts/release.sh` compares each release's signing key with the previous release's and warns if they differ.

Play Protect's prompt for apps from outside the Play Store goes away only by publishing there (a one-time fee and a review); it is not something signing the APK changes.

## Checking that signing worked

```powershell
# Windows
Get-AuthenticodeSignature .\beckon-windows-x86_64-setup.exe | Format-List Status, SignerCertificate
```
```bash
# macOS
spctl --assess --type open --context context:primary-signature -vv beckon-macos-universal.dmg
codesign --verify --deep --strict --verbose=2 /Applications/Beckon.app
xcrun stapler validate /Applications/Beckon.app
```

## What the workflow does without any of this

It builds everything, signs the APK, gives every file a build attestation and a checksum, and says in the release notes which warnings to expect. Signing is purely additive: no step fails because a secret is missing.

## Updates, and what signing would add

The apps update themselves (see *Updates* in the README), and what protects that is: the program fetches only from this repository's GitHub releases over HTTPS; it installs nothing from a `SHA256SUMS` that does not carry a signature by the release key (see [The release key](#the-release-key)); it installs nothing whose SHA-256 differs from that list (on Linux the check is repeated by the privileged step, on the copy that is installed); and Android refuses an APK that is not signed with the app's own key. So a release that is bad when it is *published* by someone who has the GitHub account but not the release key is refused by every copy that has the key. What is left is a bad release that the key holder signs. Code signing on Windows and macOS adds the system's own check of the publisher when the installer or the app runs, and the updater can be made to insist on it; that is not done yet, and the updater needs no change to benefit.
