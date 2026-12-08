//! Gives the Windows executable its icon (`assets/ketchup.ico`), the icon of
//! `.ketchup` files (`assets/ketchup-document.ico`, `Ketchup.exe,-2`) and version.
#[path = "../ketchup-viewer/windows_icon.rs"]
mod windows_icon;

fn main() -> std::io::Result<()> {
    windows_icon::embed(&["ketchup.ico", "ketchup-document.ico"], "Kečup")
}
