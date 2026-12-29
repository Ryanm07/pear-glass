//! Relogio, internet e som da dock: o que a barra do Windows mostrava no canto, em dois icones de vidro.
use super::teclado::{self, Teclado};
use crate::{janela::{self, Texto}, linguas::fala};
use windows::{
    Win32::{
        Foundation::*,
        Globalization::*,
        Graphics::Gdi::{DT_CENTER, DT_LEFT},
        NetworkManagement::{IpHelper::*, Ndis::*},
    },
    core::*,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rede {
    Cabo,
    SemFio,
    Nada,
}

/// Tudo que muda o desenho ou o nome dos dois icones.
#[derive(Clone, PartialEq, Debug)]
pub struct Estado {
    pub hora: String,
    pub dia: String,
    pub data: String,
    pub rede: Rede,
    /// Volume de 0 a 100 e se esta mudo. Sem saida de som fica vazio.
    pub som: Option<(u8, bool)>,
    /// Fica vazio com um teclado so.
    pub teclado: Option<Teclado>,
    pub claro: bool,
}

impl Estado {
    pub fn agora(som: Option<(f32, bool)>, claro: bool) -> Self {
        let dia = data(w!("d MMM"), ENUM_DATE_FORMATS_FLAGS(0)).replace('.', "");
        Self { hora: hora(), dia, data: data(PCWSTR::null(), DATE_LONGDATE), rede: rede(), som: som.map(|(n, m)| ((n * 100.0).round() as u8, m)), teclado: teclado::atual(), claro }
    }
    pub fn nome_do_sistema(&self) -> String {
        let r = match self.rede {
            Rede::Cabo => fala("Internet por cabo", "Wired internet"),
            Rede::SemFio => "Wi-Fi",
            Rede::Nada => fala("Sem internet", "No internet"),
        };
        match self.som {
            Some((_, true)) => format!("{r}, {}", fala("sem som", "muted")),
            Some((n, _)) => format!("{r}, {} {n}%", fala("volume", "volume")),
            None => r.to_owned(),
        }
    }
    /// O relogio ocupa dois lugares: vem em duas metades quadradas, uma depois da outra. Na dock em pe, a hora fica em cima dos minutos.
    pub fn relogio(&self, n: u32, em_pe: bool) -> Vec<u8> {
        let k = n as f32 / 80.0;
        let (w, h) = if em_pe { (n, 2 * n) } else { (2 * n, n) };
        let linha = |t: &str, meio: f32, altura: f32, peso, tom| Texto {
            texto: t.to_owned(), fonte: w!("Segoe UI Variable Display"), altura: (altura * k).round() as i32, peso, lado: DT_CENTER, tom,
            caixa: RECT { left: 0, top: ((meio - 40.0) * k) as i32, right: w as i32, bottom: ((meio + 40.0) * k) as i32 },
        };
        let textos = match self.hora.split_once(':').filter(|_| em_pe) {
            Some((a, b)) => vec![linha(a, 35.0, 52.0, 600, 255), linha(b, 82.0, 52.0, 600, 255), linha(&self.dia, 127.0, 22.0, 600, 225)],
            None => vec![linha(&self.hora, 29.0, if self.hora.chars().count() > 5 { 36.0 } else { 55.0 }, 600, 255), linha(&self.dia, 63.0, 24.0, 600, 235)],
        };
        let px = placa(w, h, self.claro, &textos);
        if em_pe {
            return px;
        }
        let linhas = || px.chunks_exact(w as usize * 4);
        let meia = n as usize * 4;
        linhas().flat_map(|l| &l[..meia]).chain(linhas().flat_map(|l| &l[meia..])).copied().collect()
    }
    pub fn idioma(&self, n: u32) -> Vec<u8> {
        let (a, b) = self.teclado.as_ref().map_or(("", ""), |t| (&t.lingua, &t.tipo));
        self.duas_linhas(n, a, 27.0, b)
    }
    fn duas_linhas(&self, n: u32, cima: &str, altura: f32, baixo: &str) -> Vec<u8> {
        let k = n as f32 / 80.0;
        let linha = |t: &str, topo: f32, fundo: f32, altura: f32, peso, tom| Texto {
            texto: t.to_owned(), fonte: w!("Segoe UI Variable Display"), altura: (altura * k).round() as i32, peso, lado: DT_CENTER, tom,
            caixa: RECT { left: 0, top: (topo * k) as i32, right: n as i32, bottom: (fundo * k) as i32 },
        };
        placa(n, n, self.claro, &[linha(cima, 12.0, 48.0, altura, 600, 255), linha(baixo, 45.0, 68.0, 17.0, 500, 200)])
    }
    pub fn sistema(&self, n: u32) -> Vec<u8> {
        let k = n as f32 / 80.0;
        let sinal = |c: char, esq: f32, tom| Texto {
            texto: c.to_string(), fonte: w!("Segoe Fluent Icons"), altura: (29.0 * k).round() as i32, peso: 400, lado: DT_LEFT, tom,
            caixa: RECT { left: (esq * k) as i32, top: 0, right: n as i32, bottom: n as i32 },
        };
        let rede = match self.rede {
            Rede::Cabo => '\u{E839}',
            Rede::SemFio => '\u{E701}',
            Rede::Nada => '\u{F384}',
        };
        let som = match self.som {
            None | Some((_, true)) => '\u{E74F}',
            Some((0, _)) => '\u{E992}',
            Some((1..=33, _)) => '\u{E993}',
            Some((34..=66, _)) => '\u{E994}',
            _ => '\u{E995}',
        };
        placa(n, n, self.claro, &[sinal(rede, 9.0, 255), sinal(som, 43.0, 255)])
    }
}

/// Plaquinha translucida com o texto por cima, em BGRA pre-multiplicado.
fn placa(w: u32, h: u32, claro: bool, textos: &[Texto]) -> Vec<u8> {
    let letras = janela::escrever(w as i32, h as i32, textos).unwrap_or_else(|| vec![0; (w * h * 4) as usize]);
    let n = w.min(h);
    let (meio_w, meio_h) = (w as f32 / n as f32, h as f32 / n as f32);
    let (chao, tinta) = if claro { ((0.0, 0.09), 0.10) } else { ((1.0, 0.15), 1.0) };
    let um = 2.0 / n as f32;
    letras.chunks_exact(4).enumerate().flat_map(|(i, p)| {
        let (x, y) = ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
        let (u, v) = (x * um - meio_w, y * um - meio_h);
        let d = super::fixos::caixa(u, v, meio_w, meio_h, 0.45);
        // Um fio mais claro na beirada, como no vidro.
        let fio = (1.0 - (d + um * 1.2).abs() / (um * 1.2)).clamp(0.0, 1.0) * 0.16;
        let fundo = (chao.1 + fio) * super::fixos::cobre(d, um);
        let a = p[0] as f32 / 255.0;
        let alfa = a + fundo * (1.0 - a);
        let c = tinta * a + chao.0 * fundo * (1.0 - a);
        [c, c, c, alfa].map(|k| (k * 255.0).round() as u8)
    }).collect()
}

fn hora() -> String {
    let mut v = [0u16; 32];
    let n = unsafe { GetTimeFormatEx(None, TIME_FORMAT_FLAGS(TIME_NOSECONDS.0 | TIME_NOTIMEMARKER.0), None, None, Some(&mut v)) };
    String::from_utf16_lossy(&v[..(n as usize).saturating_sub(1)]).trim().to_owned()
}
fn data(formato: PCWSTR, f: ENUM_DATE_FORMATS_FLAGS) -> String {
    let mut v = [0u16; 96];
    let n = unsafe { GetDateFormatEx(None, f, None, formato, Some(&mut v), None) };
    String::from_utf16_lossy(&v[..(n as usize).saturating_sub(1)])
}

/// A placa de rede de verdade que esta ligada. VPN e redes virtuais ficam de fora.
fn rede() -> Rede {
    unsafe {
        let mut t = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return Rede::Nada;
        }
        let linhas = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let mut r = Rede::Nada;
        for l in linhas {
            let fisica = l.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            if fisica && l.OperStatus == IfOperStatusUp && l.MediaConnectState == MediaConnectStateConnected {
                match l.Type {
                    // Com os dois ligados o Windows usa o cabo.
                    IF_TYPE_ETHERNET_CSMACD => r = Rede::Cabo,
                    IF_TYPE_IEEE80211 if r == Rede::Nada => r = Rede::SemFio,
                    _ => {}
                }
            }
        }
        FreeMibTable(t as _);
        r
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    fn um() -> Estado {
        Estado { hora: "17:34".into(), dia: "28 dez".into(), data: "hoje".into(), rede: Rede::Cabo, som: Some((42, false)), teclado: teclado::lista().pop(), claro: false }
    }
    #[test]
    fn placas_inteiras_e_pre_multiplicadas() {
        for claro in [false, true] {
            let e = Estado { claro, ..um() };
            for (px, lugares) in [(e.relogio(80, false), 2), (e.relogio(80, true), 2), (e.sistema(80), 1), (e.idioma(80), 1)] {
                assert_eq!(px.len(), 80 * 80 * 4 * lugares);
                assert_eq!(px[3], 0);
                assert!(px.chunks_exact(4).all(|p| p[0] <= p[3]));
                assert!(px.chunks_exact(4).any(|p| p[3] > 240), "sem letra");
            }
        }
    }
    #[test]
    fn nome_conta_internet_e_volume() {
        assert!(um().nome_do_sistema().ends_with("volume 42%"));
        assert!(!Estado { som: Some((42, true)), ..um() }.nome_do_sistema().contains("42"));
    }
    #[test]
    fn le_a_hora_do_windows() {
        let e = Estado::agora(Some((0.5, false)), false);
        assert!(e.hora.contains(':') && !e.dia.is_empty() && e.data.len() > e.dia.len(), "{e:?}");
    }
}
