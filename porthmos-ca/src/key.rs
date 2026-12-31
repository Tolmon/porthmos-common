use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use ssh_key::{Algorithm, LineEnding, PrivateKey, PublicKey, certificate, getrandom::SysRng, rand_core::UnwrapErr};
use zeroize::Zeroizing;

use crate::{CaError, ROLE_PREFIX, Request, USER_PREFIX};

/// Validity starts this long before signing, so a server with a slightly slow clock accepts it.
const BACKDATE: Duration = Duration::from_secs(5 * 60);
/// An Ed25519 key file is a few hundred bytes.
const MAX_KEY_FILE: u64 = 16 * 1024;

/// A signed certificate.
#[derive(Debug, Clone)]
pub struct Issued {
    /// The certificate line, to save next to the private key as `<key>-cert.pub`.
    pub certificate: String,
    /// Unique per CA key; what a revocation list names.
    pub serial: u64,
    /// When servers stop accepting it, so a client can renew instead of trying it.
    pub expires: SystemTime,
}

/// An unlocked CA key. The private half is wiped from memory on drop. No `Debug` on purpose.
pub struct CaKey {
    key: PrivateKey,
    path: PathBuf,
}

impl CaKey {
    /// Makes a new Ed25519 CA key at `path`, encrypted with `passphrase`, and its serial
    /// counter at `<path>.serial`. Never replaces either file. The caller wipes `passphrase`.
    pub fn create(path: &Path, passphrase: &str) -> Result<Self, CaError> {
        if passphrase.is_empty() {
            return Err(CaError::EmptyPassphrase);
        }
        // Absolute, so a later change of working directory cannot move the key or its counter.
        let path = std::path::absolute(path)?;
        // Panics if the system has no randomness: there is nothing safe to do instead.
        let mut rng = UnwrapErr(SysRng);
        let mut key = PrivateKey::random(&mut rng, Algorithm::Ed25519)?;
        key.set_comment("porthmos-ca");
        let text = key.encrypt(&mut rng, passphrase)?.to_openssh(LineEnding::LF)?;
        write_new(&path, text.as_bytes())?;
        let serial = serial_path(&path);
        if let Err(error) = write_new(&serial, b"0\n") {
            // Ours: `write_new` above made it.
            let _ = fs::remove_file(&path);
            return Err(error.into());
        }
        if let Err(error) = sync_parent(&path) {
            let _ = fs::remove_file(&serial);
            let _ = fs::remove_file(&path);
            return Err(error.into());
        }
        Ok(Self { key, path })
    }

    /// Unlocks the key at `path`. Refuses an unencrypted or non-Ed25519 key, and on Unix a
    /// file that group or others can access. The caller wipes `passphrase`.
    pub fn open(path: &Path, passphrase: &str) -> Result<Self, CaError> {
        let path = std::path::absolute(path)?;
        let file = File::open(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if file.metadata()?.permissions().mode() & 0o077 != 0 {
                return Err(CaError::KeyPermissions);
            }
        }
        let mut text = Zeroizing::new(Vec::new());
        file.take(MAX_KEY_FILE).read_to_end(&mut text)?;
        let locked = PrivateKey::from_openssh(&*text)?;
        if !locked.is_encrypted() || locked.algorithm() != Algorithm::Ed25519 {
            return Err(CaError::UnsafeKey);
        }
        Ok(Self { key: locked.decrypt(passphrase)?, path })
    }

    /// The line a server puts in its `TrustedUserCAKeys` file.
    pub fn public_key(&self) -> Result<String, CaError> {
        Ok(self.key.public_key().to_openssh()?)
    }

    /// Signs a user certificate. Nothing is signed, and no serial used, if the request breaks
    /// a rule.
    pub fn sign(&self, request: &Request<'_>) -> Result<Issued, CaError> {
        request.check()?;
        let subject = PublicKey::from_openssh(request.public_key)?;
        if subject.algorithm() != Algorithm::Ed25519 || subject.key_data() == self.key.public_key().key_data() {
            return Err(CaError::SubjectKey);
        }

        // A clock before 1970 is refused, not wrapped.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| CaError::Lifetime)?.as_secs();
        let expires = now + request.lifetime.as_secs();
        let serial = self.next_serial()?;

        let mut builder = certificate::Builder::new_with_random_nonce(
            &mut UnwrapErr(SysRng),
            &subject,
            now.saturating_sub(BACKDATE.as_secs()),
            expires,
        )?;
        builder.serial(serial)?;
        builder.cert_type(certificate::CertType::User)?;
        builder.key_id(format!("user:{}/{}", request.user, request.device))?;
        for role in request.roles {
            builder.valid_principal(format!("{ROLE_PREFIX}{role}"))?;
        }
        builder.valid_principal(format!("{USER_PREFIX}{}", request.user))?;
        let allowed = request.extensions;
        for (wanted, name) in [
            (allowed.pty, "permit-pty"),
            (allowed.port_forwarding, "permit-port-forwarding"),
            (allowed.agent_forwarding, "permit-agent-forwarding"),
        ] {
            if wanted {
                builder.extension(name, "")?;
            }
        }

        Ok(Issued {
            certificate: builder.sign(&self.key)?.to_openssh()?,
            serial,
            expires: UNIX_EPOCH + Duration::from_secs(expires),
        })
    }

    /// Takes the next serial and stores it before it is used, so a crash skips one, never repeats.
    fn next_serial(&self) -> Result<u64, CaError> {
        // Held until return: two signers must not read the same number.
        let lock = File::open(&self.path)?;
        lock.lock()?;
        let path = serial_path(&self.path);
        let last: u64 =
            fs::read_to_string(&path).map_err(|_| CaError::Serial)?.trim().parse().map_err(|_| CaError::Serial)?;
        let next = last.checked_add(1).ok_or(CaError::Serial)?;
        let temporary = suffixed(&path, ".new");
        // Left over from a crash; the lock means nobody else is writing it.
        let _ = fs::remove_file(&temporary);
        write_new(&temporary, format!("{next}\n").as_bytes())?;
        fs::rename(&temporary, &path)?;
        sync_parent(&path)?;
        Ok(next)
    }
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn serial_path(key: &Path) -> PathBuf {
    suffixed(key, ".serial")
}

/// Syncs the directory holding `path`, so a new or renamed file survives a power cut. `path` is
/// absolute, so its parent is never empty. Windows cannot open a directory this way.
fn sync_parent(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        File::open(parent)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Creates a file only its owner can read, refusing to replace one, and syncs it.
fn write_new(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    let written = file.write_all(contents).and_then(|()| file.sync_all());
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}
