//! The signature that vouches for a release's `SHA256SUMS`.
//!
//! A checksum list kept on GitHub next to the files it vouches for proves only that the two match, not that
//! Beckon's author published them: whoever can change one can change the other. So the author signs the list
//! with a key that is not on GitHub (see `docs/code-signing.md`), the program carries the matching public key,
//! and nothing is installed from a list that key did not sign.
//!
//! The signature is a [minisign](https://jedisct1.github.io/minisign/) one, in its plain (not pre-hashed) form,
//! `minisign -S -l`: Ed25519 over the bytes of `SHA256SUMS`. That is the form that `minisign -V`, OpenSSL 3 and
//! this module can all check, which is what lets the install script check it too. Only the key and the
//! signature are read, and only what is needed of each: the comments in the files are not trusted with anything.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ring::signature::{UnparsedPublicKey, ED25519};

/// The release key, as the minisign public key file that `minisign -G` writes. Add a second file here to
/// move to a new key without stranding the copies in the field (a copy accepts what either key signed).
const PINNED: &[&str] = &[include_str!("../release-key.pub")];

/// What is wrong with a signature, in words that fit "…so it was not trusted".
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SignatureError {
    #[error("the signature file is not a minisign signature")]
    Malformed,
    #[error("it is a pre-hashed signature, which Beckon does not accept")]
    Unsupported,
    #[error("it was made with a key that Beckon does not know")]
    UnknownKey,
    #[error("it does not match the checksums")]
    Invalid,
}

#[derive(Clone, PartialEq, Eq)]
struct Key {
    id: [u8; 8],
    public: [u8; 32],
}

/// The keys whose signature is accepted.
#[derive(Clone, PartialEq, Eq)]
pub struct Trust {
    keys: Vec<Key>,
}

impl std::fmt::Debug for Trust {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Trust({} keys)", self.keys.len())
    }
}

impl Trust {
    /// Beckon's release key(s), which the program carries. A pinned key that cannot be read is left out, which
    /// leaves nothing to trust (and so nothing installed), never anything extra; a test keeps that from shipping.
    pub fn release() -> Self {
        Self {
            keys: PINNED.iter().filter_map(|text| read_key(text)).collect(),
        }
    }

    /// Trusts no key at all, so that nothing is ever installed.
    pub fn none() -> Self {
        Self { keys: Vec::new() }
    }

    /// Trusts only this key: a minisign public key file's text, or just its second line. For a development
    /// build that is given a release of its own to try.
    pub fn only(key: &str) -> Option<Self> {
        Some(Self {
            keys: vec![read_key(key)?],
        })
    }

    /// Whether `signature` (the text of a `.minisig` file) is by one of these keys over exactly `signed`.
    pub fn verify(&self, signed: &[u8], signature: &str) -> Result<(), SignatureError> {
        let (key_id, bytes) = read_signature(signature)?;
        let mut known = false;
        for key in self.keys.iter().filter(|key| key.id == key_id) {
            known = true;
            if UnparsedPublicKey::new(&ED25519, &key.public)
                .verify(signed, &bytes)
                .is_ok()
            {
                return Ok(());
            }
        }
        Err(if known {
            SignatureError::Invalid
        } else {
            SignatureError::UnknownKey
        })
    }
}

/// The key in a minisign public key file: `Ed`, the key's id (8 bytes) and the key (32 bytes), in base64.
fn read_key(text: &str) -> Option<Key> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))?;
    let bytes = STANDARD.decode(line).ok()?;
    let bytes: [u8; 42] = bytes.try_into().ok()?;
    if &bytes[..2] != b"Ed" {
        return None;
    }
    Some(Key {
        id: bytes[2..10].try_into().ok()?,
        public: bytes[10..].try_into().ok()?,
    })
}

/// The key id and signature in a `.minisig` file: its second line is `Ed`, the id (8 bytes) and the signature
/// (64 bytes) in base64. The trusted comment and its signature that follow are not read: nothing here depends
/// on what they say.
fn read_signature(text: &str) -> Result<([u8; 8], [u8; 64]), SignatureError> {
    let mut lines = text.lines();
    if !lines
        .next()
        .is_some_and(|line| line.starts_with("untrusted comment:"))
    {
        return Err(SignatureError::Malformed);
    }
    let line = lines.next().ok_or(SignatureError::Malformed)?.trim();
    let bytes = STANDARD
        .decode(line)
        .map_err(|_| SignatureError::Malformed)?;
    let bytes: [u8; 74] = bytes.try_into().map_err(|_| SignatureError::Malformed)?;
    match &bytes[..2] {
        b"Ed" => {}
        b"ED" => return Err(SignatureError::Unsupported),
        _ => return Err(SignatureError::Malformed),
    }
    Ok((
        bytes[2..10].try_into().expect("8 bytes"),
        bytes[10..].try_into().expect("64 bytes"),
    ))
}

/// A signer for tests, so that they can sign whatever list they serve.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    pub struct Signer {
        pair: Ed25519KeyPair,
        id: [u8; 8],
    }

    impl Signer {
        /// A key made from `seed`, with an id that comes from it too.
        pub fn new(seed: u8) -> Self {
            let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
            Self {
                pair,
                id: [seed; 8],
            }
        }

        /// What `minisign -G` would have written as the key's file.
        pub fn public_file(&self) -> String {
            let mut bytes = b"Ed".to_vec();
            bytes.extend_from_slice(&self.id);
            bytes.extend_from_slice(self.pair.public_key().as_ref());
            format!(
                "untrusted comment: minisign public key\n{}\n",
                STANDARD.encode(bytes)
            )
        }

        pub fn trust(&self) -> Trust {
            Trust::only(&self.public_file()).unwrap()
        }

        /// What `minisign -S -l` would have written for `signed`.
        pub fn sign(&self, signed: &str) -> String {
            self.sign_as(signed, self.id)
        }

        /// The same, but claiming to be the key with this id.
        pub fn sign_as(&self, signed: &str, id: [u8; 8]) -> String {
            let signature = self.pair.sign(signed.as_bytes());
            let mut bytes = b"Ed".to_vec();
            bytes.extend_from_slice(&id);
            bytes.extend_from_slice(signature.as_ref());
            let comment = "trusted comment: test";
            let mut global = signature.as_ref().to_vec();
            global.extend_from_slice(&comment.as_bytes()["trusted comment: ".len()..]);
            format!(
                "untrusted comment: signature from minisign secret key\n{}\n{comment}\n{}\n",
                STANDARD.encode(bytes),
                STANDARD.encode(self.pair.sign(&global).as_ref()),
            )
        }

        pub fn id(&self) -> [u8; 8] {
            self.id
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Signer;
    use super::*;

    // Made by the real `minisign -G`, then `minisign -S -l` and `minisign -S`, over SUMS: so these tests do not
    // only agree with the helper above, which was written from the same reading of the format.
    const KEY: &str = "untrusted comment: minisign public key 6B1A067EFA67594F\n\
        RWRPWWf6fgYaa6g3M3tzflHebslBWKT7bAzgbUSbqvdrG4l8hn2BIdoU\n";
    const SUMS: &str =
        "0000000000000000000000000000000000000000000000000000000000000001  beckon-v9.9.9-linux-x86_64.deb\n";
    const SIGNED: &str = "untrusted comment: signature from minisign secret key\n\
        RWRPWWf6fgYaaxGg/4VQ6NpdDIwcGOo3J6HG/ojm37QxNnBA4wXi1TbOnbBr43Ltk+BvhN2B4AWszL17zOexBo0vhyUgIiYYhgM=\n\
        trusted comment: beckon v9.9.9\n\
        70/7OfVk8phXA2FldDWnisOC+2jL6hnZEz9KQ1nGZ26CQNNg18xU7VEisYKgTRBw25ivBIff022sOIwtJtdtCQ==\n";
    const PREHASHED: &str = "untrusted comment: signature from minisign secret key\n\
        RURPWWf6fgYaa2IJX2mgTKZj/NEgnWQE21vW4dY90weYZD2sytEpaxiLaDihIPx4PhQskwSptiRLoTvY6Tszc/C101kgNKlaJwA=\n\
        trusted comment: timestamp:1797353264\tfile:SUMS.txt\thashed\n\
        YsdnBHN1ypnpcFIv9V354oj9KX1ONymnvrBtoxPDkvHwgfgcp5Uid6Y54XJ4/UsNOPiuDl4X/qPBWsGk1K8bDQ==\n";
    /// A different key, made by the same tool.
    const OTHER_KEY: &str = "untrusted comment: minisign public key AA500842A8BDFE80\n\
        RWSA/r2oQghQqodwIiU2Q70VktjgqAq385WH+rmC5htRjGoTLG+ljJh/\n";

    fn trust() -> Trust {
        Trust::only(KEY).unwrap()
    }

    #[test]
    fn what_minisign_signed_is_accepted() {
        assert_eq!(trust().verify(SUMS.as_bytes(), SIGNED), Ok(()));
    }

    #[test]
    fn the_key_may_be_given_as_its_file_or_as_just_its_line() {
        let line = KEY.lines().nth(1).unwrap();
        assert_eq!(
            Trust::only(line).unwrap().verify(SUMS.as_bytes(), SIGNED),
            Ok(())
        );
    }

    #[test]
    fn windows_line_endings_in_the_signature_file_do_no_harm() {
        let crlf = SIGNED.replace('\n', "\r\n");
        assert_eq!(trust().verify(SUMS.as_bytes(), &crlf), Ok(()));
    }

    #[test]
    fn a_list_that_was_changed_by_one_byte_is_refused() {
        for changed in [
            SUMS.replace("001 ", "002 "),
            format!("{SUMS}\n"),
            SUMS.trim_end().to_owned(),
            String::new(),
        ] {
            assert_eq!(
                trust().verify(changed.as_bytes(), SIGNED),
                Err(SignatureError::Invalid),
                "{changed:?}"
            );
        }
    }

    #[test]
    fn a_signature_by_another_key_is_refused() {
        let other = Trust::only(OTHER_KEY).unwrap();
        assert_eq!(
            other.verify(SUMS.as_bytes(), SIGNED),
            Err(SignatureError::UnknownKey)
        );
    }

    #[test]
    fn a_signature_that_claims_to_be_the_trusted_key_but_is_not_is_refused() {
        // The id in the file is only a hint at which key to try: what counts is that the key checks it.
        let forger = Signer::new(7);
        let trusted = Signer::new(9);
        let forged = forger.sign_as(SUMS, trusted.id());
        assert_eq!(
            trusted.trust().verify(SUMS.as_bytes(), &forged),
            Err(SignatureError::Invalid)
        );
        // And with its own id it is simply not a key Beckon knows.
        assert_eq!(
            trusted.trust().verify(SUMS.as_bytes(), &forger.sign(SUMS)),
            Err(SignatureError::UnknownKey)
        );
    }

    #[test]
    fn either_of_two_keys_will_do() {
        let (old, new) = (Signer::new(1), Signer::new(2));
        let both = Trust {
            keys: [old.trust().keys, new.trust().keys].concat(),
        };
        assert_eq!(both.verify(SUMS.as_bytes(), &old.sign(SUMS)), Ok(()));
        assert_eq!(both.verify(SUMS.as_bytes(), &new.sign(SUMS)), Ok(()));
        assert_eq!(
            both.verify(SUMS.as_bytes(), &Signer::new(3).sign(SUMS)),
            Err(SignatureError::UnknownKey)
        );
    }

    #[test]
    fn a_pre_hashed_signature_is_not_accepted() {
        assert_eq!(
            trust().verify(SUMS.as_bytes(), PREHASHED),
            Err(SignatureError::Unsupported)
        );
    }

    #[test]
    fn what_is_not_a_signature_is_refused_without_a_panic() {
        let lines: Vec<&str> = SIGNED.lines().collect();
        let truncated = format!("{}\n{}\n", lines[0], &lines[1][..40]);
        for junk in [
            "",
            "\n\n",
            "hello",
            "untrusted comment: x\n",
            "untrusted comment: x\nnot base64 !!\n",
            "untrusted comment: x\nAAAA\n",
            "RWRPWWf6fgYaaxGg\n",
            truncated.as_str(),
        ] {
            assert_eq!(
                trust().verify(SUMS.as_bytes(), junk),
                Err(SignatureError::Malformed),
                "{junk:?}"
            );
        }
    }

    #[test]
    fn nothing_is_trusted_when_there_is_no_key() {
        let none = Trust::none();
        assert_eq!(
            none.verify(SUMS.as_bytes(), SIGNED),
            Err(SignatureError::UnknownKey)
        );
        assert_eq!(Trust::only("not a key"), None);
        assert_eq!(Trust::only(&KEY.replace("RWRP", "RURP")), None);
    }

    #[test]
    fn the_key_the_program_carries_is_one_it_can_read() {
        let trust = Trust::release();
        assert_eq!(
            trust.keys.len(),
            PINNED.len(),
            "every pinned key must parse"
        );
    }

    #[test]
    fn the_install_script_pins_the_same_key_as_the_program() {
        let script = include_str!("../../../website/install.sh");
        for text in PINNED {
            let line = text.lines().nth(1).unwrap().trim();
            assert!(
                script.contains(&format!("RELEASE_KEY=\"{line}\"")),
                "website/install.sh must carry the release key {line}: keep the two in step"
            );
        }
    }
}
