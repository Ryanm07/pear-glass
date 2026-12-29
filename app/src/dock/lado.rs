//! Em que beirada da tela a dock mora. A conta inteira e feita como se ela estivesse embaixo; so na hora de por na tela
//! (e de ler o ponteiro) os pontos viram para o lado certo.
use windows::Win32::Foundation::RECT;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Lado {
    #[default]
    Baixo,
    Cima,
    Esquerda,
    Direita,
}
use Lado::*;

/// Na ordem em que aparecem nos ajustes e no arquivo.
pub const LADOS: [Lado; 4] = [Baixo, Cima, Esquerda, Direita];

impl Lado {
    pub fn em_pe(self) -> bool {
        matches!(self, Esquerda | Direita)
    }
    /// (largura, altura) da janela vira (comprimento, fundura) da dock, e o contrario.
    pub fn deitar<T>(self, (w, h): (T, T)) -> (T, T) {
        if self.em_pe() { (h, w) } else { (w, h) }
    }
    /// Retangulo da dock deitada (x, y, largura, altura) no lugar dele na janela. `f` = fundura; a beira da tela e y = f.
    pub fn por(self, f: f32, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        match self {
            Baixo => [x, y, w, h],
            Cima => [x, f - y - h, w, h],
            Esquerda => [f - y - h, x, h, w],
            Direita => [y, x, h, w],
        }
    }
    /// Ponto da janela visto pela dock deitada.
    pub fn ler(self, f: f32, (x, y): (f32, f32)) -> (f32, f32) {
        match self {
            Baixo => (x, y),
            Cima => (x, f - y),
            Esquerda => (y, f - x),
            Direita => (y, x),
        }
    }
    /// A faixa desta grossura encostada na beirada.
    pub fn faixa(self, m: &RECT, grossura: i32) -> RECT {
        match self {
            Baixo => RECT { top: (m.bottom - grossura).max(m.top), ..*m },
            Cima => RECT { bottom: (m.top + grossura).min(m.bottom), ..*m },
            Esquerda => RECT { right: (m.left + grossura).min(m.right), ..*m },
            Direita => RECT { left: (m.right - grossura).max(m.left), ..*m },
        }
    }
    /// A janela encosta na beirada `livre` deste lado e avanca por baixo da `faixa`?
    pub fn encosta(self, r: &RECT, livre: &RECT, faixa: &RECT) -> bool {
        let perto = |a: i32, b: i32| (a - b).abs() <= 2;
        match self {
            Baixo => perto(r.bottom, livre.bottom) && r.top < faixa.top,
            Cima => perto(r.top, livre.top) && r.bottom > faixa.bottom,
            Esquerda => perto(r.left, livre.left) && r.right > faixa.right,
            Direita => perto(r.right, livre.right) && r.left < faixa.left,
        }
    }
    /// Comeco e fim do retangulo ao longo da dock.
    pub fn vao(self, r: &RECT) -> (i32, i32) {
        if self.em_pe() { (r.top, r.bottom) } else { (r.left, r.right) }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    const M: RECT = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };

    #[test]
    fn vai_e_volta_em_todos_os_lados() {
        for l in LADOS {
            let (_, f) = l.deitar((300.0, 200.0));
            let r = l.por(f, [40.0, 10.0, 30.0, 20.0]);
            // O meio do retangulo na janela, lido de volta, e o meio dele deitado.
            assert_eq!(l.ler(f, (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)), (55.0, 20.0), "{l:?}");
        }
    }
    #[test]
    fn a_beira_da_dock_e_a_beira_da_tela() {
        for (l, quer) in [(Baixo, [5.0, 90.0]), (Cima, [5.0, 0.0]), (Esquerda, [0.0, 5.0]), (Direita, [90.0, 5.0])] {
            let r = l.por(100.0, [5.0, 90.0, 40.0, 10.0]);
            assert_eq!([r[0], r[1]], quer, "{l:?}");
        }
        assert_eq!(Cima.faixa(&M, 81), RECT { bottom: 81, ..M });
        assert_eq!(Direita.faixa(&M, 81), RECT { left: 2479, ..M });
    }
    #[test]
    fn maximizada_encosta_em_todos_os_lados() {
        let livre = RECT { bottom: 1392, ..M };
        let solta = RECT { left: 100, top: 100, right: 900, bottom: 900 };
        let metade = RECT { right: 1280, ..livre };
        for l in LADOS {
            let f = l.faixa(&M, 81);
            assert!(l.encosta(&livre, &livre, &f) && !l.encosta(&solta, &livre, &f), "{l:?}");
            assert_eq!(l.encosta(&metade, &livre, &f), l != Direita, "{l:?}");
        }
    }
}
