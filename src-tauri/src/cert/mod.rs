#![allow(dead_code)]
pub mod install;
use anyhow::{anyhow, Context, Result};
use parking_lot::Mutex;
use rcgen::{
    BasicConstraints, Certificate, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair,
    KeyUsagePurpose, SanType,
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use time::OffsetDateTime;

/// 站点叶子证书缓存上限；防大量不同 host 时无限增长。
const CERT_CACHE_MAX: usize = 512;

/// host -> (叶子证书 DER, 私钥 DER)
type CertCacheEntry = (Vec<u8>, Vec<u8>);

#[derive(Clone)]
pub struct CertAuthority {
    pub root_cert_pem: String,
    pub root_key_pem: String, // kept for export/debug
    pub fingerprint_sha256: String,
    pub cert_dir: PathBuf,
    pub cert_path: PathBuf,
    key_pair: Arc<KeyPair>,
    root_cert: Arc<Certificate>,
    /// host -> (叶子证书 DER, 私钥 DER)。不缓存时每次 TLS 握手都要生成
    /// 新密钥对并签证书，高并发抓包时 CPU 与建连延迟都吃不消。
    cert_cache: Arc<Mutex<HashMap<String, CertCacheEntry>>>,
}

impl CertAuthority {
    pub fn load_or_create(app_dir: &Path) -> Result<Self> {
        let cert_dir = app_dir.join("certs");
        fs::create_dir_all(&cert_dir)?;
        let cert_path = cert_dir.join("PulseCapRootCA.cer");
        let key_path = cert_dir.join("PulseCapRootCA.key");

        if cert_path.exists() && key_path.exists() {
            let root_cert_pem = fs::read_to_string(&cert_path)?;
            let root_key_pem = fs::read_to_string(&key_path)?;
            return Self::from_pem(root_cert_pem, root_key_pem, cert_dir, cert_path);
        }

        let mut params = CertificateParams::default();
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "PulseCap Root CA");
        dn.push(DnType::OrganizationName, "PulseCap");
        dn.push(DnType::CountryName, "CN");
        params.distinguished_name = dn;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let now = OffsetDateTime::now_utc();
        params.not_before = now;
        params.not_after = now + time::Duration::days(3650);

        let key_pair = KeyPair::generate()?;
        let root_cert = params.self_signed(&key_pair)?;
        let root_cert_pem = root_cert.pem();
        let root_key_pem = key_pair.serialize_pem();
        fs::write(&cert_path, &root_cert_pem)?;
        fs::write(&key_path, &root_key_pem)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&key_path)?.permissions();
            perms.set_mode(0o600);
            fs::set_permissions(&key_path, perms)?;
        }

        Ok(Self::from_parts(
            root_cert_pem,
            root_key_pem,
            cert_dir,
            cert_path,
            key_pair,
            root_cert,
        )?)
    }

    fn from_pem(
        root_cert_pem: String,
        root_key_pem: String,
        cert_dir: PathBuf,
        cert_path: PathBuf,
    ) -> Result<Self> {
        let key_pair = KeyPair::from_pem(&root_key_pem).context("parse root key")?;
        // Reconstruct issuer Certificate object from existing CA materials
        let params = CertificateParams::from_ca_cert_pem(&root_cert_pem)
            .context("parse root cert params")?;
        let root_cert = params
            .self_signed(&key_pair)
            .context("reconstruct root cert")?;
        Self::from_parts(
            root_cert_pem,
            root_key_pem,
            cert_dir,
            cert_path,
            key_pair,
            root_cert,
        )
    }

    fn from_parts(
        root_cert_pem: String,
        root_key_pem: String,
        cert_dir: PathBuf,
        cert_path: PathBuf,
        key_pair: KeyPair,
        root_cert: Certificate,
    ) -> Result<Self> {
        let root_cert_der = pem_to_der(&root_cert_pem)?;
        let fingerprint_sha256 = {
            let mut hasher = Sha256::new();
            hasher.update(&root_cert_der);
            hex::encode(hasher.finalize())
        };
        let ca = Self {
            root_cert_pem,
            root_key_pem,
            fingerprint_sha256,
            cert_dir,
            cert_path,
            key_pair: Arc::new(key_pair),
            root_cert: Arc::new(root_cert),
            cert_cache: Arc::new(Mutex::new(HashMap::new())),
        };
        // 确保 PEM / DER 双格式可导出
        let _ = ca.ensure_export_files();
        Ok(ca)
    }

    pub fn common_name() -> &'static str {
        "PulseCap Root CA"
    }

    pub fn root_cert_der(&self) -> Result<Vec<u8>> {
        pem_to_der(&self.root_cert_pem)
    }

    pub fn pem_export_path(&self) -> PathBuf {
        self.cert_dir.join("PulseCapRootCA.pem")
    }

    pub fn der_export_path(&self) -> PathBuf {
        self.cert_dir.join("PulseCapRootCA.der")
    }

    /// 写出 PEM / DER，便于安装与跨端导入
    pub fn ensure_export_files(&self) -> Result<()> {
        fs::create_dir_all(&self.cert_dir)?;
        // 主路径保持 PEM（历史兼容，手机 /cert 下载）
        fs::write(&self.cert_path, &self.root_cert_pem)?;
        fs::write(self.pem_export_path(), &self.root_cert_pem)?;
        let der = self.root_cert_der()?;
        fs::write(self.der_export_path(), &der)?;
        // 额外写一份 DER 扩展名为 .crt，方便部分系统
        fs::write(
            self.cert_dir.join("PulseCapRootCA.crt"),
            &self.root_cert_pem,
        )?;
        Ok(())
    }

    /// 导出到指定路径；format: pem | der | cer | crt
    pub fn export_to(&self, format: &str, dest: &Path) -> Result<PathBuf> {
        self.ensure_export_files()?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        match format.to_ascii_lowercase().as_str() {
            "pem" | "crt" => {
                fs::write(dest, &self.root_cert_pem)?;
            }
            "der" | "cer" => {
                fs::write(dest, self.root_cert_der()?)?;
            }
            other => return Err(anyhow!("不支持的证书格式: {other}（支持 pem/der/cer/crt）")),
        }
        Ok(dest.to_path_buf())
    }

    pub fn issue_for_host(&self, host: &str) -> Result<(Vec<u8>, Vec<u8>)> {
        if let Some(cached) = self.cert_cache.lock().get(host) {
            return Ok(cached.clone());
        }
        let mut params = CertificateParams::new(vec![host.to_string()])?;
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, host);
        params.distinguished_name = dn;
        params.subject_alt_names.push(SanType::DnsName(
            host.try_into().map_err(|e| anyhow!("{e:?}"))?,
        ));
        if let Ok(ip) = host.parse::<std::net::IpAddr>() {
            params.subject_alt_names.push(SanType::IpAddress(ip));
        }
        let now = OffsetDateTime::now_utc();
        params.not_before = now - time::Duration::minutes(5);
        params.not_after = now + time::Duration::days(825);
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];

        let key_pair = KeyPair::generate()?;
        let cert = params.signed_by(&key_pair, self.root_cert.as_ref(), self.key_pair.as_ref())?;
        let pair = (cert.der().to_vec(), key_pair.serialize_der());
        let mut cache = self.cert_cache.lock();
        // 简单容量控制：超限整体清空重建，避免引入 LRU 复杂度
        if cache.len() >= CERT_CACHE_MAX {
            cache.clear();
        }
        cache.insert(host.to_string(), pair.clone());
        Ok(pair)
    }
}

fn pem_to_der(pem: &str) -> Result<Vec<u8>> {
    let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim().as_bytes())
        .map_err(|e| anyhow!(e))
}
