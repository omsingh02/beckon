//! Asking whether there is a newer release, and fetching its file for this computer, checked.

use crate::kind::Kind;
use crate::net::{Http, NetError};
use crate::release::{self, Asset, Release, Source};
use crate::signature::{SignatureError, Trust};
use crate::sums::{self, Sums};
use crate::version::Version;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// GitHub's list of releases is a few tens of kilobytes; this is only a stop for a runaway answer.
const LIST_LIMIT: u64 = 4 * 1024 * 1024;
const SUMS_LIMIT: u64 = 256 * 1024;
/// A signature file is about three hundred bytes.
const SIGNATURE_LIMIT: u64 = 4 * 1024;
/// The largest file that is ever fetched: the biggest download is under ten megabytes, and this is far above it
/// and far below a full disk.
const FILE_LIMIT: u64 = 400 * 1024 * 1024;

/// What went wrong, in words for the person.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Net(#[from] NetError),
    #[error("GitHub answered with something other than its list of releases.")]
    NotAList,
    #[error("The release has no checksum for {0}, so it was not trusted.")]
    NoChecksum(String),
    #[error("This release's checksums are not signed with Beckon's release key, so Beckon will not install it. You can still download it from the release page, if you trust it.")]
    NotSigned,
    #[error("The signature on this release's checksums is not Beckon's ({0}), so Beckon will not install it. You can still download it from the release page, if you trust it.")]
    BadSignature(SignatureError),
    #[error("{0} did not match its published checksum, so it was thrown away. Try again; if it happens again, download it from the release page.")]
    ChecksumMismatch(String),
    #[error("Beckon could not save the download: {0}")]
    Disk(String),
}

/// What is to be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing newer that this person should hear about.
    UpToDate,
    Available(Box<Available>),
}

/// A newer release, and how to get it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Available {
    pub release: Release,
    /// What Beckon installs it with, when this copy can update itself and the release has the file.
    pub install: Option<Install>,
    /// When it cannot, why not, in words for the person.
    pub by_hand: Option<String>,
}

/// The file to fetch, the list of checksums that vouches for it, and the signature that vouches for the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub asset: Asset,
    pub sums: Asset,
    pub signature: Asset,
}

/// What a release has for this computer.
enum Found {
    Install(Install),
    /// No file for this kind of computer, or no list to say so.
    NoFile,
    /// A file, but nothing that vouches for it: why not.
    Untrusted(Error),
}

/// Asks `source` for the releases and says whether one is newer than `current`, and whether this copy can install it.
/// What is installed has to be vouched for by a list that one of the `trust`ed keys signed.
pub fn check(
    http: &dyn Http,
    source: &Source,
    trust: &Trust,
    current: &Version,
    kind: &Kind,
) -> Result<Outcome, Error> {
    let text = http.get_text(&source.list_url, LIST_LIMIT)?;
    let releases = release::parse(&text, source).ok_or(Error::NotAList)?;
    let Some(release) = release::newest_for(&releases, current) else {
        return Ok(Outcome::UpToDate);
    };
    let (install, by_hand) = match kind {
        Kind::Unsupported(why) => (None, Some(why.clone())),
        kind => match install_for(http, source, trust, release, kind)? {
            Found::Install(install) => (Some(install), None),
            Found::NoFile => (
                None,
                Some("This release does not have a file for this computer yet.".to_owned()),
            ),
            // Still worth telling the person that there is a newer Beckon, and where to get it by hand.
            Found::Untrusted(why) => (None, Some(why.to_string())),
        },
    };
    Ok(Outcome::Available(Box::new(Available {
        release: release.clone(),
        install,
        by_hand,
    })))
}

/// The file that installs `release` on this kind of computer, if the release's own checksum list says it has
/// one and a key that is trusted signed that list: the list is what vouches for a file, and the signature is
/// what vouches for the list, so neither a file the list does not name nor a list nobody trusted is one to
/// install from.
fn install_for(
    http: &dyn Http,
    source: &Source,
    trust: &Trust,
    release: &Release,
    kind: &Kind,
) -> Result<Found, Error> {
    let Some(asset) = kind
        .asset_name(&release.version.to_string())
        .and_then(|name| release.asset(&name, source))
    else {
        return Ok(Found::NoFile);
    };
    let sums = release.sums(source);
    let listed = match http.get_text(&sums.url, SUMS_LIMIT) {
        Ok(text) => text,
        // A release whose files are not up yet, or that has no checksums: nothing to install from.
        Err(NetError::Status(404)) => return Ok(Found::NoFile),
        Err(error) => return Err(error.into()),
    };
    if Sums::parse(&listed).get(&asset.name).is_none() {
        return Ok(Found::NoFile);
    }
    let signature = release.signature(source);
    match verified(http, trust, &listed, &signature) {
        Ok(()) => Ok(Found::Install(Install {
            asset,
            sums,
            signature,
        })),
        Err(why @ (Error::NotSigned | Error::BadSignature(_))) => Ok(Found::Untrusted(why)),
        Err(error) => Err(error),
    }
}

/// Whether `signature`, as it is published, is a trusted key's signature of exactly `listed`.
fn verified(http: &dyn Http, trust: &Trust, listed: &str, signature: &Asset) -> Result<(), Error> {
    let text = match http.get_text(&signature.url, SIGNATURE_LIMIT) {
        Ok(text) => text,
        Err(NetError::Status(404)) => return Err(Error::NotSigned),
        Err(error) => return Err(error.into()),
    };
    trust
        .verify(listed.as_bytes(), &text)
        .map_err(Error::BadSignature)
}

/// A file that has been downloaded and matches its published checksum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    pub path: PathBuf,
    /// Its SHA-256 as 64 hex digits, for whatever installs it to check again at the last moment.
    pub sha256: String,
}

/// Downloads `install.asset` into `dir` and checks it against the release's `SHA256SUMS`, which is itself checked
/// against its signature first. A file that does not match is deleted and is not returned. `dir` must exist, and
/// should be the person's alone.
pub fn download(
    http: &dyn Http,
    trust: &Trust,
    install: &Install,
    dir: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Downloaded, Error> {
    // The list is fetched again here, not carried over from the look: what is used is what is checked now.
    let listed = http.get_text(&install.sums.url, SUMS_LIMIT)?;
    verified(http, trust, &listed, &install.signature)?;
    let expected = Sums::parse(&listed)
        .get(&install.asset.name)
        .ok_or_else(|| Error::NoChecksum(install.asset.name.clone()))?;

    let path = dir.join(&install.asset.name);
    let disk = |error: std::io::Error| Error::Disk(error.to_string());
    let mut file = create_private(&path).map_err(disk)?;
    let limit = if install.asset.size > 0 {
        install.asset.size.min(FILE_LIMIT)
    } else {
        FILE_LIMIT
    };
    let fetched = http
        .download(&install.asset.url, limit, &mut file, progress)
        .map_err(Error::from);
    let flushed = file.flush().and_then(|()| file.sync_all()).map_err(disk);
    drop(file);
    if let Err(error) = fetched.and(flushed) {
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }

    let actual = File::open(&path)
        .and_then(sums::hash_reader)
        .map_err(disk)?;
    if actual != expected {
        let _ = std::fs::remove_file(&path);
        return Err(Error::ChecksumMismatch(install.asset.name.clone()));
    }
    Ok(Downloaded {
        path,
        sha256: sums::to_hex(&actual),
    })
}

/// A new file that only its owner can read or change.
fn create_private(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::PackageFormat;
    use crate::net::fake::FakeHttp;
    use crate::signature::testing::Signer;

    const LIST: &str = "https://feed.example/releases.atom";
    const BASE: &str = "https://github.com/omsingh02/beckon/releases/download";

    /// GitHub's addresses for files, with the feed somewhere the fake network has it.
    fn source() -> Source {
        Source {
            list_url: LIST.into(),
            ..Source::github()
        }
    }

    fn v(text: &str) -> Version {
        text.parse().unwrap()
    }

    /// Beckon's release key, as far as these tests are concerned.
    fn signer() -> Signer {
        Signer::new(1)
    }

    fn trust() -> Trust {
        signer().trust()
    }

    fn without(http: FakeHttp, url: &str) -> FakeHttp {
        http.files.lock().unwrap().remove(url);
        http
    }

    /// A network with a feed of these tags, and the signed checksum list of `tag` naming these files.
    fn network(tags: &[&str], tag: &str, files: Option<&[&str]>) -> FakeHttp {
        let http = FakeHttp::default().with(LIST, release::feed_of(tags));
        match files {
            Some(files) => {
                let sums: String = files
                    .iter()
                    .map(|name| format!("{}  {name}\n", "0".repeat(64)))
                    .collect();
                http.with(
                    &format!("{BASE}/{tag}/SHA256SUMS.minisig"),
                    signer().sign(&sums),
                )
                .with(&format!("{BASE}/{tag}/SHA256SUMS"), sums)
            }
            None => http, // no SHA256SUMS: it answers 404
        }
    }

    fn deb() -> Kind {
        Kind::LinuxPackage(PackageFormat::Deb)
    }

    #[test]
    fn a_newer_release_comes_with_the_file_that_installs_it_on_this_kind_of_computer() {
        let http = network(
            &["v2.0.0-alpha.4", "v2.0.0-alpha.3"],
            "v2.0.0-alpha.4",
            Some(&[
                "beckon-v2.0.0-alpha.4-linux-x86_64.deb",
                "beckon-v2.0.0-alpha.4-linux-x86_64.rpm",
            ]),
        );
        let Outcome::Available(found) =
            check(&http, &source(), &trust(), &v("2.0.0-alpha.3"), &deb()).unwrap()
        else {
            panic!("there is an update");
        };
        assert_eq!(found.release.tag, "v2.0.0-alpha.4");
        let install = found.install.unwrap();
        assert_eq!(
            install.asset.url,
            format!("{BASE}/v2.0.0-alpha.4/beckon-v2.0.0-alpha.4-linux-x86_64.deb")
        );
        assert_eq!(
            install.sums.url,
            format!("{BASE}/v2.0.0-alpha.4/SHA256SUMS")
        );
        assert_eq!(
            install.signature.url,
            format!("{BASE}/v2.0.0-alpha.4/SHA256SUMS.minisig")
        );
        assert_eq!(found.by_hand, None);
    }

    #[test]
    fn nothing_newer_means_up_to_date_and_nothing_else_is_fetched() {
        let http = network(&["v2.0.0-alpha.3"], "v2.0.0-alpha.3", None);
        assert_eq!(
            check(&http, &source(), &trust(), &v("2.0.0-alpha.3"), &deb()).unwrap(),
            Outcome::UpToDate
        );
        assert_eq!(
            check(&http, &source(), &trust(), &v("2.0.0"), &deb()).unwrap(),
            Outcome::UpToDate
        );
        assert!(http.asked.lock().unwrap().iter().all(|url| url == LIST));
    }

    #[test]
    fn a_copy_that_cannot_update_itself_is_still_told_and_pointed_to_the_page() {
        let http = network(&["v2.0.0-alpha.4"], "v2.0.0-alpha.4", None);
        let kind = Kind::Unsupported("Homebrew installed Beckon.".into());
        let Outcome::Available(found) =
            check(&http, &source(), &trust(), &v("2.0.0-alpha.3"), &kind).unwrap()
        else {
            panic!();
        };
        assert_eq!(found.install, None);
        assert_eq!(found.by_hand.as_deref(), Some("Homebrew installed Beckon."));
        assert!(found.release.page.ends_with("/releases/tag/v2.0.0-alpha.4"));
        assert_eq!(
            http.asked.lock().unwrap().len(),
            1,
            "only the feed was fetched"
        );
    }

    #[test]
    fn a_release_whose_checksums_do_not_name_the_file_or_are_missing_is_not_installed_from() {
        let no_file = network(
            &["v2.0.0-alpha.4"],
            "v2.0.0-alpha.4",
            Some(&["beckon-v2.0.0-alpha.4-linux-x86_64.rpm"]),
        );
        let no_sums = network(&["v2.0.0-alpha.4"], "v2.0.0-alpha.4", None);
        for http in [no_file, no_sums] {
            let Outcome::Available(found) =
                check(&http, &source(), &trust(), &v("2.0.0-alpha.3"), &deb()).unwrap()
            else {
                panic!();
            };
            assert_eq!(found.install, None);
            assert!(found
                .by_hand
                .unwrap()
                .contains("does not have a file for this computer"));
        }
    }

    const NEW: &str = "v2.0.0-alpha.4";
    const DEB: &str = "beckon-v2.0.0-alpha.4-linux-x86_64.deb";

    fn sums_url() -> String {
        format!("{BASE}/{NEW}/SHA256SUMS")
    }

    fn signature_url() -> String {
        format!("{BASE}/{NEW}/SHA256SUMS.minisig")
    }

    /// What `check` says about a release that has a file for this computer but whose signature is as given.
    fn by_hand_when(http: FakeHttp) -> String {
        let Outcome::Available(found) =
            check(&http, &source(), &trust(), &v("2.0.0-alpha.3"), &deb()).unwrap()
        else {
            panic!("there is an update");
        };
        assert_eq!(found.install, None, "nothing is installed from it");
        assert!(found
            .release
            .page
            .ends_with(&format!("/releases/tag/{NEW}")));
        found.by_hand.expect("the person is told why")
    }

    #[test]
    fn a_release_that_is_not_signed_is_announced_but_not_installed() {
        let http = without(network(&[NEW], NEW, Some(&[DEB])), &signature_url());
        let told = by_hand_when(http);
        assert!(told.contains("not signed"), "{told}");
        assert!(told.contains("release page"), "{told}");
    }

    #[test]
    fn a_release_signed_by_somebody_else_is_announced_but_not_installed() {
        let http = network(&[NEW], NEW, Some(&[DEB]));
        let listed = format!("{}  {DEB}\n", "0".repeat(64));
        let http = http.with(&signature_url(), Signer::new(2).sign(&listed));
        let told = by_hand_when(http);
        assert!(told.contains("not Beckon's"), "{told}");
        assert!(told.contains("a key that Beckon does not know"), "{told}");
    }

    #[test]
    fn a_checksum_list_that_was_changed_after_it_was_signed_is_announced_but_not_installed() {
        // What somebody with the release page but not the key can do: swap in checksums of their own files.
        let http = network(&[NEW], NEW, Some(&[DEB]));
        let forged = format!("{}  {DEB}\n", "1".repeat(64));
        let http = http.with(&sums_url(), forged);
        let told = by_hand_when(http);
        assert!(told.contains("does not match the checksums"), "{told}");
    }

    #[test]
    fn a_list_nobody_needs_is_not_asked_to_be_signed() {
        // A release without a file for this computer says so, whether or not it is signed.
        let http = without(
            network(
                &[NEW],
                NEW,
                Some(&["beckon-v2.0.0-alpha.4-linux-x86_64.rpm"]),
            ),
            &signature_url(),
        );
        assert!(by_hand_when(http).contains("does not have a file for this computer"));
    }

    #[test]
    fn a_signature_that_could_not_be_fetched_is_a_failure_not_a_refusal() {
        let http =
            network(&[NEW], NEW, Some(&[DEB])).failing(&signature_url(), NetError::Unreachable);
        assert_eq!(
            check(&http, &source(), &trust(), &v("2.0.0-alpha.3"), &deb()).unwrap_err(),
            Error::Net(NetError::Unreachable)
        );
    }

    #[test]
    fn what_goes_wrong_on_the_way_is_told() {
        let offline = FakeHttp::default().failing(LIST, NetError::Unreachable);
        assert_eq!(
            check(&offline, &source(), &trust(), &v("2.0.0"), &deb()).unwrap_err(),
            Error::Net(NetError::Unreachable)
        );
        let html = FakeHttp::default().with(LIST, "<html>Service Unavailable</html>");
        assert_eq!(
            check(&html, &source(), &trust(), &v("2.0.0"), &deb()).unwrap_err(),
            Error::NotAList
        );
        // The checksum list failing for a reason other than being absent is a failure, not "no file".
        let limited = network(&["v2.0.0-alpha.4"], "v2.0.0-alpha.4", None).failing(
            &format!("{BASE}/v2.0.0-alpha.4/SHA256SUMS"),
            NetError::Unreachable,
        );
        assert_eq!(
            check(&limited, &source(), &trust(), &v("2.0.0-alpha.3"), &deb()).unwrap_err(),
            Error::Net(NetError::Unreachable)
        );
    }

    // ── Downloading ──────────────────────────────────────────────────

    const BODY: &[u8] = b"pretend this is a package";

    fn install(sums_url: &str, file_url: &str) -> Install {
        Install {
            signature: Asset {
                name: "SHA256SUMS.minisig".into(),
                size: 300,
                url: format!("{sums_url}.minisig"),
            },
            asset: Asset {
                name: "beckon.deb".into(),
                size: BODY.len() as u64,
                url: file_url.into(),
            },
            sums: Asset {
                name: "SHA256SUMS".into(),
                size: 100,
                url: sums_url.into(),
            },
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("beckon-fetch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A network where `https://s` is the checksum list for BODY, signed, and `https://f` is the file.
    fn served(file: &[u8]) -> FakeHttp {
        let sums = sums_for(BODY);
        FakeHttp::default()
            .with("https://s.minisig", signer().sign(&sums))
            .with("https://s", sums)
            .with("https://f", file)
    }

    fn sums_for(body: &[u8]) -> String {
        format!(
            "{}  beckon.deb\n",
            sums::to_hex(&sums::hash_reader(body).unwrap())
        )
    }

    #[test]
    fn a_file_that_matches_its_checksum_is_kept() {
        let dir = temp("good");
        let http = served(BODY);
        let mut seen = 0;
        let got = download(
            &http,
            &trust(),
            &install("https://s", "https://f"),
            &dir,
            &mut |done, _| seen += done,
        )
        .unwrap();
        let path = got.path.clone();
        assert_eq!(got.sha256, sums::to_hex(&sums::hash_reader(BODY).unwrap()));
        assert_eq!(seen, BODY.len() as u64, "the pieces add up to the file");
        assert_eq!(std::fs::read(&path).unwrap(), BODY);
        assert_eq!(path, dir.join("beckon.deb"));
        assert!(seen > 0, "progress was reported");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_does_not_match_is_deleted_and_never_handed_over() {
        let dir = temp("bad");
        let run = |file: &[u8]| {
            let http = served(file);
            download(
                &http,
                &trust(),
                &install("https://s", "https://f"),
                &dir,
                &mut |_, _| {},
            )
        };

        // The same length, different bytes.
        assert_eq!(
            run(b"PRETEND THIS IS A PACKAGE").unwrap_err(),
            Error::ChecksumMismatch("beckon.deb".into())
        );
        assert!(!dir.join("beckon.deb").exists());

        // Bigger than the release says it is: it cannot be the file, and is refused before it is all fetched.
        assert_eq!(
            run(b"pretend this is a package with more").unwrap_err(),
            Error::Net(NetError::TooLarge)
        );
        assert!(!dir.join("beckon.deb").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_checksum_for_the_file_nothing_is_even_downloaded() {
        let dir = temp("nosum");
        let sums = "0000000000000000000000000000000000000000000000000000000000000000  other.deb\n";
        let http = FakeHttp::default()
            .with("https://s.minisig", signer().sign(sums))
            .with("https://s", sums)
            .with("https://f", BODY);
        let error = download(
            &http,
            &trust(),
            &install("https://s", "https://f"),
            &dir,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(error, Error::NoChecksum("beckon.deb".into()));
        assert!(
            !http.asked.lock().unwrap().contains(&"https://f".to_owned()),
            "the file was never asked for"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_download_leaves_nothing_behind() {
        let dir = temp("fail");
        let http = served(BODY).failing("https://f", NetError::Unreachable);
        let error = download(
            &http,
            &trust(),
            &install("https://s", "https://f"),
            &dir,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(error, Error::Net(NetError::Unreachable));
        assert!(!dir.join("beckon.deb").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── What is downloaded is only what a signed list vouches for ────

    #[test]
    fn a_list_that_is_not_signed_or_not_by_the_key_means_the_file_is_never_even_asked_for() {
        let dir = temp("unsigned");
        let sums = sums_for(BODY);
        let cases = [
            (
                "no signature",
                without(served(BODY), "https://s.minisig"),
                Error::NotSigned,
            ),
            (
                "another key",
                served(BODY).with("https://s.minisig", Signer::new(2).sign(&sums)),
                Error::BadSignature(SignatureError::UnknownKey),
            ),
            (
                "a signature of another list",
                served(BODY).with("https://s.minisig", signer().sign("something else\n")),
                Error::BadSignature(SignatureError::Invalid),
            ),
            (
                "a signature file that is not one",
                served(BODY).with("https://s.minisig", "<html>404</html>"),
                Error::BadSignature(SignatureError::Malformed),
            ),
        ];
        for (what, http, wanted) in cases {
            let error = download(
                &http,
                &trust(),
                &install("https://s", "https://f"),
                &dir,
                &mut |_, _| {},
            )
            .unwrap_err();
            assert_eq!(error, wanted, "{what}");
            assert!(
                !http.asked.lock().unwrap().contains(&"https://f".to_owned()),
                "{what}: the file was never asked for"
            );
            assert!(!dir.join("beckon.deb").exists(), "{what}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_list_swapped_for_a_forged_one_between_the_look_and_the_download_is_caught() {
        // The look found a signed list; by the time of the download the page serves one with the checksum of
        // a different file. The list is checked again, now, against its signature: it no longer matches.
        let dir = temp("swapped");
        let evil = b"not the package that was signed for";
        let forged = format!(
            "{}  beckon.deb\n",
            sums::to_hex(&sums::hash_reader(&evil[..]).unwrap())
        );
        let http = served(evil).with("https://s", forged);
        let error = download(
            &http,
            &trust(),
            &install("https://s", "https://f"),
            &dir,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(error, Error::BadSignature(SignatureError::Invalid));
        assert!(!dir.join("beckon.deb").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_signature_that_cannot_be_fetched_is_a_failure_to_try_again() {
        let dir = temp("sigfail");
        let http = served(BODY).failing("https://s.minisig", NetError::Unreachable);
        let error = download(
            &http,
            &trust(),
            &install("https://s", "https://f"),
            &dir,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(error, Error::Net(NetError::Unreachable));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
