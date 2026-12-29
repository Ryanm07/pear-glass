//! Pilula de volume: sobe da barra como uma gota, abre, e escorre de volta.
use crate::{
    ajustes::Ajustes,
    gpu::{Constantes, Desenho, Gpu, Superficie, Textura},
    janela::{self, Texto},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{DT_CENTER, MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
        UI::WindowsAndMessaging::*,
    },
    core::*,
};

const MARGEM: i32 = 48;
const FICA: f32 = 1.7;
/// Na volta: tempo para a pilula virar gota, quando ela comeca a cair, e quanto dura a queda.
const ENCOLHE: f32 = 0.34;
const CAI: f32 = 0.17;
const QUEDA: f32 = 0.30;

/// Onde a volta esta depois de `t` segundos: (aberta, alta), de 1 a 0. A queda acelera, como gota de verdade.
fn volta(t: f32) -> (f32, f32) {
    let a = (t / ENCOLHE).clamp(0.0, 1.0);
    let q = ((t - CAI) / QUEDA).clamp(0.0, 1.0);
    (1.0 - a * a * (3.0 - 2.0 * a), 1.0 - q * q)
}

#[derive(Default)]
pub struct Mola {
    pub x: f32,
    pub v: f32,
}
impl Mola {
    /// Mola amortecida; devolve se ainda se mexe.
    pub fn passo(&mut self, alvo: f32, rigidez: f32, freio: f32, dt: f32) -> bool {
        // Passos curtos: a conta nao explode quando um quadro atrasa.
        for _ in 0..4 {
            let h = dt / 4.0;
            self.v += ((alvo - self.x) * rigidez - self.v * freio) * h;
            self.x += self.v * h;
        }
        if (alvo - self.x).abs() < 0.0008 && self.v.abs() < 0.01 {
            (self.x, self.v) = (alvo, 0.0);
            return false;
        }
        true
    }
}

pub struct Volume {
    hwnd: HWND,
    area: RECT,
    sup: Superficie,
    fundo: Textura,
    mascara: Textura,
    esc: f32,
    sobe: Mola,
    abre: Mola,
    nivel: Mola,
    alvo: f32,
    mudo: bool,
    escrito: Option<(u32, bool)>,
    resta: f32,
    ativo: bool,
    /// Voltando: ha quanto tempo, e de que abertura e altura saiu.
    volta: Option<(f32, f32, f32)>,
    /// O calombo de agua na beirada da barra.
    poca: Mola,
    caiu: bool,
    /// A gota acabou de tocar a barra, neste x da tela.
    pub pingo: Option<i32>,
}

impl Volume {
    /// `teto`: com a dock ligada a pilula nasce de cima dela, e nao da barra.
    pub fn novo(gpu: &Gpu, barra: HWND, teto: Option<i32>) -> Result<Self> {
        unsafe {
            let mut b = RECT::default();
            GetWindowRect(barra, &mut b)?;
            b = janela::encostar(b, &janela::monitor(MonitorFromWindow(barra, MONITOR_DEFAULTTONEAREST)));
            b.top = teto.unwrap_or(b.top);
            let esc = janela::escala(barra);
            let (w, h) = ((380.0 * esc) as i32, (112.0 * esc) as i32);
            let x = (b.left + b.right - w) / 2;
            let area = RECT { left: x, top: b.top - h, right: x + w, bottom: b.top };
            let fundo = gpu.textura((w + 2 * MARGEM) as u32, (h + 2 * MARGEM) as u32)?;
            let mascara = gpu.textura(w as u32, h as u32)?;
            let hwnd = janela::vidro(area)?;
            let sup = match gpu.superficie(hwnd, w as u32, h as u32) {
                Ok(s) => s,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            Ok(Self {
                hwnd, area, sup, fundo, mascara, esc,
                sobe: Mola::default(), abre: Mola::default(), nivel: Mola::default(),
                alvo: 0.0, mudo: false, escrito: None, resta: 0.0, ativo: false,
                volta: None, poca: Mola::default(), caiu: false, pingo: None,
            })
        }
    }

    /// A dock mudou de tamanho: a pilula passa a nascer da beirada nova.
    pub fn encostar(&mut self, teto: i32) {
        let sobe = teto - self.area.bottom;
        self.area.top += sobe;
        self.area.bottom += sobe;
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, self.area.left, self.area.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    pub fn mostrar(&mut self, gpu: &Gpu, nivel: f32, mudo: bool) {
        self.alvo = nivel;
        self.mudo = mudo;
        self.resta = FICA;
        if !self.ativo {
            self.ativo = true;
            self.nivel = Mola { x: nivel, v: 0.0 };
            // Aqui embaixo costuma ter janela aberta, nao so papel de parede: fotografa a tela antes de aparecer.
            let a = &self.area;
            if let Some(px) = janela::fotografar(a.left - MARGEM, a.top - MARGEM, self.fundo.tam.0 as i32, self.fundo.tam.1 as i32) {
                gpu.enviar(&self.fundo, &px);
            }
        }
        let numero = (nivel * 100.0).round() as u32;
        if self.escrito != Some((numero, mudo)) {
            self.escrito = Some((numero, mudo));
            self.escrever(gpu, numero, mudo);
        }
    }

    fn centro_y(&self) -> f32 {
        self.sup.tam.1 as f32 - 42.0 * self.esc
    }

    fn escrever(&self, gpu: &Gpu, numero: u32, mudo: bool) {
        let (w, h, e) = (self.sup.tam.0 as i32, self.sup.tam.1 as i32, self.esc);
        let icone = match numero {
            _ if mudo => '\u{E74F}',
            0 => '\u{E992}',
            1..=33 => '\u{E993}',
            34..=66 => '\u{E994}',
            _ => '\u{E995}',
        };
        let (meio, y) = (w as f32 / 2.0, self.centro_y());
        let caixa = |x: f32| RECT {
            left: (x - 26.0 * e) as i32, right: (x + 26.0 * e) as i32,
            top: (y - 20.0 * e) as i32, bottom: (y + 20.0 * e) as i32,
        };
        let px = janela::escrever(w, h, &[
            Texto { texto: icone.to_string(), fonte: w!("Segoe Fluent Icons"), altura: (19.0 * e) as i32, peso: 400, lado: DT_CENTER, tom: 255, caixa: caixa(meio - 116.0 * e) },
            Texto { texto: numero.to_string(), fonte: w!("Segoe UI Variable Display"), altura: (17.0 * e) as i32, peso: 600, lado: DT_CENTER, tom: 255, caixa: caixa(meio + 116.0 * e) },
        ]);
        if let Some(px) = px {
            gpu.enviar(&self.mascara, &px);
        }
    }

    /// Avanca e desenha um quadro. Devolve se ainda ha movimento.
    pub fn quadro(&mut self, gpu: &Gpu, dt: f32, claro: bool, aj: &Ajustes) -> Result<bool> {
        if !self.ativo {
            return Ok(false);
        }
        self.resta -= dt;
        let ficar = self.resta > 0.0;
        let mut vivo = self.nivel.passo(self.alvo, 520.0, 34.0, dt);
        if ficar {
            // Primeiro sobe a gota, depois ela estica.
            (self.volta, self.caiu) = (None, false);
            vivo |= self.sobe.passo(1.0, 420.0, 34.0, dt);
            vivo |= self.abre.passo(if self.sobe.x > 0.55 { 1.0 } else { 0.0 }, 330.0, 24.0, dt);
            vivo |= self.poca.passo(if self.sobe.x < 0.6 { 1.0 } else { 0.0 }, 900.0, 48.0, dt);
        } else {
            // Encolhe e cai no mesmo gesto; ao tocar a barra, a agua balanca.
            vivo = true;
            let (t, abre, sobe) = self.volta.map_or((0.0, self.abre.x, self.sobe.x), |v| (v.0 + dt, v.1, v.2));
            self.volta = Some((t, abre, sobe));
            let (a, s) = volta(t);
            let passo = dt.max(0.001);
            self.abre = Mola { x: abre * a, v: (abre * a - self.abre.x) / passo };
            self.sobe = Mola { x: sobe * s, v: (sobe * s - self.sobe.x) / passo };
            if !self.caiu && self.sobe.x < 0.36 {
                self.caiu = true;
                self.pingo = Some((self.area.left + self.area.right) / 2);
            }
            let alvo = if self.sobe.x < 0.78 && !self.caiu { 1.0 } else { 0.0 };
            self.poca.passo(alvo, if self.caiu { 420.0 } else { 700.0 }, if self.caiu { 13.0 } else { 40.0 }, dt);
        }
        if !ficar && self.sobe.x < 0.01 && self.poca.x.abs() < 0.02 && self.poca.v.abs() < 0.4 {
            self.ativo = false;
            (self.sobe, self.abre, self.poca) = Default::default();
            (self.volta, self.caiu) = (None, false);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            return Ok(false);
        }
        let (w, h, e) = (self.sup.tam.0 as f32, self.sup.tam.1 as f32, self.esc);
        let abre = self.abre.x.max(0.0);
        // Ao correr rapido, a pilula afina um pouco, como liquido puxado.
        let puxa = (self.abre.v.abs() * 0.5 + self.nivel.v.abs() * 0.6).min(3.5) * e;
        let fora = h + 26.0 * e;
        // Caindo, a gota estica na vertical.
        let cai = if ficar { 0.0 } else { (-self.sobe.v * 0.9).clamp(0.0, 5.0) * e };
        let c = Constantes {
            tam: [w, h],
            tex_tam: [self.fundo.tam.0 as f32, self.fundo.tam.1 as f32],
            tex_org: [MARGEM as f32; 2],
            esc: e,
            claro: claro as u8 as f32,
            rato: [0.0, 0.0, 0.0, 1.0],
            onda: [0.0; 4],
            forma: [
                w / 2.0,
                fora + (self.centro_y() - fora) * self.sobe.x,
                (20.0 + 126.0 * abre) * e + puxa - cai * 0.7,
                (20.0 + 6.0 * abre.min(1.0)) * e - puxa + cai,
            ],
            vol: [
                self.nivel.x.clamp(0.0, 1.0),
                ((abre - 0.86) / 0.14).clamp(0.0, 1.0),
                self.poca.x.clamp(0.0, 1.0),
                self.mudo as u8 as f32,
            ],
            ajuste: aj.vetor(0.0),
            ajuste2: aj.vetor2(),
            tinta: aj.tinta(),
            ..Default::default()
        };
        gpu.desenhar(&self.sup, Desenho::Volume, &c, &self.fundo, Some(&self.mascara))?;
        unsafe {
            if !IsWindowVisible(self.hwnd).as_bool() {
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
        Ok(vivo)
    }

    pub fn ativo(&self) -> bool {
        self.ativo
    }

    /// Parada e aberta: da para dormir ate a hora de fechar.
    pub fn espera(&self) -> f32 {
        self.resta.max(0.0)
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn volta_so_desce_e_acelera_na_queda() {
        assert_eq!(volta(0.0), (1.0, 1.0));
        assert_eq!(volta(1.0), (0.0, 0.0));
        let v: Vec<_> = (0..60).map(|i| volta(i as f32 / 60.0)).collect();
        assert!(v.windows(2).all(|p| p[1].0 <= p[0].0 && p[1].1 <= p[0].1));
        let passo = |t: f32| volta(t).1 - volta(t + 0.02).1;
        assert!(passo(CAI + QUEDA - 0.02) > 3.0 * passo(CAI + 0.02));
    }
}
