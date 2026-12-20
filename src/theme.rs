//! Couleurs et petits outils de dessin, dans l'esprit de Homepage.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind,
    text::{LayoutJob, TextFormat, TextWrapping},
};

pub const ARRONDI: u8 = 6;
pub const ECART: f32 = 10.0;

pub const TEXTE: Color32 = Color32::from_rgb(226, 230, 236);
pub const TEXTE_DOUX: Color32 = Color32::from_rgb(160, 168, 182);
pub const TEXTE_FAIBLE: Color32 = Color32::from_rgb(115, 123, 138);
pub const VERT: Color32 = Color32::from_rgb(110, 205, 150);
pub const ORANGE: Color32 = Color32::from_rgb(235, 165, 80);
pub const ROUGE: Color32 = Color32::from_rgb(225, 85, 85);

pub fn fond_tuile(survol: bool) -> Color32 {
    if survol {
        Color32::from_rgba_unmultiplied(48, 55, 70, 200)
    } else {
        Color32::from_rgba_unmultiplied(26, 31, 42, 175)
    }
}

pub fn fond_case() -> Color32 {
    Color32::from_rgba_unmultiplied(0, 0, 0, 60)
}

pub fn bord() -> Stroke {
    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14))
}

pub fn panneau(painter: &Painter, rect: Rect, fill: Color32) {
    painter.rect_filled(rect, CornerRadius::same(ARRONDI), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(ARRONDI),
        bord(),
        StrokeKind::Inside,
    );
}

/// Écrit une ligne de texte, tronquée avec « … » si elle dépasse `largeur_max`.
pub fn texte(
    painter: &Painter,
    pos: Pos2,
    ancre: Align2,
    contenu: &str,
    taille: f32,
    couleur: Color32,
    largeur_max: f32,
) -> Rect {
    let mut job = LayoutJob::single_section(
        contenu.to_string(),
        TextFormat::simple(FontId::proportional(taille), couleur),
    );
    job.wrap = TextWrapping {
        max_width: largeur_max.max(10.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    let rect = ancre.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, couleur);
    rect
}

/// Couleur stable dérivée d'un texte (pour les initiales sans icône).
pub fn couleur_de(texte: &str) -> Color32 {
    let h = texte
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let teintes = [
        Color32::from_rgb(91, 141, 239),
        Color32::from_rgb(232, 121, 99),
        Color32::from_rgb(98, 196, 160),
        Color32::from_rgb(196, 128, 226),
        Color32::from_rgb(236, 186, 82),
        Color32::from_rgb(84, 182, 214),
    ];
    teintes[(h as usize) % teintes.len()]
}

/// Fond dégradé quand aucune image n'est choisie.
pub fn degrade(painter: &Painter, rect: Rect) {
    let haut = Color32::from_rgb(28, 33, 48);
    let bas = Color32::from_rgb(16, 18, 24);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), haut);
    mesh.colored_vertex(rect.right_top(), haut);
    mesh.colored_vertex(rect.left_bottom(), bas);
    mesh.colored_vertex(rect.right_bottom(), bas);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(egui::Shape::mesh(mesh));
}

/// Zone de l'image à afficher pour qu'elle couvre `cible` sans déformation.
pub fn uv_couvrant(taille_image: egui::Vec2, cible: Rect) -> Rect {
    let ri = taille_image.x / taille_image.y.max(1.0);
    let rc = cible.width() / cible.height().max(1.0);
    if ri > rc {
        let l = rc / ri;
        Rect::from_min_max(
            egui::pos2(0.5 - l / 2.0, 0.0),
            egui::pos2(0.5 + l / 2.0, 1.0),
        )
    } else {
        let h = ri / rc;
        Rect::from_min_max(
            egui::pos2(0.0, 0.5 - h / 2.0),
            egui::pos2(1.0, 0.5 + h / 2.0),
        )
    }
}

pub fn debit(octets_par_s: f64) -> String {
    let bits = octets_par_s * 8.0;
    if bits >= 1_000_000.0 {
        format!("{:.1} Mbit/s", bits / 1_000_000.0)
    } else {
        format!("{:.0} kbit/s", bits / 1_000.0)
    }
}

pub fn piste() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, 22)
}

/// Barre de progression arrondie.
pub fn barre(painter: &Painter, rect: Rect, fraction: f32, couleur: Color32) {
    let r = CornerRadius::same((rect.height() / 2.0) as u8);
    painter.rect_filled(rect, r, piste());
    let f = fraction.clamp(0.0, 1.0);
    if f > 0.0 {
        let mut plein = rect;
        plein.set_width((rect.width() * f).max(rect.height()));
        painter.rect_filled(plein, r, couleur);
    }
}

/// Cercle de pourcentage avec le texte au centre.
#[allow(clippy::too_many_arguments)]
pub fn anneau(
    painter: &Painter,
    centre: Pos2,
    rayon: f32,
    epaisseur: f32,
    fraction: f32,
    couleur: Color32,
    libelle: &str,
    taille: f32,
) {
    painter.circle_stroke(centre, rayon, Stroke::new(epaisseur, piste()));
    let f = fraction.clamp(0.0, 1.0);
    if f > 0.0 {
        let n = (64.0 * f).ceil().max(2.0) as usize;
        let debut = -std::f32::consts::FRAC_PI_2;
        let points: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = debut + std::f32::consts::TAU * f * i as f32 / n as f32;
                centre + egui::vec2(a.cos(), a.sin()) * rayon
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(epaisseur, couleur)));
    }
    painter.text(
        centre,
        Align2::CENTER_CENTER,
        libelle,
        FontId::proportional(taille),
        TEXTE,
    );
}

/// Petite courbe (historique) dans `rect`, valeurs déjà normalisées entre 0 et 1.
pub fn courbe(painter: &Painter, rect: Rect, valeurs: &[f32], couleur: Color32) {
    painter.rect_filled(rect, CornerRadius::same(4), fond_case());
    if valeurs.len() < 2 {
        return;
    }
    let zone = rect.shrink(4.0);
    let n = valeurs.len() as f32 - 1.0;
    let points: Vec<Pos2> = valeurs
        .iter()
        .enumerate()
        .map(|(i, v)| {
            egui::pos2(
                zone.left() + zone.width() * i as f32 / n,
                zone.bottom() - zone.height() * v.clamp(0.0, 1.0),
            )
        })
        .collect();
    // Remplissage léger sous la courbe
    let mut mesh = egui::Mesh::default();
    let transparent = couleur.gamma_multiply(0.18);
    for p in &points {
        mesh.colored_vertex(*p, transparent);
        mesh.colored_vertex(
            egui::pos2(p.x, zone.bottom()),
            transparent.gamma_multiply(0.2),
        );
    }
    for i in 0..points.len() as u32 - 1 {
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(b, d, c);
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::line(points, Stroke::new(1.5, couleur)));
}
