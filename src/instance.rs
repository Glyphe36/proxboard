//! Une seule fenêtre à la fois : relancer Proxboard ramène au premier plan
//! celle qui est déjà ouverte.

use std::ptr::null;
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
};

/// Même nom pour toutes les versions, propre à la session Windows.
const NOM: &str = "Local\\Proxboard-783DC468-CD6F-4131-AE84-294BC0FDE49C";

/// Événement Windows : son existence indique que Proxboard est ouvert, et le
/// déclencher demande à sa fenêtre de se montrer.
pub struct Instance(HANDLE);

impl Instance {
    /// `None` si Proxboard est déjà ouvert : sa fenêtre vient d'être appelée.
    pub fn ouvrir() -> Option<Self> {
        let nom: Vec<u16> = NOM.encode_utf16().chain([0]).collect();
        // SAFETY : `nom` est terminé par un zéro et vit pendant l'appel.
        unsafe {
            let evenement = CreateEventW(null(), 0, 0, nom.as_ptr());
            if !evenement.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
                // Windows réserve le premier plan au programme que l'on vient
                // de lancer : on passe ce droit à la fenêtre déjà ouverte.
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(evenement);
                return None;
            }
            // En cas d'échec, mieux vaut une fenêtre de trop que pas de fenêtre.
            Some(Self(evenement))
        }
    }

    /// Montre `fenetre` (HWND) à chaque nouveau lancement de Proxboard.
    pub fn surveiller(self, fenetre: isize) {
        if self.0.is_null() {
            return;
        }
        let evenement = self.0 as isize;
        std::thread::spawn(move || {
            let fenetre = fenetre as HWND;
            // SAFETY : l'événement n'est jamais fermé avant la fin du programme,
            // et ces fonctions acceptent un HWND devenu invalide.
            unsafe {
                while WaitForSingleObject(evenement as HANDLE, INFINITE) == WAIT_OBJECT_0 {
                    if IsIconic(fenetre) != 0 {
                        ShowWindowAsync(fenetre, SW_RESTORE);
                    }
                    SetForegroundWindow(fenetre);
                }
            }
        });
    }
}
