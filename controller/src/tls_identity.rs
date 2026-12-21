use anyhow::{Context, Result};
use rcgen::generate_simple_self_signed;
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::{fs, io};
use tokio_rustls::TlsAcceptor;

pub struct TlsIdentity {
    pub acceptor: TlsAcceptor,
    pub fingerprint: [u8; 32],
}

pub enum IsNew {
    YES,
    NO,
}

pub fn load_or_generate_identity(dir: &Path, subject_name: &str) -> Option<(TlsIdentity, IsNew)> {
    load_or_generate_identity_(dir, subject_name)
        .inspect_err(|e| log::error!("failed to load tls identity {e}"))
        .ok()
}

fn load_or_generate_identity_(dir: &Path, subject_name: &str) -> Result<(TlsIdentity, IsNew)> {
    let (certpair, is_new) = load_or_generate_cert(dir, subject_name)?;
    let (certs, key) = parse_certpair(&certpair)?;
    let leaf = certs.first().context("cert.pem contains no certificate")?;
    let fingerprint: [u8; 32] = Sha256::digest(leaf.as_ref()).into();

    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)?;
    
    let identity = TlsIdentity {
        acceptor: TlsAcceptor::from(Arc::new(config)),
        fingerprint: fingerprint,
    };
    Ok((identity, is_new))
}

pub struct CertPair {
    cert_pem: String,
    key_pem: String,
}

const CERT_FILE: &str = "cert.pem";
const KEY_FILE: &str = "key.pem";

pub fn load_or_generate_cert(dir: &Path, subject_name: &str) -> Result<(CertPair, IsNew)> {
    let cert_path = dir.join(CERT_FILE);
    let key_path = dir.join(KEY_FILE);
    let cert_pem = fs::read_to_string(&cert_path);
    let key_pem = fs::read_to_string(&key_path);

    let is_not_found = |e: &io::Error| e.kind() == io::ErrorKind::NotFound;
    if cert_pem.as_ref().is_err_and(is_not_found) || key_pem.as_ref().is_err_and(is_not_found) {
        certgen_to_dir(dir, subject_name).map(|c| (c, IsNew::YES))
    } else {
        let certpair = CertPair {
            cert_pem: cert_pem?,
            key_pem: key_pem?,
        };
        Ok((certpair, IsNew::NO))
    }
}

pub fn parse_certpair(
    certpair: &CertPair,
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    let CertPair { cert_pem, key_pem } = certpair;
    let certs: Vec<CertificateDer<'static>> =
        rustls_pemfile::certs(&mut cert_pem.as_bytes()).collect::<Result<_, _>>()?;
    let key: PrivateKeyDer<'static> =
        rustls_pemfile::private_key(&mut key_pem.as_bytes())?.context("no privkey")?;
    Ok((certs, key))
}

fn certgen_to_dir(dir: &Path, subject_name: &str) -> Result<CertPair> {
    let cert_path = dir.join(CERT_FILE);
    let key_path = dir.join(KEY_FILE);

    let certpair = certgen(subject_name)?;
    fs::create_dir_all(dir)?;
    fs::write(cert_path, &certpair.cert_pem)?;
    write_600(&key_path, &certpair.key_pem)?;
    Ok(certpair)
}

fn certgen(subject_name: &str) -> Result<CertPair> {
    let certpair = generate_simple_self_signed(vec![subject_name.to_string()])?;
    Ok(CertPair {
        cert_pem: certpair.cert.pem(),
        key_pem: certpair.signing_key.serialize_pem(),
    })
}

fn write_600(path: &Path, buf: &str) -> io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)?
        .write_all(buf.as_bytes())
}

#[cfg(test)]
mod tls_identity_tests;
