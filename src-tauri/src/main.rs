// 防止 Windows Release 构建时弹出多余控制台黑窗
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Linux 桌面端（Arch / KDE / Hyprland / GNOME）优先走 xdg-desktop-portal 调用系统原生文件管理器
    #[cfg(target_os = "linux")]
    if std::env::var_os("GTK_USE_PORTAL").is_none() {
        std::env::set_var("GTK_USE_PORTAL", "1");
    }

    vidar_lib::run();
}
