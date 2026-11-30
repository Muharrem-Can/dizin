// Windows release'te ek konsol penceresini engeller, KALDIRMAYIN!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    dizin_desktop_lib::run()
}
