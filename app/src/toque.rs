//! O vidro sente o ponteiro: uma lente que corre atras dele e uma onda no clique.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// A luz e a lente que seguem o ponteiro, em todo vidro do programa. A onda do clique nao depende disto.
pub static SEGUE: AtomicBool = AtomicBool::new(true);

#[derive(Default)]
pub struct Toque {
    rato: (f32, f32),
    forca: f32,
    onda: Option<(f32, f32, f32)>,
    /// Gota que caiu na barra: x, y e idade.
    gota: Option<(f32, f32, f32)>,
}

impl Toque {
    pub fn pingar(&mut self, x: f32, y: f32) {
        self.gota = Some((x, y, 0.0));
    }

    /// Avanca um quadro. Devolve se ainda ha movimento.
    pub fn passo(&mut self, dt: f32, dentro: bool, (x, y): (f32, f32), clicou: bool) -> bool {
        let mut vivo = false;
        if dentro && clicou {
            self.onda = Some((x, y, 0.0));
        }
        let dentro = dentro && SEGUE.load(Relaxed);
        if dentro {
            if self.forca < 0.02 {
                self.rato = (x, y);
            }
            let k = 1.0 - (-dt * 16.0).exp();
            let (dx, dy) = (x - self.rato.0, y - self.rato.1);
            self.rato = (self.rato.0 + dx * k, self.rato.1 + dy * k);
            vivo |= dx.abs() + dy.abs() > 0.4;
        }
        let alvo = if dentro { 1.0 } else { 0.0 };
        if (alvo - self.forca).abs() > 0.004 {
            self.forca += (alvo - self.forca) * (1.0 - (-dt * 9.0).exp());
            vivo = true;
        } else {
            self.forca = alvo;
        }
        if let Some(o) = &mut self.onda {
            o.2 += dt;
            vivo = true;
            if o.2 > 1.8 {
                self.onda = None;
            }
        }
        if let Some(g) = &mut self.gota {
            g.2 += dt;
            vivo = true;
            if g.2 > 1.5 {
                self.gota = None;
            }
        }
        vivo
    }

    /// Como o shader recebe a lente e a onda.
    pub fn vetores(&self, raio: f32) -> ([f32; 4], [f32; 4]) {
        if let (Some(g), None) = (self.gota, self.onda) {
            return ([self.rato.0, self.rato.1, self.forca, raio], [g.0, g.1, g.2, 2.0]);
        }
        let o = self.onda.unwrap_or_default();
        ([self.rato.0, self.rato.1, self.forca, raio], [o.0, o.1, o.2, self.onda.is_some() as u8 as f32])
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sem_a_luz_o_vidro_so_sente_o_clique() {
        let mut t = Toque::default();
        for _ in 0..60 { t.passo(0.016, true, (50.0, 5.0), false); }
        assert!(t.vetores(34.0).0[2] > 0.9);
        SEGUE.store(false, Relaxed);
        for _ in 0..90 { t.passo(0.016, true, (80.0, 5.0), false); }
        assert_eq!(t.vetores(34.0).0[2], 0.0);
        // Mexer o mouse nao acorda ninguem; clicar sim.
        assert!(!t.passo(0.016, true, (90.0, 5.0), false));
        assert!(t.passo(0.016, true, (90.0, 5.0), true));
        assert_eq!(t.vetores(34.0).1[3], 1.0);
        SEGUE.store(true, Relaxed);
    }
}
