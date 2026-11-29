// Pas de console noire en release sous Windows
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    mediamanager_lib::run()
}
