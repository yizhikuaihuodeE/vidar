// 防止 Windows Release 构建时弹出多余控制台黑窗
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    vidar_lib::run();
}
