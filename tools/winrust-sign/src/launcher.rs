//! Isolated publisher commands. The fixed-length DPAPI-unwrapped seed is passed in a private
//! anonymous pipe by the PowerShell front end, never in command-line arguments or an environment.
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use std::{fs, io::{self, Read}, path::Path};

const MAX_MANIFEST: usize = 256;

fn manifest_ok(bytes: &[u8]) -> bool {
    let Ok(s) = std::str::from_utf8(bytes) else { return false };
    let mut lines = s.split('\n');
    if lines.next() != Some("winrust-manifest 1") { return false }
    let tag = lines.next().and_then(|v| v.strip_prefix("version v")).unwrap_or("");
    let parts: Vec<_> = tag.split('.').collect();
    if parts.len() != 3 || !parts.iter().all(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()) &&
        (v.len() == 1 || !v.starts_with('0')) && v.parse::<u64>().is_ok()) {
        return false
    }
    let Some(hash) = lines.next().and_then(|l| l.strip_suffix(" ElevenRust.exe")) else { return false };
    hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        && lines.next() == Some("") && lines.next().is_none()
}

fn decode<const N: usize>(s: &str) -> Result<[u8; N], String> {
    if s.len() != 2*N || !s.bytes().all(|c| c.is_ascii_hexdigit()) { return Err("bad hex length or characters".into()) }
    let mut out = [0; N];
    for (chunk, byte) in s.as_bytes().chunks_exact(2).zip(out.iter_mut()) {
        let h = std::str::from_utf8(chunk).map_err(|_| "bad hex")?;
        *byte = u8::from_str_radix(h, 16).map_err(|_| "bad hex")?;
    }
    Ok(out)
}

fn limited<R: Read>(r: R, max: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    r.take(max as u64 + 1).read_to_end(&mut bytes).map_err(|_| "could not read input")?;
    if bytes.len() > max { return Err("oversized input".into()) }
    Ok(bytes)
}

fn pipe<R: Read>(mut input: R, public_only: bool) -> Result<String, String> {
    let mut seed = [0u8; 32];
    input.read_exact(&mut seed).map_err(|_| "invalid protected signing key")?;
    let key = SigningKey::from_bytes(&seed);
    seed.fill(0);
    let data = limited(input, if public_only { 0 } else { MAX_MANIFEST })?;
    if public_only { return Ok(super::hex(key.verifying_key().as_bytes())) }
    if !manifest_ok(&data) { return Err("refusing noncanonical ElevenRust manifest".into()) }
    Ok(super::hex(&key.sign(&data).to_bytes()))
}

fn check(public: &str, data: &[u8], sig: &str) -> Result<(), String> {
    if !manifest_ok(data) { return Err("not a canonical ElevenRust launcher manifest".into()) }
    let key = VerifyingKey::from_bytes(&decode(public)?).map_err(|_| "bad public key")?;
    let sig = Signature::from_bytes(&decode(sig.trim_end_matches(['\r','\n']))?);
    key.verify_strict(data, &sig).map_err(|_| "signature does not match pinned key and manifest".into())
}

pub(super) fn secret_input(public_only: bool) -> Result<String, String> {
    pipe(io::stdin().lock(), public_only)
}

pub(super) fn verify(public: &str, manifest: &Path, signature: &Path) -> Result<(), String> {
    let open = |p| fs::File::open(p).map_err(|e| format!("cannot open release file: {e}"));
    let data = limited(open(manifest)?, MAX_MANIFEST)?;
    let sig = limited(open(signature)?, 130)?;
    check(public, &data, std::str::from_utf8(&sig).map_err(|_| "bad signature text")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SEED: [u8;32] = [231;32]; // test vector, never a channel key
    fn data() -> String { format!("winrust-manifest 1\nversion v0.8.10\n{} ElevenRust.exe\n", "ab".repeat(32)) }
    #[test] fn signed_canonical_manifest_and_public_only_verification() {
        let m = data();
        let public = pipe(SEED.as_slice(), true).unwrap();
        let sig = pipe([SEED.as_slice(),m.as_bytes()].concat().as_slice(), false).unwrap();
        assert_eq!(sig.len(),128);
        check(&public,m.as_bytes(),&sig).unwrap();
        assert!(check(&public,m.replace("v0.8.10","v0.8.11").as_bytes(),&sig).is_err());
        let other=pipe([242u8;32].as_slice(),true).unwrap();
        assert!(check(&other,m.as_bytes(),&sig).is_err());
    }
    #[test] fn narrow_publisher_refuses_noncanonical_payloads() {
        let m=data();
        for malformed in [m.replace("v0.8.10","v0.8.10-preview"),m.replace("v0.8.10","v00.8.10"),
            m.replace("v0.8.10","v0.8"),m.replace("ElevenRust.exe","nested/ElevenRust.exe"),
            m.replace("ElevenRust.exe","WinRust.exe"),m.replace("abab","ABAB"),m.trim_end().into(),
            format!("{m}\n")] {
            assert!(pipe([SEED.as_slice(),malformed.as_bytes()].concat().as_slice(),false).is_err());
        }
        assert!(pipe(&SEED[1..],true).is_err());
        assert!(pipe([12u8;33].as_slice(),true).is_err());
    }
}