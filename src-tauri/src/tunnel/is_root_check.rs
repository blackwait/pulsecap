// TUN 模式的 root/sudo 权限检查函数（供测试程序使用）

pub fn is_root() -> bool {
    // 这里从 tunnel_impl 中复制逻辑，避免循环依赖
    #[cfg(target_os = "macos")]
    {
        unsafe { libc::geteuid() == 0 }
    }
    
    #[cfg(target_os = "windows")]
    {
        true // Windows 管理逻辑稍后补充
    }
    
    #[cfg(target_os = "linux")]
    {
        unsafe { libc::geteuid() == 0 }
    }
}
