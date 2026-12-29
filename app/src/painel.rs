//! Janela de ajustes, feita do mesmo vidro. Mexeu num controle, a barra muda na hora.
use crate::{
    ajustes::Ajustes,
    dock::{cardapio::{Cardapio, Opcao}, lado::{LADOS, Lado}, teclado},
    gpu::{Constantes, Desenho, Gpu, Prateleira, Superficie, Textura},
    janela::{self, Texto},
    linguas::{LINGUAS, fala},
    volume::Mola,
};
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{DT_CENTER, DT_LEFT, DT_RIGHT, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MonitorFromRect, MonitorFromWindow},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

// Medidas em pixels a 100% de escala.
const L: f32 = 700.0;
const A: f32 = 830.0;
const X0: f32 = 46.0;
const X1: f32 = 374.0;
/// Coluna da cor.
const C0: f32 = 424.0;
const C1: f32 = L - 46.0;
/// Comeco, fim e altura de cada trilho. O 5 e a intensidade da cor, o 6 o menu Iniciar, o 7 o tamanho da dock e o 8 o fosco das pastas e das Configuracoes (os dois na mesma linha do nome).
const TRILHOS: [(f32, f32, f32); 9] = [(X0, X1, 130.0), (X0, X1, 207.0), (X0, X1, 265.0), (X0, X1, 323.0), (X0, X1, 381.0), (C0, C1, 375.0), (X0, X1, 439.0), (510.0, 608.0, 639.0), (130.0, 322.0, 733.0)];
const RODA: (f32, f32, f32) = ((C0 + C1) / 2.0, 220.0, 94.0);
const PERA: (f32, f32) = ((C0 + C1) / 2.0, 427.0);
/// Fim da linha e altura. A 5 e a musica: aparece antes de "Iniciar com o Windows". A 6 e a lupa da dock, a 7 a dock que encolhe, a 8 o idioma na dock, e a 9 o vidro nas pastas.
/// As partes inteiras: a 10 e a dock e a 12 o Pear Glass (o vidro no Windows). A 11 e o efeito genio, a 13 o vidro nas Configuracoes do Windows e a 14 a luz que segue o mouse.
const CHAVES: [(f32, f32); 15] = [(X1, 477.0), (X1, 509.0), (X1, 541.0), (X1, 573.0), (X1, 637.0), (X1, 605.0), (C1, 546.0), (C1, 670.0), (C1, 577.0), (X1, 669.0), (C1, 515.0), (C1, 732.0), (X1, 46.0), (X1, 701.0), (C1, 477.0)];
/// Escolha da posicao: onde os quatro botoes comecam, a altura e a largura de cada um.
const LADO_X: f32 = C1 + 6.0 - 4.0 * LADO_PASSO;
const LADO_Y: f32 = 608.0;
const LADO_PASSO: f32 = 36.0;
/// Em que monitor a dock fica: so aparece para quem tem mais de um.
const ONDE_X: f32 = C1 + 6.0 - 3.0 * ONDE_PASSO;
const ONDE_Y: f32 = 701.0;
const ONDE_PASSO: f32 = 61.0;
const BOTAO_Y: f32 = 779.0;
const BOTAO_X: [f32; 2] = [L / 2.0 - 84.0, L / 2.0 + 84.0];
const BOTAO_MEIO: f32 = 78.0;
const FECHAR: (f32, f32) = (L - 46.0, 46.0);

/// Escolha da lingua, na linha do nome do programa: comeco, fim e altura.
const LINGUA: (f32, f32, f32) = (C0, L - 74.0, 46.0);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Alvo {
    Lingua,
    Trilho(usize),
    Roda,
    Chave(usize),
    /// 0 = dock so no monitor principal, 1 = so nos outros, 2 = em todos.
    Onde(usize),
    Lado(usize),
    Padrao,
    Desfazer,
    Fechar,
}
/// Lugar deste trilho no `ctl` do shader.
fn casa(i: usize) -> usize {
    match i { 0..=4 => i, 5 => 14, 6 => 16, 7 => 22, _ => 27 }
}
/// Indice que o shader usa para o anel de foco.
fn indice(a: Alvo) -> usize {
    match a {
        Alvo::Trilho(i) => casa(i),
        Alvo::Chave(5) => 17,
        Alvo::Chave(6) => 19,
        Alvo::Chave(7) => 24,
        Alvo::Chave(8) => 25,
        Alvo::Chave(9) => 26,
        Alvo::Chave(10) => 18,
        Alvo::Chave(11) => 31,
        Alvo::Chave(12) => 30,
        Alvo::Chave(13) => 32,
        Alvo::Chave(14..) => 33,
        Alvo::Onde(_) => 28,
        Alvo::Lado(_) => 20,
        Alvo::Chave(i) => 5 + i,
        Alvo::Padrao => 10,
        Alvo::Desfazer => 11,
        Alvo::Fechar => 12,
        Alvo::Roda => 13,
        // Sem anel no shader: em foco, o proprio texto muda.
        Alvo::Lingua => 34,
    }
}
/// Ordem do Tab. Os quatro lados sao uma parada so; o monitor tambem.
const ORDEM: [Alvo; 31] = [
    Alvo::Chave(12), Alvo::Trilho(0), Alvo::Trilho(1), Alvo::Trilho(2), Alvo::Trilho(3), Alvo::Trilho(4), Alvo::Trilho(6),
    Alvo::Chave(0), Alvo::Chave(1), Alvo::Chave(2), Alvo::Chave(3), Alvo::Chave(5), Alvo::Chave(4), Alvo::Chave(9), Alvo::Chave(13), Alvo::Trilho(8),
    Alvo::Padrao, Alvo::Desfazer, Alvo::Lingua, Alvo::Fechar, Alvo::Roda, Alvo::Trilho(5), Alvo::Chave(14), Alvo::Chave(10), Alvo::Chave(6), Alvo::Chave(8), Alvo::Lado(0), Alvo::Trilho(7), Alvo::Chave(7), Alvo::Onde(0), Alvo::Chave(11),
];

/// Qual dos tres botoes do monitor vale. Sem dock nenhuma, o que ela usaria.
fn onde_fica(aj: &Ajustes) -> usize {
    match (aj.dock, aj.dock2) { (true, true) => 2, (false, true) => 1, _ => 0 }
}
/// Ainda ha uma barra do Windows a mostra?
fn sobra_barra(aj: &Ajustes, outra: bool) -> bool {
    !aj.dock || outra && !aj.dock2
}

enum Evento {
    Aperta(f32, f32),
    Solta,
    Cancela,
    Move(f32, f32),
    Tecla(u16),
    Fecha,
}
thread_local!(static FILA: RefCell<Vec<Evento>> = const { RefCell::new(Vec::new()) });

/// O que o programa precisa fazer depois de um clique.
#[derive(Default)]
pub struct Pedido {
    pub fechar: bool,
    pub desfazer: bool,
    pub iniciar: Option<bool>,
}

pub struct Painel {
    hwnd: HWND,
    sup: Superficie,
    /// So o pedaco atras da janela, com uma folga para arrastar. O monitor inteiro custava 20 MB, e entre dois, 54.
    pub fundo: Textura,
    pub area: RECT,
    pub vazio: bool,
    pub suja: bool,
    /// Minimizado: ficou sem receber imagem.
    pub dormiu: bool,
    mascara: Textura,
    esc: f32,
    ponteiro: Option<(f32, f32)>,
    preso: Option<Alvo>,
    arrasto: Option<(i32, i32)>,
    foco: Option<usize>,
    chaves: [Mola; 15],
    /// Em que monitores a dock estava antes de ela ser desligada.
    docks: (bool, bool),
    /// Onde esta o destaque da posicao, de 0 a 3.
    lado: Mola,
    /// O mesmo para o monitor da dock, de 0 a 2.
    onde: Mola,
    /// Ha mais de um monitor com barra.
    outra: bool,
    abre: Mola,
    inicia: bool,
    /// A lista de linguas, o pedido de abrir e a que foi escolhida nela.
    lista: Option<(Cardapio, Prateleira)>,
    abrir: bool,
    escolheu: Option<u8>,
    escrito: Option<([u32; 10], String, [bool; 10])>,
}

unsafe extern "system" fn janela_painel(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let xy = || ((l.0 & 0xFFFF) as i16 as f32, (l.0 >> 16 & 0xFFFF) as i16 as f32);
    let e = match m {
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(h) };
            Evento::Aperta(xy().0, xy().1)
        }
        WM_LBUTTONUP => {
            // Antes de largar o mouse, que tambem manda o aviso de baixo.
            FILA.with(|f| f.borrow_mut().push(Evento::Solta));
            let _ = unsafe { ReleaseCapture() };
            return LRESULT(0);
        }
        // Outro programa tomou o mouse com o botao apertado: nao e um clique.
        WM_CAPTURECHANGED => Evento::Cancela,
        WM_MOUSEMOVE => Evento::Move(xy().0, xy().1),
        WM_KEYDOWN => Evento::Tecla(w.0 as u16),
        WM_CLOSE => Evento::Fecha,
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    };
    FILA.with(|f| f.borrow_mut().push(e));
    LRESULT(0)
}

fn escala(esc: f32, largura: i32, altura: i32) -> f32 {
    esc.min(largura as f32 / L).min(altura as f32 / A)
}

/// Folga do fundo de cada lado da janela, e o passo dele: com 4 niveis de desfoque, fora de 8 em 8 a imagem tremeria no arrasto.
const FOLGA: i32 = 64;
const PASSO: i32 = 8;

fn tela_toda() -> RECT {
    let m = |i| unsafe { GetSystemMetrics(i) };
    let (x, y) = (m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN));
    RECT { left: x, top: y, right: x + m(SM_CXVIRTUALSCREEN), bottom: y + m(SM_CYVIRTUALSCREEN) }
}
/// O pedaco da area de trabalho que a janela precisa. O tamanho so depende da janela, e ele nunca sai da tela:
/// a captura nao entrega um pedaco que passe dela.
fn pedaco(j: &RECT, tela: &RECT) -> RECT {
    let eixo = |a: i32, b: i32, de: i32, ate: i32| {
        let n = (b - a + 2 * FOLGA + PASSO - 1) / PASSO * PASSO;
        let n = n.min(ate - de);
        let i = (a - FOLGA - de).div_euclid(PASSO) * PASSO + de;
        let i = i.clamp(de, ate - n);
        (i, i + n)
    };
    let ((left, right), (top, bottom)) = (eixo(j.left, j.right, tela.left, tela.right), eixo(j.top, j.bottom, tela.top, tela.bottom));
    RECT { left, top, right, bottom }
}
/// O pedaco de agora ainda cobre tudo o que a janela mostra dentro da tela.
fn serve(area: &RECT, j: &RECT, tela: &RECT) -> bool {
    let eixo = |a: i32, b: i32, de: i32, ate: i32, x: i32, y: i32| x <= (a - PASSO).max(de).min(ate) && y >= (b + PASSO).min(ate).max(de);
    eixo(j.left, j.right, tela.left, tela.right, area.left, area.right) && eixo(j.top, j.bottom, tela.top, tela.bottom, area.top, area.bottom)
}

/// Em algumas linguas a frase e comprida: a letra diminui um pouco para nao encostar no controle.
fn caber(texto: &str, fonte: PCWSTR, altura: i32, peso: i32, largura: i32) -> i32 {
    // Curta de sobra: nem precisa medir.
    if texto.chars().count() as i32 * altura <= largura {
        return altura;
    }
    (altura * 7 / 10..=altura).rev().find(|a| janela::medir(texto, fonte, *a, peso) <= largura).unwrap_or(altura * 7 / 10)
}

impl Painel {
    /// `onde`: posicao anterior, ou `None` para abrir no centro do monitor da barra.
    pub fn novo(gpu: &Gpu, barra: HWND, icone: HICON, onde: Option<(i32, i32)>, aj: &Ajustes) -> Result<Self> {
        unsafe {
            // So a area livre: em tela pequena ou escala alta a janela encolhe para caber inteira.
            let mon = janela::util(MonitorFromWindow(barra, MONITOR_DEFAULTTONEAREST));
            let esc = escala(janela::escala(barra), mon.right - mon.left, mon.bottom - mon.top);
            let (w, h) = ((L * esc) as i32, (A * esc) as i32);
            // Posicao antiga so vale se ainda cair em algum monitor.
            let onde = onde.filter(|&(x, y)| {
                let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
                !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid()
            });
            let (x, y) = onde.unwrap_or(((mon.left + mon.right - w) / 2, (mon.top + mon.bottom - h) / 2));
            let area = pedaco(&RECT { left: x, top: y, right: x + w, bottom: y + h }, &tela_toda());
            let fundo = gpu.textura((area.right - area.left).max(1) as u32, (area.bottom - area.top).max(1) as u32)?;
            let mascara = gpu.textura(w as u32, h as u32)?;
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let classe = w!("LiquidWindowsPainel");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(janela_painel), hInstance: inst, lpszClassName: classe, hIcon: icone,
                hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default()
            });
            let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW, classe, w!("Pear Glass"),
                WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX, x, y, w, h, None, None, Some(inst), None)?;
            let sup = match gpu.superficie(hwnd, w as u32, h as u32) {
                Ok(s) => s,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            FILA.with(|f| f.borrow_mut().clear());
            let inicia = crate::inicio::ligado();
            let liga = |b: bool| Mola { x: b as u8 as f32, v: 0.0 };
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let outra = crate::barra::nativas().len() > 1;
            Ok(Self {
                hwnd, sup, fundo, area, vazio: true, suja: true, dormiu: false, mascara, esc,
                ponteiro: None, preso: None, arrasto: None, foco: None,
                chaves: [liga(aj.ilhas), liga(aj.janelas), liga(aj.paineis), liga(aj.ao_vivo), liga(inicia), liga(aj.musica), liga(aj.lupa), liga(aj.encolhe), liga(aj.idioma), liga(aj.pastas), liga(aj.alguma_dock(outra)), liga(aj.genio), liga(aj.vidro), liga(aj.configuracoes), liga(aj.luz)],
                docks: (aj.dock, aj.dock2),
                lado: Mola { x: aj.lado as u8 as f32, v: 0.0 },
                onde: Mola { x: onde_fica(aj) as f32, v: 0.0 },
                outra,
                abre: Mola { x: if onde.is_some() { 1.0 } else { 0.0 }, v: 0.0 },
                inicia, lista: None, abrir: false, escolheu: None, escrito: None,
            })
        }
    }

    /// Arrastada para fora do pedaco: ele vai atras dela. A imagem vem da captura que ja existe, na mesma volta do laco.
    pub fn seguir_janela(&mut self, gpu: &Gpu) {
        if !self.visivel() {
            return;
        }
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.hwnd, &mut r) };
        let tela = tela_toda();
        if serve(&self.area, &r, &tela) {
            return;
        }
        let area = pedaco(&r, &tela);
        let tam = ((area.right - area.left).max(1) as u32, (area.bottom - area.top).max(1) as u32);
        // So muda de tamanho se a tela mudar: no arrasto e sempre a mesma textura.
        if tam != self.fundo.tam {
            let Ok(t) = gpu.textura(tam.0, tam.1) else { return };
            self.fundo = t;
        }
        if area != self.area {
            (self.area, self.vazio, self.suja) = (area, true, true);
        }
    }

    fn posicao(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        (r.left, r.top)
    }

    /// Para reabrir depois de refazer a cena. Minimizado nao reabre: o Windows o guarda fora da tela.
    pub fn guardar(&self) -> Option<(i32, i32)> {
        self.visivel().then(|| self.posicao())
    }

    /// A chave mostra o que o Windows gravou de verdade, nao o que foi pedido.
    pub fn conferir_inicio(&mut self) {
        self.inicia = crate::inicio::ligado();
    }

    pub fn trazer(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn visivel(&self) -> bool {
        unsafe { !IsIconic(self.hwnd).as_bool() }
    }

    fn em(x: f32, y: f32) -> Option<Alvo> {
        if (x - FECHAR.0).abs() < 18.0 && (y - FECHAR.1).abs() < 18.0 {
            return Some(Alvo::Fechar);
        }
        if (y - LINGUA.2).abs() < 15.5 && x > LINGUA.0 && x < LINGUA.1 + 6.0 {
            return Some(Alvo::Lingua);
        }
        if (x - RODA.0).hypot(y - RODA.1) < RODA.2 + 8.0 {
            return Some(Alvo::Roda);
        }
        for (i, (a, b, t)) in TRILHOS.iter().enumerate() {
            if (y - t).abs() < 16.0 && x > a - 14.0 && x < b + 14.0 {
                return Some(Alvo::Trilho(i));
            }
        }
        for (i, (fim, c)) in CHAVES.iter().enumerate() {
            // Na linha do nome do programa so a chave responde: o resto serve para arrastar a janela.
            let ini = if i == 12 { X1 - 38.0 } else if *fim == X1 { X0 } else { C0 };
            if (y - c).abs() < 15.5 && x > ini - 8.0 && x < fim + 8.0 {
                return Some(Alvo::Chave(i));
            }
        }
        let n = (x - ONDE_X) / ONDE_PASSO;
        if (y - ONDE_Y).abs() < 15.5 && (0.0..3.0).contains(&n) {
            return Some(Alvo::Onde(n as usize));
        }
        let n = (x - LADO_X) / LADO_PASSO;
        if (y - LADO_Y).abs() < 15.5 && (0.0..4.0).contains(&n) {
            return Some(Alvo::Lado(n as usize));
        }
        if (y - BOTAO_Y).abs() < 18.0 {
            if (x - BOTAO_X[0]).abs() < BOTAO_MEIO {
                return Some(Alvo::Padrao);
            }
            if (x - BOTAO_X[1]).abs() < BOTAO_MEIO {
                return Some(Alvo::Desfazer);
            }
        }
        None
    }

    fn valor(aj: &mut Ajustes, i: usize) -> &mut f32 {
        match i {
            0 => &mut aj.transparencia,
            1 => &mut aj.borda,
            2 => &mut aj.profundidade,
            3 => &mut aj.cor,
            4 => &mut aj.brilho,
            5 => &mut aj.tinta,
            6 => &mut aj.iniciar,
            7 => &mut aj.tamanho,
            _ => &mut aj.fosco_pasta,
        }
    }

    /// Leva o controle segurado para onde o ponteiro esta.
    fn puxar(aj: &mut Ajustes, a: Alvo, x: f32, y: f32) {
        match a {
            Alvo::Trilho(i) => {
                let (a, b, _) = TRILHOS[i];
                *Self::valor(aj, i) = ((x - a) / (b - a)).clamp(0.0, 1.0);
            }
            Alvo::Roda => {
                let (dx, dy) = (x - RODA.0, y - RODA.1);
                aj.viveza = (dx.hypot(dy) / RODA.2).min(1.0);
                // Bem no meio nao ha angulo: fica a cor que estava.
                if aj.viveza > 0.02 {
                    aj.matiz = (dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.0);
                }
                Self::acender(aj);
            }
            _ => {}
        }
    }

    /// Escolher uma cor com a intensidade zerada nao mostraria nada.
    fn acender(aj: &mut Ajustes) {
        if aj.tinta < 0.01 {
            aj.tinta = 0.5;
        }
    }

    fn acionar(&mut self, a: Alvo, aj: &mut Ajustes, p: &mut Pedido) {
        match a {
            Alvo::Trilho(_) | Alvo::Roda => {}
            Alvo::Lingua => self.abrir = true,
            Alvo::Chave(0) => aj.ilhas = !aj.ilhas,
            Alvo::Chave(1) => aj.janelas = !aj.janelas,
            Alvo::Chave(2) => aj.paineis = !aj.paineis,
            Alvo::Chave(3) => aj.ao_vivo = !aj.ao_vivo,
            Alvo::Chave(5) => aj.musica = !aj.musica,
            Alvo::Chave(6) => aj.lupa = !aj.lupa,
            Alvo::Chave(7) => aj.encolhe = !aj.encolhe,
            Alvo::Chave(8) => aj.idioma = !aj.idioma,
            Alvo::Chave(9) => aj.pastas = !aj.pastas,
            Alvo::Chave(10) if aj.alguma_dock(self.outra) => {
                self.docks = (aj.dock, aj.dock2);
                (aj.dock, aj.dock2) = (false, false);
            }
            Alvo::Chave(10) => {
                (aj.dock, aj.dock2) = self.docks;
                aj.dock |= !aj.alguma_dock(self.outra);
            }
            Alvo::Chave(11) => aj.genio = !aj.genio,
            Alvo::Chave(12) => aj.vidro = !aj.vidro,
            Alvo::Chave(13) => aj.configuracoes = !aj.configuracoes,
            Alvo::Chave(14) => aj.luz = !aj.luz,
            Alvo::Onde(_) if !self.outra => {}
            Alvo::Onde(i) => (aj.dock, aj.dock2) = (i != 1, i != 0),
            Alvo::Lado(i) => aj.lado = LADOS[i],
            Alvo::Chave(4..) => {
                p.iniciar = Some(!self.inicia);
            }
            Alvo::Padrao => {
                *aj = Ajustes { vidro: aj.vidro, ao_vivo: aj.ao_vivo, ilhas: aj.ilhas, janelas: aj.janelas, paineis: aj.paineis, musica: aj.musica, dock: aj.dock, dock2: aj.dock2, lupa: aj.lupa, idioma: aj.idioma, lado: aj.lado, tamanho: aj.tamanho, encolhe: aj.encolhe, pastas: aj.pastas, configuracoes: aj.configuracoes, luz: aj.luz, genio: aj.genio, lingua: aj.lingua, ..Default::default() };
            }
            Alvo::Desfazer => p.desfazer = true,
            Alvo::Fechar => p.fechar = true,
        }
    }

    /// A lista de linguas embaixo do nome dela, no mesmo vidro do menu da dock.
    fn nova_lista(&self, gpu: &Gpu, agora: u8) -> Result<(Cardapio, Prateleira)> {
        let nomes = std::iter::once(fala("Automático", "Automatic")).chain(LINGUAS.iter().map(|l| l.2));
        let mut ops: Vec<Opcao> = nomes.enumerate().map(|(i, n)| Some((i, if i == agora as usize { format!("{n}  ✓") } else { n.to_owned() }))).collect();
        ops.insert(1, None);
        let o = self.posicao();
        let p = POINT { x: o.0 + ((LINGUA.1 - 66.0) * self.esc) as i32, y: o.1 + ((LINGUA.2 + 14.0) * self.esc) as i32 };
        let mon = janela::monitor(unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) });
        Ok((Cardapio::novo(gpu, String::new(), &ops, p, Lado::Cima, mon, self.esc)?, gpu.prateleira(4, 1)?))
    }
    fn lista_aberta(&self) -> bool {
        self.lista.as_ref().is_some_and(|l| l.0.aberto())
    }
    fn fechar_lista(&mut self) {
        self.lista.iter_mut().for_each(|l| l.0.fechar());
    }
    /// Abre, desenha e fecha a lista. Se ela falhar a janela continua.
    fn cuidar_lista(&mut self, gpu: &Gpu, dt: f32, claro: bool, aj: &Ajustes, p: POINT, clicou: bool) -> bool {
        if std::mem::take(&mut self.abrir) {
            self.lista = self.nova_lista(gpu, aj.lingua).inspect_err(|e| crate::registrar(&format!("lista de linguas: {e}"))).ok();
            return true;
        }
        let Some((m, pr)) = &mut self.lista else { return false };
        if let Some(n) = m.ouvir(p, clicou) {
            self.escolheu = Some(n as u8);
        }
        let r = m.quadro(gpu, dt, claro, aj, pr);
        if m.acabou() || r.is_err() {
            self.lista = None;
            gpu.liberar();
            return true;
        }
        r.unwrap_or(false) || self.escolheu.is_some()
    }

    /// Aplica o que o usuario fez desde o ultimo quadro.
    pub fn atender(&mut self, aj: &mut Ajustes) -> Pedido {
        let mut p = Pedido::default();
        if let Some(n) = self.escolheu.take() {
            (aj.lingua, self.suja) = (n, true);
        }
        for e in FILA.with(|f| std::mem::take(&mut *f.borrow_mut())) {
            self.suja = true;
            match e {
                // Com a lista aberta o clique so fecha ela.
                Evento::Aperta(..) if self.lista_aberta() => self.fechar_lista(),
                Evento::Aperta(x, y) => {
                    let (x, y) = (x / self.esc, y / self.esc);
                    self.foco = None;
                    self.ponteiro = Some((x, y));
                    self.preso = Self::em(x, y);
                    match self.preso {
                        Some(a @ (Alvo::Trilho(_) | Alvo::Roda)) => Self::puxar(aj, a, x, y),
                        Some(_) => {}
                        None => {
                            let (mut c, o) = (POINT::default(), self.posicao());
                            unsafe {
                                let _ = GetCursorPos(&mut c);
                            }
                            self.arrasto = Some((c.x - o.0, c.y - o.1));
                        }
                    }
                }
                Evento::Move(x, y) => {
                    let (x, y) = (x / self.esc, y / self.esc);
                    self.ponteiro = Some((x, y));
                    if let Some(a @ (Alvo::Trilho(_) | Alvo::Roda)) = self.preso {
                        Self::puxar(aj, a, x, y);
                    } else if let Some((dx, dy)) = self.arrasto {
                        let mut c = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut c);
                            let _ = SetWindowPos(self.hwnd, None, c.x - dx, c.y - dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                        }
                    }
                }
                Evento::Solta => {
                    self.arrasto = None;
                    // So vale se soltar em cima do mesmo controle em que apertou.
                    if let Some(a) = self.preso.take()
                        && self.ponteiro.is_some_and(|(x, y)| Self::em(x, y) == Some(a))
                    {
                        self.acionar(a, aj, &mut p);
                    }
                }
                Evento::Cancela => (self.arrasto, self.preso) = (None, None),
                Evento::Tecla(t) => self.tecla(VIRTUAL_KEY(t), aj, &mut p),
                Evento::Fecha => p.fechar = true,
            }
        }
        p
    }

    fn tecla(&mut self, t: VIRTUAL_KEY, aj: &mut Ajustes, p: &mut Pedido) {
        let n = ORDEM.len();
        match t {
            VK_ESCAPE if self.lista_aberta() => self.fechar_lista(),
            VK_ESCAPE => p.fechar = true,
            VK_TAB => {
                let volta = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let passo = |f: Option<usize>| match f {
                    None => 0,
                    Some(i) if volta => (i + n - 1) % n,
                    Some(i) => (i + 1) % n,
                };
                let mut i = passo(self.foco);
                // Com um monitor so ela nao esta na tela.
                if !self.outra && ORDEM[i] == Alvo::Onde(0) {
                    i = passo(Some(i));
                }
                self.foco = Some(i);
            }
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let i = *self.foco.get_or_insert(0);
                if ORDEM[i] == Alvo::Roda {
                    match t {
                        VK_LEFT => aj.matiz = (aj.matiz - 0.02).rem_euclid(1.0),
                        VK_RIGHT => aj.matiz = (aj.matiz + 0.02).rem_euclid(1.0),
                        VK_UP => aj.viveza = (aj.viveza + 0.05).min(1.0),
                        _ => aj.viveza = (aj.viveza - 0.05).max(0.0),
                    }
                    Self::acender(aj);
                } else if let Alvo::Trilho(i) = ORDEM[i] {
                    let passo = if t == VK_RIGHT || t == VK_UP { 0.05 } else { -0.05 };
                    let v = Self::valor(aj, i);
                    *v = (*v + passo).clamp(0.0, 1.0);
                } else if let Alvo::Onde(_) = ORDEM[i] {
                    let i = onde_fica(aj);
                    self.acionar(Alvo::Onde(if t == VK_RIGHT || t == VK_DOWN { (i + 1).min(2) } else { i.saturating_sub(1) }), aj, p);
                } else if ORDEM[i] == Alvo::Lingua {
                    let n = LINGUAS.len() as u8 + 1;
                    aj.lingua = (aj.lingua + if t == VK_RIGHT || t == VK_DOWN { 1 } else { n - 1 }) % n;
                } else if let Alvo::Lado(_) = ORDEM[i] {
                    let passo = if t == VK_RIGHT || t == VK_DOWN { 1 } else { 3 };
                    aj.lado = LADOS[(aj.lado as usize + passo) % 4];
                }
            }
            VK_SPACE | VK_RETURN => {
                if let Some(i) = self.foco {
                    let a = match ORDEM[i] {
                        Alvo::Lado(_) => Alvo::Lado((aj.lado as usize + 1) % 4),
                        Alvo::Onde(_) => Alvo::Onde((onde_fica(aj) + 1) % 3),
                        a => a,
                    };
                    self.acionar(a, aj, p);
                }
            }
            _ => {}
        }
    }

    /// `escuras`: as janelas do Windows estao no tema escuro; no claro as pastas ficam sem vidro.
    /// `outra`: ha barra do Windows em outro monitor, que continua la com a dock ligada.
    fn escrever(&mut self, gpu: &Gpu, aj: &Ajustes, outra: bool, escuras: bool) {
        let pct = [aj.transparencia, aj.borda, aj.profundidade, aj.cor, aj.brilho, aj.tinta, aj.iniciar, aj.fator(), aj.fosco_pasta, aj.lingua as f32].map(|v| (v * 100.0).round() as u32);
        let [vm, vd, az] = aj.rgb().map(|v| (v * 255.0).round() as u8);
        let nome = if pct[5] == 0 { fala("Sem cor", "No color").to_owned() } else { format!("#{vm:02X}{vd:02X}{az:02X}") };
        // Nos outros lados ela se recolhe, nao encolhe.
        let dock = aj.alguma_dock(outra);
        let encolher = dock && aj.lado == Lado::Baixo;
        // Com um teclado so nao ha idioma para mostrar.
        let idioma = dock && teclado::varios();
        let em_foco = self.foco.is_some_and(|i| ORDEM[i] == Alvo::Lingua);
        let agora = Some((pct, nome.clone(), [aj.dock, aj.dock2, outra, encolher, idioma, escuras, aj.pastas, aj.vidro, aj.configuracoes, em_foco]));
        if self.escrito == agora {
            return;
        }
        self.escrito = agora;
        let e = self.esc;
        let fonte = w!("Segoe UI Variable Text");
        let t = |texto: &str, y: f32, altura: f32, peso: i32, lado, tom: u8, x0: f32, x1: f32| Texto {
            texto: texto.into(), fonte, altura: caber(texto, fonte, (altura * e).round() as i32, peso, ((x1 - x0) * e) as i32), peso, lado, tom,
            caixa: RECT {
                left: (x0 * e) as i32, right: (x1 * e) as i32,
                top: ((y - 14.0) * e) as i32, bottom: ((y + 14.0) * e) as i32,
            },
        };
        // O que so existe com o vidro no Windows fica apagado sem ele.
        let so = |sim: bool| if aj.vidro && sim { 255 } else { 110 };
        let fosca = (aj.pastas || aj.configuracoes) && escuras;
        let mut v = vec![
            t(fala("Cor do vidro", "Glass color"), 103.0, 14.0, 600, DT_LEFT, 255, C0 - 6.0, C1 - 78.0),
            t(&nome, 103.0, 14.0, 600, DT_RIGHT, 215, C0, C1 + 6.0),
            t(&format!("{}{}: {}  ▾", if em_foco { "› " } else { "" }, fala("Idioma", "Language"), if aj.lingua == 0 { fala("Automático", "Automatic") } else { LINGUAS[aj.lingua as usize - 1].2 }), LINGUA.2, 14.0, 500, DT_RIGHT, if em_foco { 255 } else { 215 }, LINGUA.0, LINGUA.1),
            t("Pear Glass", 46.0, 20.0, 600, DT_LEFT, 255, X0 - 6.0, X1),
            t(fala("Barra, volume, Iniciar, painéis e pastas de vidro", "Glass taskbar, volume, Start, panels and folders"), 69.0, 12.0, 400, DT_LEFT, 180, X0 - 6.0, X1),
            t(fala("Fosco", "Frosted"), TRILHOS[0].2 + 25.0, 12.0, 400, DT_LEFT, 180, X0 - 6.0, X1),
            t(fala("Cristal", "Clear"), TRILHOS[0].2 + 25.0, 12.0, 400, DT_RIGHT, 180, X0, X1 + 6.0),
            t(if aj.dock && outra && !aj.dock2 { fala("Ilhas na barra do outro monitor", "Islands on the other monitor") } else { fala("Barra em ilhas", "Taskbar islands") }, CHAVES[0].1, 14.0, 400, DT_LEFT, so(sobra_barra(aj, outra)), X0 - 6.0, X1 - 38.0),
            t(fala("Janelas atrás do vidro", "Windows behind the glass"), CHAVES[1].1, 14.0, 400, DT_LEFT, 255, X0 - 6.0, X1 - 38.0),
            t(fala("Vidro nos painéis", "Glass on system panels"), CHAVES[2].1, 14.0, 400, DT_LEFT, so(true), X0 - 6.0, X1 - 38.0),
            t(fala("Papel de parede ao vivo", "Live wallpaper"), CHAVES[3].1, 14.0, 400, DT_LEFT, 255, X0 - 6.0, X1 - 38.0),
            t(fala("Música na barra", "Music on the taskbar"), CHAVES[5].1, 14.0, 400, DT_LEFT, so(!aj.dock), X0 - 6.0, X1 - 38.0),
            t(fala("Iniciar com o Windows", "Start with Windows"), CHAVES[4].1, 14.0, 400, DT_LEFT, 255, X0 - 6.0, X1 - 38.0),
            t(if escuras { fala("Vidro nas pastas", "Glass on folders") } else { fala("Vidro nas pastas (só no tema escuro)", "Glass on folders (dark theme only)") }, CHAVES[9].1, 14.0, 400, DT_LEFT, so(escuras), X0 - 6.0, X1 - 38.0),
            t(fala("Vidro nas Configurações", "Glass on Settings"), CHAVES[13].1, 14.0, 400, DT_LEFT, so(escuras), X0 - 6.0, X1 - 38.0),
            t(fala("Luz que segue o mouse", "Light follows the mouse"), CHAVES[14].1, 14.0, 400, DT_LEFT, 255, C0 - 6.0, C1 - 38.0),
            t(fala("Fosco", "Frost"), TRILHOS[8].2, 14.0, 400, DT_LEFT, so(fosca), X0 + 14.0, TRILHOS[8].0 - 12.0),
            t(&format!("{}%", pct[8]), TRILHOS[8].2, 14.0, 400, DT_RIGHT, if aj.vidro && fosca { 215 } else { 95 }, X0, X1 + 6.0),
            t("Dock", CHAVES[10].1, 16.0, 600, DT_LEFT, 255, C0 - 6.0, C1 - 38.0),
            t(fala("Efeito gênio ao minimizar", "Genie effect"), CHAVES[11].1, 14.0, 400, DT_LEFT, if dock { 255 } else { 110 }, C0 - 6.0, C1 - 38.0),
            t(fala("Lupa na dock", "Search on the dock"), CHAVES[6].1, 14.0, 400, DT_LEFT, if dock { 255 } else { 110 }, C0 - 6.0, C1 - 38.0),
            t(fala("Idioma do teclado na dock", "Keyboard language"), CHAVES[8].1, 14.0, 400, DT_LEFT, if idioma { 255 } else { 110 }, C0 - 6.0, C1 - 38.0),
            t(fala("Encolher com janela cheia", "Shrink for full windows"), CHAVES[7].1, 14.0, 400, DT_LEFT, if encolher { 255 } else { 110 }, C0 - 6.0, C1 - 38.0),
            t(fala("Tamanho", "Size"), TRILHOS[7].2, 14.0, 400, DT_LEFT, if dock { 255 } else { 110 }, C0 - 6.0, TRILHOS[7].0 - 12.0),
            t(&format!("{}%", pct[7]), TRILHOS[7].2, 14.0, 400, DT_RIGHT, if dock { 215 } else { 95 }, C0, C1 + 6.0),
            t(fala("Posição", "Position"), LADO_Y, 14.0, 400, DT_LEFT, if dock { 255 } else { 110 }, C0 - 6.0, LADO_X - 4.0),
            t(fala("Voltar ao padrão", "Reset to default"), BOTAO_Y, 14.0, 500, DT_CENTER, 255, BOTAO_X[0] - 70.0, BOTAO_X[0] + 70.0),
            t(fala("Desfazer e sair", "Undo and quit"), BOTAO_Y, 14.0, 500, DT_CENTER, 255, BOTAO_X[1] - 70.0, BOTAO_X[1] + 70.0),
        ];
        if outra {
            v.push(t(fala("Monitor", "Monitor"), ONDE_Y, 14.0, 400, DT_LEFT, if dock { 255 } else { 110 }, C0 - 6.0, ONDE_X));
            for (i, nome) in [fala("Principal", "Main"), fala("Outro", "Other"), fala("Os dois", "Both")].iter().enumerate() {
                let x = ONDE_X + i as f32 * ONDE_PASSO;
                v.push(t(nome, ONDE_Y, 12.0, 600, DT_CENTER, if !dock { 110 } else if onde_fica(aj) == i { 255 } else { 200 }, x, x + ONDE_PASSO));
            }
        }
        for (i, nome) in [fala("Transparência", "Transparency"), fala("Curva da borda", "Edge curve"), fala("Profundidade", "Depth"), fala("Cores vivas", "Vivid colors"),
            fala("Brilho", "Shine"), fala("Intensidade", "Intensity"), fala("Transparência do menu Iniciar", "Start menu transparency")].iter().enumerate() {
            let peso = if i == 0 { 600 } else { 400 };
            let (claro, fraco) = if i == 6 && !aj.vidro { (110, 95) } else { (255, 215) };
            let (x0, x1, y) = TRILHOS[i];
            v.push(t(nome, y - 27.0, 14.0, peso, DT_LEFT, claro, x0 - 6.0, x1 - 44.0));
            v.push(t(&format!("{}%", pct[i]), y - 27.0, 14.0, peso, DT_RIGHT, fraco, x0, x1 + 6.0));
        }
        if let Some(px) = janela::escrever(self.sup.tam.0 as i32, self.sup.tam.1 as i32, &v) {
            gpu.enviar(&self.mascara, &px);
        }
    }

    /// Desenha se algo mudou. Devolve se ainda ha movimento.
    #[allow(clippy::too_many_arguments)]
    pub fn quadro(&mut self, gpu: &Gpu, dt: f32, aj: &Ajustes, claro: bool, escuras: bool, cursor: POINT, clicou: bool) -> Result<bool> {
        if !self.visivel() {
            self.lista = None;
        }
        let o = self.posicao();
        let (cx, cy) = (cursor.x - o.0, cursor.y - o.1);
        let fora = cx < 0 || cy < 0 || cx >= self.sup.tam.0 as i32 || cy >= self.sup.tam.1 as i32;
        if fora && self.preso.is_none() && self.ponteiro.take().is_some() {
            self.suja = true;
        }
        let lista = self.cuidar_lista(gpu, dt, claro, aj, cursor, clicou);
        let mut vivo = self.abre.passo(1.0, 300.0, 24.0, dt);
        vivo |= self.chaves[0].passo(aj.ilhas as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[1].passo(aj.janelas as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[2].passo(aj.paineis as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[3].passo(aj.ao_vivo as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[4].passo(self.inicia as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[5].passo(aj.musica as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[10].passo(aj.alguma_dock(self.outra) as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[11].passo(aj.genio as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[12].passo(aj.vidro as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.onde.passo(onde_fica(aj) as f32, 420.0, 36.0, dt);
        vivo |= self.chaves[6].passo(aj.lupa as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[7].passo(aj.encolhe as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[8].passo(aj.idioma as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[9].passo(aj.pastas as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[13].passo(aj.configuracoes as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.chaves[14].passo(aj.luz as u8 as f32, 480.0, 34.0, dt);
        vivo |= self.lado.passo(aj.lado as u8 as f32, 420.0, 36.0, dt);
        if !(self.suja || vivo) || !self.visivel() {
            return Ok(lista);
        }
        self.suja = false;
        let outra = crate::barra::nativas().len() > 1;
        self.outra = outra;
        let dock = aj.alguma_dock(outra);
        self.escrever(gpu, aj, outra, escuras);
        let e = self.esc;
        let sobre = self.preso.or(self.ponteiro.and_then(|(x, y)| Self::em(x, y)));
        let acende = |a: Alvo| if self.preso == Some(a) { 1.0 } else if sobre == Some(a) { 0.5 } else { 0.0 };
        let mut ctl = [[0.0f32; 4]; 34];
        for (i, v) in [aj.transparencia, aj.borda, aj.profundidade, aj.cor, aj.brilho, aj.tinta, aj.iniciar, aj.tamanho, aj.fosco_pasta].into_iter().enumerate() {
            let (x0, x1, y) = TRILHOS[i];
            ctl[casa(i)] = [x0 * e, y * e, x1 * e, v];
        }
        for i in 0..CHAVES.len() {
            ctl[indice(Alvo::Chave(i))] = [(CHAVES[i].0 - 16.0) * e, CHAVES[i].1 * e, self.chaves[i].x, acende(Alvo::Chave(i))];
        }
        let perto = if let Some(Alvo::Lado(i)) = sobre { i as f32 } else { -9.0 };
        ctl[20] = [LADO_X * e, LADO_Y * e, LADO_PASSO * e, self.lado.x];
        let vale = |sim: bool| if sim { 1.0 } else { 0.4 };
        ctl[23][1] = vale(dock && aj.lado == Lado::Baixo);
        ctl[23][2] = vale(dock && teclado::varios());
        ctl[23][3] = vale(aj.vidro && (aj.pastas || aj.configuracoes) && escuras);
        ctl[21] = [perto, vale(dock), vale(aj.vidro && sobra_barra(aj, outra)), vale(aj.vidro && !aj.dock)];
        ctl[28] = [ONDE_X * e, ONDE_Y * e, ONDE_PASSO * e, self.onde.x];
        ctl[29] = [if let Some(Alvo::Onde(i)) = sobre { i as f32 } else { -9.0 }, if outra { vale(dock) } else { 0.0 }, vale(aj.vidro), vale(aj.vidro && escuras)];
        ctl[10] = [BOTAO_X[0] * e, BOTAO_Y * e, BOTAO_MEIO * e, acende(Alvo::Padrao)];
        ctl[11] = [BOTAO_X[1] * e, BOTAO_Y * e, BOTAO_MEIO * e, acende(Alvo::Desfazer)];
        ctl[12] = [FECHAR.0 * e, FECHAR.1 * e, acende(Alvo::Fechar), self.foco.map_or(-1.0, |i| indice(ORDEM[i]) as f32)];
        ctl[13] = [RODA.0 * e, RODA.1 * e, RODA.2 * e, acende(Alvo::Roda)];
        let (sen, cos) = (aj.matiz * std::f32::consts::TAU).sin_cos();
        let longe = aj.viveza * RODA.2;
        ctl[15] = [(RODA.0 + cos * longe) * e, (RODA.1 + sen * longe) * e, PERA.0 * e, PERA.1 * e];
        let (w, h) = (self.sup.tam.0 as f32, self.sup.tam.1 as f32);
        let k = 0.94 + 0.06 * self.abre.x;
        let trilho = match sobre {
            Some(Alvo::Trilho(i)) => i as f32,
            _ => -1.0,
        };
        // O painel acompanha o ajuste inteiro, mas para antes do cristal total: o texto dele precisa continuar legivel.
        let proprio = Ajustes { transparencia: aj.transparencia * 0.7, ..*aj };
        let c = Constantes {
            tam: [w, h],
            tex_tam: [self.fundo.tam.0 as f32, self.fundo.tam.1 as f32],
            tex_org: [(o.0 - self.area.left) as f32, (o.1 - self.area.top) as f32],
            esc: e,
            claro: claro as u8 as f32,
            rato: [0.0, 0.0, 0.0, 1.0],
            forma: [w / 2.0, h / 2.0, (w / 2.0 - 12.0 * e) * k, (h / 2.0 - 12.0 * e) * k],
            vol: [trilho, ((self.abre.x - 0.5) * 2.0).clamp(0.0, 1.0), 0.0, 0.0],
            ajuste: proprio.vetor(34.0 * e),
            ajuste2: aj.vetor2(),
            tinta: aj.tinta(),
            ctl: std::array::from_fn(|i| ctl[i]),
            mais: [ctl[32], ctl[33]],
            ..Default::default()
        };
        gpu.desenhar(&self.sup, Desenho::Painel, &c, &self.fundo, Some(&self.mascara))?;
        Ok(vivo || lista)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cada_controle_responde_no_seu_lugar() {
        for (i, (fim, y)) in CHAVES.iter().enumerate() {
            assert_eq!(Painel::em(fim - 16.0, *y), Some(Alvo::Chave(i)));
        }
        for i in 0..4 {
            assert_eq!(Painel::em(LADO_X + (i as f32 + 0.5) * LADO_PASSO, LADO_Y), Some(Alvo::Lado(i)));
        }
        assert_eq!((Painel::em(LINGUA.1 - 10.0, LINGUA.2), Painel::em(FECHAR.0, FECHAR.1)), (Some(Alvo::Lingua), Some(Alvo::Fechar)));
        // Pelo nome do programa se arrasta a janela.
        assert_eq!(Painel::em(X0 + 40.0, 46.0), None);
        for i in 0..3 {
            assert_eq!(Painel::em(ONDE_X + (i as f32 + 0.5) * ONDE_PASSO, ONDE_Y), Some(Alvo::Onde(i)));
        }
        for (i, (a, b, y)) in TRILHOS.iter().enumerate() {
            assert_eq!((Painel::em(*a, *y), Painel::em(*b, *y)), (Some(Alvo::Trilho(i)), Some(Alvo::Trilho(i))));
        }
        // Cada um com a sua casa no shader.
        let mut v: Vec<_> = ORDEM.iter().map(|a| indice(*a)).collect();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), ORDEM.len());
    }
    #[test]
    fn o_fundo_acompanha_a_janela_sem_sair_da_tela() {
        let tela = RECT { left: -1440, top: 0, right: 2560, bottom: 2560 };
        let j = |x: i32, y: i32| RECT { left: x, top: y, right: x + 700, bottom: y + A as i32 };
        let a = pedaco(&j(930, 307), &tela);
        let tam = (a.right - a.left, a.bottom - a.top);
        assert!(tam.0 <= 840 && tam.1 <= 960, "{tam:?}");
        assert!(serve(&a, &j(930, 307), &tela) && serve(&a, &j(960, 330), &tela));
        assert!(!serve(&a, &j(1100, 307), &tela) && !serve(&a, &j(930, 100), &tela));
        // Meio para fora de cada lado, entre os dois monitores e nos cantos: mesma textura, dentro da tela e servindo.
        for (x, y) in [(-1700, 500), (2300, 400), (900, -300), (0, 2300), (-350, 600), (-1440, 0), (1860, 1783), (2559, 2559), (-2139, -776)] {
            let n = pedaco(&j(x, y), &tela);
            assert_eq!((n.right - n.left, n.bottom - n.top), tam);
            assert!(n.left >= tela.left && n.top >= tela.top && n.right <= tela.right && n.bottom <= tela.bottom, "{n:?}");
            assert!(serve(&n, &j(x, y), &tela), "{x} {y} {n:?}");
            assert_eq!(((n.left - tela.left) % PASSO, (n.top - tela.top) % PASSO), (0, 0));
        }
        // Tela menor que a janela com folga.
        let p = RECT { left: 0, top: 0, right: 800, bottom: 800 };
        assert!(pedaco(&j(50, 20), &p) == p && serve(&p, &j(50, 20), &p));
    }
    #[test]
    fn a_escolha_do_monitor_so_mexe_no_que_diz() {
        let base = Ajustes::default();
        for (dock, dock2, onde) in [(false, false, 0), (true, false, 0), (false, true, 1), (true, true, 2)] {
            assert_eq!(onde_fica(&Ajustes { dock, dock2, ..base }), onde);
        }
        // Com o segundo monitor desligado, a dock que era so dele nao conta.
        let so_no_outro = Ajustes { dock2: true, ..base };
        assert!(so_no_outro.alguma_dock(true) && !so_no_outro.alguma_dock(false));
        assert!(sobra_barra(&so_no_outro, true) && !sobra_barra(&Ajustes { dock: true, ..base }, false));
        assert!(sobra_barra(&Ajustes { dock: true, ..base }, true) && !sobra_barra(&Ajustes { dock: true, dock2: true, ..base }, true));
    }
    #[test]
    fn janela_cabe_em_notebook() {
        for (e, w, h) in [(1.0, 1366, 720), (1.25, 1366, 708), (1.5, 1920, 1008), (2.0, 2560, 1344)] {
            let n = escala(e, w, h);
            assert!((A * n) as i32 <= h && (L * n) as i32 <= w && n > 0.85, "{e} {n}");
        }
        assert_eq!(escala(1.0, 2560, 1392), 1.0);
    }
}

impl Drop for Painel {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
