//! Intègre l'icône `assets/proxboard.ico` (si elle existe) et les informations
//! de version dans l'exécutable Windows.

fn main() {
    println!("cargo:rerun-if-changed=assets/proxboard.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set("ProductName", "Proxboard");
        res.set(
            "FileDescription",
            "Proxboard — tableau de bord pour Proxmox VE",
        );
        if std::path::Path::new("assets/proxboard.ico").exists() {
            res.set_icon("assets/proxboard.ico");
        }
        if let Err(e) = res.compile() {
            println!("cargo:warning=ressources Windows non intégrées : {e}");
        }
    }
}
