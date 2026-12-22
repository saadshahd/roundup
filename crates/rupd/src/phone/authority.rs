use std::io;
use std::net::IpAddr;
use std::path::Path;

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose, SanType,
};
use sha2::{Digest, Sha256};

fn failed(err: impl std::fmt::Display) -> io::Error {
    io::Error::other(err.to_string())
}

fn named(file: &Path, err: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!(
        "Can't read {}: {err}. Delete it, then turn this on again.",
        file.display()
    ))
}

pub(crate) struct Authority {
    der: Vec<u8>,
    issuer: Issuer<'static, KeyPair>,
}

impl Authority {
    pub(crate) fn open(dir: &Path) -> io::Result<Self> {
        let (cert_file, key_file) = (dir.join("authority.pem"), dir.join("authority.key"));
        let mut params = CertificateParams::default();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, "roundup phone access");
        params.distinguished_name = name;
        params.not_before = time::OffsetDateTime::now_utc() - time::Duration::days(1);
        params.not_after = params.not_before + time::Duration::days(3650);
        if let (Ok(pem), Ok(key)) = (
            std::fs::read_to_string(&cert_file),
            std::fs::read_to_string(&key_file),
        ) {
            let der = pem_der(&pem).map_err(|err| named(&cert_file, err))?;
            let key = KeyPair::from_pem(&key).map_err(|err| named(&key_file, err))?;
            return Ok(Self {
                der,
                issuer: Issuer::new(params, key),
            });
        }
        std::fs::create_dir_all(dir)?;
        let key = KeyPair::generate().map_err(failed)?;
        let certificate = params.self_signed(&key).map_err(failed)?;
        let key_pem = key.serialize_pem();
        std::fs::write(&key_file, key_pem)?;
        restrict(&key_file)?;
        std::fs::write(&cert_file, certificate.pem())?;
        Ok(Self {
            der: certificate.der().to_vec(),
            issuer: Issuer::new(params, key),
        })
    }

    pub(crate) fn der(&self) -> &[u8] {
        &self.der
    }

    pub(crate) fn fingerprint(&self) -> String {
        Sha256::digest(&self.der)
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    }

    pub(crate) fn serve_for(
        &self,
        hosts: &[IpAddr],
        names: &[String],
    ) -> io::Result<(Vec<u8>, Vec<u8>)> {
        let mut params = CertificateParams::default();
        params.subject_alt_names = hosts.iter().map(|ip| SanType::IpAddress(*ip)).collect();
        for name in std::iter::once("localhost").chain(names.iter().map(String::as_str)) {
            params
                .subject_alt_names
                .push(SanType::DnsName(name.try_into().map_err(failed)?));
        }
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.not_before = time::OffsetDateTime::now_utc() - time::Duration::days(1);
        params.not_after = params.not_before + time::Duration::days(397);
        let key = KeyPair::generate().map_err(failed)?;
        let leaf = params.signed_by(&key, &self.issuer).map_err(failed)?;
        Ok((leaf.der().to_vec(), key.serialize_der()))
    }
}

fn pem_der(pem: &str) -> io::Result<Vec<u8>> {
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, body.trim()).map_err(failed)
}

fn restrict(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}
