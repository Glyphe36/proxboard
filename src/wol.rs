//! Réveil du nœud par Wake-on-LAN (paquet magique UDP).

use std::net::UdpSocket;

/// Lit une adresse MAC `AA:BB:CC:DD:EE:FF` (ou avec des tirets).
pub fn lire_mac(texte: &str) -> Result<[u8; 6], String> {
    let parties: Vec<&str> = texte.trim().split([':', '-']).collect();
    if parties.len() != 6 {
        return Err("adresse MAC invalide (format AA:BB:CC:DD:EE:FF)".into());
    }
    let mut mac = [0u8; 6];
    for (i, p) in parties.iter().enumerate() {
        mac[i] = u8::from_str_radix(p, 16).map_err(|_| "adresse MAC invalide".to_string())?;
    }
    Ok(mac)
}

pub fn reveiller(mac: &str, broadcast: &str) -> Result<(), String> {
    let mac = lire_mac(mac)?;
    let mut paquet = vec![0xFFu8; 6];
    for _ in 0..16 {
        paquet.extend_from_slice(&mac);
    }
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    socket.set_broadcast(true).map_err(|e| e.to_string())?;
    let adresse = if broadcast.trim().is_empty() {
        "255.255.255.255"
    } else {
        broadcast.trim()
    };
    for port in [9, 7] {
        socket
            .send_to(&paquet, (adresse, port))
            .map_err(|e| format!("envoi du paquet magique : {e}"))?;
    }
    Ok(())
}
