#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod claude;
mod icon;
mod poller;
mod usage;

fn main() {
    app::run();
}
