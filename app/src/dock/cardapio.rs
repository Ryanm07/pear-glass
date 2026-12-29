//! Menu de vidro da dock. O fundo dele e uma foto da tela tirada ao abrir: um menu vive pouco, e outra captura
//! prenderia memoria da placa de video.
use super::{entrada::{Entrada, Gesto}, lado::Lado};
use crate::{
    ajustes::Ajustes,
    gpu::{Constantes, Desenho, Gpu, Peca, Prateleira, Superficie, Textura, Tipo},
    janela::{self, Texto},
    volume::Mola,
};
use windows::{
    Win32::{Foundation::*, Graphics::Gdi::DT_LEFT, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}},
    core::*,
};

// Medidas em pontos.
const LINHA: f32 = 32.0;
const RISCO: f32 = 11.0;
const BORDA: f32 = 6.0;
const RECUO: f32 = 14.0;
const FOLGA: f32 = 3.0;
const CANTO: f32 = 15.0;
const LETRA: f32 = 13.5;
const FONTE: PCWSTR = w!("Segoe UI Variable Text");

/// `None` = risco entre dois grupos.
pub type Opcao = Option<(usize, String)>;

pub struct Cardapio {
    /// O icone que abriu.
    pub dono: String,
    vidro: HWND,
    area: RECT,
    entrada: Entrada,
    sup: Superficie,
    fundo: Textura,
    texto: Textura,
    /// Comeco e fim de cada linha, em pixels do menu.
    linhas: Vec<(f32, f32, Option<usize>)>,
    sobre: Option<usize>,
    frente: HWND,
    abre: Mola,
    fechando: bool,
    suja: bool,
    esc: f32,
}

/// Onde fica cada linha e a altura total, em pontos.
fn dividir(ops: &[Opcao]) -> (Vec<(f32, f32, Option<usize>)>, f32) {
    let mut y = FOLGA + BORDA;
    let v = ops.iter().map(|o| {
        let a = y;
        y += if o.is_some() { LINHA } else { RISCO };
        (a, y, o.as_ref().map(|x| x.0))
    }).collect();
    (v, y + BORDA + FOLGA)
}

impl Cardapio {
    /// `p`: o meio da beirada do menu que olha para a dock, na tela.
    #[allow(clippy::too_many_arguments)]
    pub fn novo(gpu: &Gpu, dono: String, ops: &[Opcao], p: POINT, lado: Lado, mon: RECT, esc: f32) -> Result<Self> {
        let (linhas, alto) = dividir(ops);
        let altura = (LETRA * esc).round() as i32;
        let larga = ops.iter().flatten().map(|o| janela::medir(&o.1, FONTE, altura, 500)).max().unwrap_or(0) as f32 / esc;
        let w = ((larga.max(110.0) + 2.0 * (RECUO + BORDA + FOLGA)) * esc).ceil() as i32;
        let h = (alto * esc).ceil() as i32;
        let (x, y) = match lado {
            Lado::Baixo => (p.x - w / 2, p.y - h),
            Lado::Cima => (p.x - w / 2, p.y),
            Lado::Esquerda => (p.x, p.y - h / 2),
            Lado::Direita => (p.x - w, p.y - h / 2),
        };
        let (x, y) = (x.min(mon.right - w).max(mon.left), y.min(mon.bottom - h).max(mon.top));
        let area = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let fundo = gpu.textura(w as u32, h as u32)?;
        gpu.enviar(&fundo, &janela::fotografar(x, y, w, h).ok_or(E_FAIL)?);
        let texto = gpu.textura_lisa(w as u32, h as u32)?;
        let letras: Vec<Texto> = ops.iter().zip(&linhas).filter_map(|(o, l)| {
            let caixa = RECT { left: ((FOLGA + BORDA + RECUO) * esc) as i32, top: (l.0 * esc) as i32, right: w, bottom: (l.1 * esc) as i32 };
            Some(Texto { texto: o.as_ref()?.1.clone(), fonte: FONTE, altura, peso: 500, lado: DT_LEFT, tom: 255, caixa })
        }).collect();
        gpu.enviar(&texto, &janela::escrever(w, h, &letras).ok_or(E_FAIL)?);
        let mut entrada = Entrada::nova()?;
        let vidro = janela::vidro(area)?;
        let sup = match gpu.superficie(vidro, w as u32, h as u32) {
            Ok(s) => s,
            Err(e) => {
                unsafe {
                    let _ = DestroyWindow(vidro);
                }
                return Err(e);
            }
        };
        entrada.cobrir(Some(area));
        let frente = unsafe {
            // Esquece os toques de antes: o proprio clique que abriu fecharia o menu.
            for k in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_ESCAPE] {
                GetAsyncKeyState(k.0 as i32);
            }
            let _ = ShowWindow(vidro, SW_SHOWNOACTIVATE);
            GetForegroundWindow()
        };
        let linhas = linhas.into_iter().map(|(a, b, n)| (a * esc, b * esc, n)).collect();
        Ok(Self { dono, vidro, area, entrada, sup, fundo, texto, linhas, sobre: None, frente, abre: Mola::default(), fechando: false, suja: true, esc })
    }

    pub fn fechar(&mut self) {
        if !self.fechando {
            self.fechando = true;
            self.entrada.cobrir(None);
        }
    }
    pub fn aberto(&self) -> bool {
        !self.fechando
    }
    pub fn acabou(&self) -> bool {
        self.fechando && self.abre.x < 0.03
    }
    fn em(&self, p: POINT) -> Option<usize> {
        let y = (p.y - self.area.top) as f32;
        self.linhas.iter().position(|l| y >= l.0 && y < l.1 && l.2.is_some()).filter(|_| self.entrada.contem(p))
    }
    /// O que o mouse e o teclado fizeram. Devolve a opcao escolhida.
    pub fn ouvir(&mut self, p: POINT, clicou: bool) -> Option<usize> {
        if self.fechando {
            return None;
        }
        let sobre = self.em(p);
        self.suja |= sobre != self.sobre;
        self.sobre = sobre;
        for (g, q) in self.entrada.gestos() {
            if g == Gesto::Soltou
                && let Some(n) = self.em(q)
            {
                self.fechar();
                return self.linhas[n].2;
            }
        }
        let tocou = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } != 0;
        let fora = !self.entrada.contem(p) && (clicou | tocou(VK_RBUTTON) | tocou(VK_MBUTTON));
        if fora || tocou(VK_ESCAPE) || unsafe { GetForegroundWindow() } != self.frente {
            self.fechar();
        }
        None
    }

    pub fn quadro(&mut self, gpu: &Gpu, dt: f32, claro: bool, aj: &Ajustes, pr: &Prateleira) -> Result<bool> {
        let vivo = self.abre.passo(!self.fechando as u8 as f32, 900.0, 60.0, dt);
        if !vivo && !self.suja {
            return Ok(false);
        }
        self.suja = false;
        let e = self.esc;
        let a = self.abre.x.clamp(0.0, 1.0);
        let (w, h) = (self.sup.tam.0 as f32, self.sup.tam.1 as f32);
        let f = FOLGA * e;
        let mut ilhas = [[0.0f32; 4]; 4];
        ilhas[0] = [w / 2.0, w / 2.0 - f, h / 2.0 - f, h / 2.0];
        let menor = ilhas[0][1].min(ilhas[0][2]);
        // Um pouco mais fosco que a dock: aqui se le texto.
        let proprio = Ajustes { transparencia: aj.transparencia * 0.7, borda: aj.borda * 0.5, ..*aj };
        let [cor, fundura, ..] = proprio.vetor2();
        let k = Constantes {
            tam: [w, h],
            tex_tam: [w, h],
            esc: e,
            claro: claro as u8 as f32,
            rato: [0.0, 0.0, 0.0, 1.0],
            forma: [w / 2.0, h / 2.0, menor, menor],
            vol: [0.0, a, 0.0, 0.0],
            ajuste: proprio.vetor(CANTO * e),
            ajuste2: [cor, fundura, 0.0, 0.6],
            tinta: aj.tinta(),
            ilhas,
            ..Default::default()
        };
        let mut pecas = Vec::with_capacity(self.linhas.len() + 1);
        let lado = f + BORDA * e;
        for (n, l) in self.linhas.iter().enumerate() {
            if l.2.is_none() {
                let y = ((l.0 + l.1) / 2.0).round();
                pecas.push(Peca { onde: [lado + 8.0 * e, y, w - 2.0 * lado - 16.0 * e, e.max(1.0)], tipo: Tipo::Realce(0.0), alfa: a * 0.8 });
            } else if self.sobre == Some(n) {
                pecas.push(Peca { onde: [lado, l.0, w - 2.0 * lado, l.1 - l.0], tipo: Tipo::Realce(9.0 * e), alfa: a });
            }
        }
        pecas.push(Peca { onde: [0.0, 0.0, w, h], tipo: Tipo::Texto, alfa: a });
        gpu.apagar(&self.sup);
        gpu.pintar(&self.sup, Desenho::Soltos, &k, &self.fundo, None, None, None)?;
        gpu.pecas(&self.sup, &pecas, pr, &self.texto, claro as u8 as f32, e)?;
        gpu.mostrar(&self.sup)?;
        Ok(vivo)
    }
}
impl Drop for Cardapio {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.vidro);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn linhas_encostadas_e_risco_sem_acao() {
        let (v, alto) = dividir(&[Some((1, "a".into())), None, Some((2, "b".into()))]);
        assert_eq!(v.iter().map(|l| l.2).collect::<Vec<_>>(), [Some(1), None, Some(2)]);
        assert!(v.windows(2).all(|l| l[0].1 == l[1].0));
        assert_eq!(alto, 2.0 * (LINHA + BORDA + FOLGA) + RISCO);
    }
}
