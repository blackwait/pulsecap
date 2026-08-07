//! 本机根证书安装 / 信任 / 卸载（优先 macOS）
use super::CertAuthority;
use crate::process_utils::std_command;
use anyhow::{anyhow, Context, Result};
use serde::Serialize;
#[cfg(target_os = "windows")]
use sha1::{Digest, Sha1};
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct CertInstallStatus {
    pub platform: String,
    pub installed: bool,
    pub trusted: bool,
    pub keychain: Option<String>,
    pub message: String,
    pub can_auto_install: bool,
}

fn run_capture(cmd: &str, args: &[&str]) -> Result<(i32, String, String)> {
    let out = std_command(cmd)
        .args(args)
        .output()
        .with_context(|| format!("执行失败: {cmd}"))?;
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Ok((code, stdout, stderr))
}

#[cfg(target_os = "macos")]
fn login_keychain() -> Result<String> {
    let (code, stdout, stderr) = run_capture("security", &["login-keychain"])?;
    if code != 0 {
        return Err(anyhow!("读取登录钥匙串失败: {stderr}"));
    }
    // 输出类似: "/Users/x/Library/Keychains/login.keychain-db"
    let path = stdout
        .lines()
        .map(|l| l.trim().trim_matches('"'))
        .find(|l| !l.is_empty())
        .unwrap_or("login.keychain-db")
        .to_string();
    Ok(path)
}

#[cfg(target_os = "macos")]
fn find_identity_hash(common_name: &str) -> Result<Option<(String, String)>> {
    // security find-certificate -a -c "PulseCap Root CA" -Z
    let (code, stdout, stderr) = run_capture(
        "security",
        &["find-certificate", "-a", "-c", common_name, "-Z"],
    )?;
    if code != 0 && stdout.is_empty() {
        // 未找到也算正常
        if stderr.to_ascii_lowercase().contains("could not be found")
            || stderr.is_empty()
            || code == 44
        {
            return Ok(None);
        }
        // 部分系统未找到时 code 非 0
        return Ok(None);
    }
    if stdout.trim().is_empty() {
        return Ok(None);
    }

    let mut hash: Option<String> = None;
    let mut keychain: Option<String> = None;
    for line in stdout.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("SHA-1 hash:") {
            hash = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("SHA-256 hash:") {
            // 优先用 SHA-256 若存在
            hash = Some(rest.trim().to_string());
        } else if line.starts_with("keychain:") {
            let k = line
                .trim_start_matches("keychain:")
                .trim()
                .trim_matches('"')
                .to_string();
            if !k.is_empty() {
                keychain = Some(k);
            }
        }
    }
    Ok(hash.map(|h| (h, keychain.unwrap_or_default())))
}

#[cfg(target_os = "macos")]
fn trust_settings_trusted(common_name: &str) -> bool {
    // security dump-trust-settings -d  可能需要权限；先查用户级
    for args in [
        vec!["dump-trust-settings"],
        vec!["dump-trust-settings", "-d"],
    ] {
        if let Ok((code, stdout, _)) = run_capture("security", &args) {
            if code == 0
                && stdout.contains(common_name)
                && (stdout.contains("SSL")
                    || stdout.contains("X.509 Basic Policy")
                    || stdout.contains("Trust Root")
                    || stdout.contains("Always Trust")
                    || stdout.contains("确认")
                    || stdout.to_ascii_lowercase().contains("trust"))
            {
                return true;
            }
            // 已安装但 dump 可能无细节：证书存在即部分视为 installed
            if code == 0 && stdout.contains(common_name) {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "macos")]
pub fn query_status(_ca: &CertAuthority) -> CertInstallStatus {
    let cn = CertAuthority::common_name();
    match find_identity_hash(cn) {
        Ok(Some((_hash, keychain))) => {
            let trusted = trust_settings_trusted(cn);
            CertInstallStatus {
                platform: "macos".into(),
                installed: true,
                trusted,
                keychain: if keychain.is_empty() {
                    None
                } else {
                    Some(keychain)
                },
                message: if trusted {
                    "已安装并信任（可解密本机 HTTPS）".into()
                } else {
                    "已导入钥匙串，但尚未完全信任。可点击「一键信任」或在钥匙串中设为始终信任。"
                        .into()
                },
                can_auto_install: true,
            }
        }
        Ok(None) => CertInstallStatus {
            platform: "macos".into(),
            installed: false,
            trusted: false,
            keychain: None,
            message: "尚未安装到 macOS 钥匙串".into(),
            can_auto_install: true,
        },
        Err(e) => CertInstallStatus {
            platform: "macos".into(),
            installed: false,
            trusted: false,
            keychain: None,
            message: format!("查询失败: {e}"),
            can_auto_install: true,
        },
    }
}

/// 导入登录钥匙串并尝试设置 SSL 始终信任。
/// 注意：设置信任策略通常会弹出系统密码框（安全设计，无法静默绕过）。
#[cfg(target_os = "macos")]
pub fn install_and_trust(ca: &CertAuthority) -> Result<CertInstallStatus> {
    ca.ensure_export_files()?;
    let keychain = login_keychain()?;
    let cert_file = ca.der_export_path();
    // 优先 DER；若异常回退 PEM 路径
    let import_path = if cert_file.exists() {
        cert_file
    } else {
        ca.cert_path.clone()
    };

    // 先尝试删除旧的同名证书，避免重复
    let _ = uninstall(ca);

    let import_str = import_path.display().to_string();

    // 1) 用户域信任（通常只需登录密码 / Touch ID）
    let (code_user, _, err_user) = run_capture(
        "security",
        &[
            "add-trusted-cert",
            "-r",
            "trustRoot",
            "-p",
            "ssl",
            "-p",
            "basic",
            "-k",
            &keychain,
            &import_str,
        ],
    )?;

    let mut trust_err = err_user;
    let mut trusted_ok = code_user == 0;

    // 2) 失败再试管理员域（-d，可能弹管理员密码）
    if !trusted_ok {
        let (code_admin, _, err_admin) = run_capture(
            "security",
            &[
                "add-trusted-cert",
                "-d",
                "-r",
                "trustRoot",
                "-p",
                "ssl",
                "-p",
                "basic",
                "-k",
                &keychain,
                &import_str,
            ],
        )?;
        trust_err = err_admin;
        trusted_ok = code_admin == 0;
    }

    if !trusted_ok {
        // 3) 回退：仅导入，不设信任（用户可手动信任）
        let (c2, _, e2) = run_capture("security", &["import", &import_str, "-k", &keychain, "-A"])?;
        if c2 != 0 {
            // 最后手段：open 证书文件让用户图形化导入
            let _ = open_in_keychain(ca);
            return Err(anyhow!(
                "自动安装失败（需要系统授权）。\ntrust: {trust_err}\nimport: {e2}\n已尝试打开证书，请在钥匙串中手动信任。"
            ));
        }
        let mut st = query_status(ca);
        st.installed = true;
        st.message = format!(
            "证书已导入登录钥匙串，但自动信任未成功（{trust_err}）。请打开钥匙串将「PulseCap Root CA」设为始终信任。"
        );
        return Ok(st);
    }

    let mut st = query_status(ca);
    if !st.installed {
        st.installed = true;
    }
    st.trusted = true;
    st.message =
        "已安装到登录钥匙串并设置为信任根（SSL）。若浏览器仍告警，注销或重启浏览器后再试。".into();
    Ok(st)
}

#[cfg(target_os = "macos")]
pub fn uninstall(ca: &CertAuthority) -> Result<CertInstallStatus> {
    let cn = CertAuthority::common_name();
    // 可能存在多份，循环删除
    for _ in 0..8 {
        match find_identity_hash(cn)? {
            Some((hash, keychain)) => {
                let mut args = vec!["delete-certificate".to_string(), "-Z".into(), hash];
                if !keychain.is_empty() {
                    args.push(keychain);
                }
                let args_ref: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                let (code, _, stderr) = run_capture("security", &args_ref)?;
                if code != 0 {
                    // 再试按名称
                    let (c2, _, e2) = run_capture("security", &["delete-certificate", "-c", cn])?;
                    if c2 != 0 {
                        return Err(anyhow!("卸载失败: {stderr} / {e2}"));
                    }
                }
            }
            None => break,
        }
    }
    // 清理 trust settings（尽力）
    let _ = run_capture(
        "security",
        &[
            "remove-trusted-cert",
            "-d",
            &ca.der_export_path().display().to_string(),
        ],
    );
    let _ = run_capture(
        "security",
        &[
            "remove-trusted-cert",
            "-d",
            &ca.cert_path.display().to_string(),
        ],
    );

    Ok(CertInstallStatus {
        platform: "macos".into(),
        installed: false,
        trusted: false,
        keychain: None,
        message: "已从钥匙串移除 PulseCap Root CA".into(),
        can_auto_install: true,
    })
}

#[cfg(target_os = "macos")]
pub fn open_in_keychain(ca: &CertAuthority) -> Result<String> {
    ca.ensure_export_files()?;
    // 打开证书文件，触发钥匙串导入 UI
    let (code, _, stderr) = run_capture("open", &[ca.cert_path.to_str().unwrap_or("")])?;
    if code != 0 {
        return Err(anyhow!("打开证书失败: {stderr}"));
    }
    Ok("已调用系统打开证书，请在钥匙串中确认信任".into())
}

#[cfg(target_os = "windows")]
fn windows_cert_id(ca: &CertAuthority) -> Result<String> {
    let mut hasher = Sha1::new();
    hasher.update(ca.root_cert_der()?);
    Ok(hex::encode_upper(hasher.finalize()))
}

#[cfg(target_os = "windows")]
fn windows_cert_installed(ca: &CertAuthority) -> Result<bool> {
    let cert_id = windows_cert_id(ca)?;
    let (code, _, _) = run_capture("certutil.exe", &["-user", "-store", "Root", &cert_id])?;
    Ok(code == 0)
}

#[cfg(target_os = "windows")]
pub fn query_status(ca: &CertAuthority) -> CertInstallStatus {
    let query = windows_cert_installed(ca);
    let installed = query.as_ref().is_ok_and(|installed| *installed);
    CertInstallStatus {
        platform: "windows".into(),
        installed,
        trusted: installed,
        keychain: installed.then(|| "CurrentUser\\Root".into()),
        message: match query {
            Ok(true) => "当前 PulseCap CA 已安装到 Windows 当前用户受信任的根证书颁发机构".into(),
            Ok(false) => "当前 PulseCap CA 尚未安装到 Windows 当前用户根证书库".into(),
            Err(error) => format!("查询 Windows 根证书状态失败: {error}"),
        },
        can_auto_install: true,
    }
}

#[cfg(target_os = "windows")]
pub fn install_and_trust(ca: &CertAuthority) -> Result<CertInstallStatus> {
    ca.ensure_export_files()?;
    let cert_path = ca.der_export_path();
    let path = cert_path.to_string_lossy();
    let (code, _, stderr) = run_capture(
        "certutil.exe",
        &["-user", "-f", "-addstore", "Root", path.as_ref()],
    )?;
    if code != 0 {
        return Err(anyhow!("安装 Windows 根证书失败: {stderr}"));
    }
    let mut status = query_status(ca);
    if !status.installed {
        return Err(anyhow!("certutil 返回成功，但未找到当前 PulseCap CA"));
    }
    status.message = "已安装并信任，重启已打开的浏览器后可解密 HTTPS".into();
    Ok(status)
}

#[cfg(target_os = "windows")]
pub fn uninstall(ca: &CertAuthority) -> Result<CertInstallStatus> {
    let cert_id = windows_cert_id(ca)?;
    let (code, _, stderr) = run_capture("certutil.exe", &["-user", "-delstore", "Root", &cert_id])?;
    if code != 0 && windows_cert_installed(ca)? {
        return Err(anyhow!("卸载 Windows 根证书失败: {stderr}"));
    }
    if windows_cert_installed(ca)? {
        return Err(anyhow!("卸载 Windows 根证书失败: 当前 PulseCap CA 仍存在"));
    }
    Ok(CertInstallStatus {
        platform: "windows".into(),
        installed: false,
        trusted: false,
        keychain: None,
        message: "已从 Windows 当前用户根证书库移除当前 PulseCap CA".into(),
        can_auto_install: true,
    })
}

#[cfg(target_os = "windows")]
pub fn open_in_keychain(ca: &CertAuthority) -> Result<String> {
    ca.ensure_export_files()?;
    let cert_path = ca.der_export_path().to_string_lossy().into_owned();
    std_command("cmd.exe")
        .args(["/C", "start", "", cert_path.as_str()])
        .spawn()?;
    Ok("已打开 Windows 证书导入向导".into())
}

// ---------- 其他平台占位 ----------
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn query_status(_ca: &CertAuthority) -> CertInstallStatus {
    CertInstallStatus {
        platform: std::env::consts::OS.into(),
        installed: false,
        trusted: false,
        keychain: None,
        message: "当前平台请手动安装 CA（导出后双击/导入系统信任库）".into(),
        can_auto_install: false,
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn install_and_trust(ca: &CertAuthority) -> Result<CertInstallStatus> {
    ca.ensure_export_files()?;
    Err(anyhow!(
        "自动安装暂仅支持 macOS。请使用导出功能获取 PEM/CER 后手动安装。"
    ))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn uninstall(_ca: &CertAuthority) -> Result<CertInstallStatus> {
    Err(anyhow!("自动卸载暂仅支持 macOS"))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn open_in_keychain(ca: &CertAuthority) -> Result<String> {
    ca.ensure_export_files()?;
    Ok(ca.cert_path.display().to_string())
}

/// 导出到用户指定目录（Downloads 或自定义）
pub fn export_cert_file(
    ca: &CertAuthority,
    format: &str,
    dest_dir: Option<&Path>,
) -> Result<String> {
    ca.ensure_export_files()?;
    let ext = match format.to_ascii_lowercase().as_str() {
        "pem" => "pem",
        "crt" => "crt",
        "der" => "der",
        "cer" => "cer",
        other => return Err(anyhow!("不支持格式: {other}")),
    };
    let dir = if let Some(d) = dest_dir {
        d.to_path_buf()
    } else {
        dirs::download_dir()
            .or_else(dirs::desktop_dir)
            .unwrap_or_else(|| ca.cert_dir.clone())
    };
    std::fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("PulseCapRootCA.{ext}"));
    ca.export_to(ext, &dest)?;
    #[cfg(target_os = "macos")]
    {
        let _ = std_command("open").arg("-R").arg(&dest).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let selection = format!("/select,{}", dest.display());
        let _ = std_command("explorer.exe").arg(selection).spawn();
    }
    Ok(dest.display().to_string())
}
