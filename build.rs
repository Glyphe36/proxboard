//! Script de build Windows :
//! - runtime Visual C++ lié dans l'exécutable (pas besoin du « Redistribuable
//!   Visual C++ » chez l'utilisateur) ;
//! - icône `assets/proxboard.ico` (si elle existe) et informations de version.

fn main() {
    println!("cargo:rerun-if-changed=assets/proxboard.ico");
    #[cfg(windows)]
    {
        static_vcruntime::metabuild();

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
