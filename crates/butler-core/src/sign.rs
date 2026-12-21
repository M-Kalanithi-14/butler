//! ed25519 keys and signatures (SPEC §12.5, M10).
use super::*;
use crate::config::user_config_path;
use ed25519_compact::{KeyPair, PublicKey, Seed, Signature as Sig};

/// Private key file: next to the user config, so `BUTLER_USER_CONFIG` moves both.
fn key_file() -> Result<PathBuf> {
    let c = user_config_path().ok_or_else(|| {
        Error::User("cannot find the user config folder; set BUTLER_USER_CONFIG".into())
    })?;
    Ok(c.parent()
        .unwrap_or(Path::new("."))
        .join("butler-signing.key"))
}

pub(crate) fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() & 1 == 1 || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// What is signed: a fixed prefix and the hex object id of the object without its signature.
fn message(id: &ObjectId) -> Vec<u8> {
    format!("butler-sig-v1\0{}", id.to_hex()).into_bytes()
}

/// Id a commit has with no signature.
pub(crate) fn unsigned_commit_id(c: &Commit) -> Result<ObjectId> {
    let mut u = c.clone();
    u.sig = None;
    Ok(ObjectId::of(TAG_COMMIT, &encode(&u)?))
}

pub(crate) fn unsigned_review_id(r: &Review) -> Result<ObjectId> {
    let mut u = r.clone();
    u.sig = None;
    Ok(ObjectId::of(TAG_REVIEW, &encode(&u)?))
}

/// Short name of a key, for people to compare.
pub fn fingerprint(key_hex: &str) -> String {
    key_hex.chars().take(16).collect()
}

/// True when `sig` is a good signature of `id` by the key it carries.
pub(crate) fn check(sig: &Signature, id: &ObjectId) -> bool {
    let (Some(k), Some(s)) = (from_hex(&sig.key), from_hex(&sig.sig)) else {
        return false;
    };
    let (Ok(k), Ok(s)) = (PublicKey::from_slice(&k), Sig::from_slice(&s)) else {
        return false;
    };
    k.verify(message(id), &s).is_ok()
}

impl Repo {
    /// Make the signing key. Returns the public key (hex). Refuses to replace an existing key.
    pub fn keys_generate() -> Result<String> {
        let path = key_file()?;
        let seed = Seed::default();
        if let Some(d) = path.parent() {
            fs::create_dir_all(d).map_err(|e| Error::io(d, e))?;
        }
        let mut o = fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Error::User(format!(
                    "a signing key already exists at {}; delete it first if you want a new one (old signatures stay valid)",
                    path.display()
                ))
            } else {
                Error::io(&path, e)
            }
        })?;
        std::io::Write::write_all(&mut f, to_hex(seed.as_ref()).as_bytes())
            .map_err(|e| Error::io(&path, e))?;
        // shortcut: on Windows the file keeps the permissions of the user config folder, which is per user
        Ok(to_hex(KeyPair::from_seed(seed).pk.as_ref()))
    }

    fn load_key() -> Result<Option<KeyPair>> {
        let path = key_file()?;
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error::io(&path, e)),
        };
        let seed = from_hex(text.trim())
            .and_then(|b| <[u8; 32]>::try_from(b).ok())
            .ok_or_else(|| {
                Error::User(format!(
                    "{} is damaged; restore it from a backup, or delete it and run `butler keys generate`",
                    path.display()
                ))
            })?;
        Ok(Some(KeyPair::from_seed(Seed::new(seed))))
    }

    /// Public key (hex) of this user's signing key.
    pub fn public_key() -> Result<String> {
        let k = Self::load_key()?.ok_or_else(no_key)?;
        Ok(to_hex(k.pk.as_ref()))
    }

    /// Sign `id`; `None` when the user has no key.
    pub(crate) fn sign_id(id: &ObjectId) -> Result<Option<Signature>> {
        Ok(Self::load_key()?.map(|k| Signature {
            alg: "ed25519".into(),
            key: to_hex(k.pk.as_ref()),
            sig: to_hex(k.sk.sign(message(id), None).as_ref()),
        }))
    }

    pub(crate) fn require_sig(id: &ObjectId) -> Result<Signature> {
        Self::sign_id(id)?.ok_or_else(no_key)
    }
}

fn no_key() -> Error {
    Error::User("no signing key; make one with `butler keys generate`".into())
}

#[derive(Debug, Serialize)]
pub struct VerifyResult {
    pub commit: String,
    /// "valid", "invalid" or "unsigned"
    pub commit_signature: &'static str,
    pub signer: Option<String>,
    pub reviews: Vec<review::ReviewInfo>,
    pub ok: bool,
}

impl Repo {
    /// Check the signature of a commit and of every review of it. A bad signature is an integrity error.
    pub fn verify(&self, rev: &str) -> Result<VerifyResult> {
        let id = self.peel(self.resolve(rev)?)?;
        let c = self.commit_obj(&id)?;
        let (state, signer) = match &c.sig {
            None => ("unsigned", None),
            Some(s) => (
                if check(s, &unsigned_commit_id(&c)?) {
                    "valid"
                } else {
                    "invalid"
                },
                Some(fingerprint(&s.key)),
            ),
        };
        let reviews: Vec<review::ReviewInfo> = self
            .reviews_of(Some(&id))?
            .iter()
            .map(|(rid, r)| self.review_info(rid, r))
            .collect();
        let ok = state != "invalid" && reviews.iter().all(|r| r.valid);
        Ok(VerifyResult {
            commit: id.to_hex(),
            commit_signature: state,
            signer,
            reviews,
            ok,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_binds_to_one_id() {
        let k = KeyPair::from_seed(Seed::new([7u8; 32]));
        let id = ObjectId::of("commit", b"a");
        let sig = Signature {
            alg: "ed25519".into(),
            key: to_hex(k.pk.as_ref()),
            sig: to_hex(k.sk.sign(message(&id), None).as_ref()),
        };
        assert!(check(&sig, &id));
        assert!(!check(&sig, &ObjectId::of("commit", b"b")));
        let mut bad = sig.clone();
        bad.sig
            .replace_range(0..2, if &bad.sig[0..2] == "00" { "01" } else { "00" });
        assert!(!check(&bad, &id));
        assert!(!check(
            &Signature {
                key: "zz".into(),
                ..sig
            },
            &id
        ));
    }
}
