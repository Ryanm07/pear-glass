//! Vidro por baixo dos paineis do proprio Windows: internet e som, calendario e avisos, teclado, icones escondidos.
//! Os paineis continuam sendo os originais; a DLL so tira o fundo deles e conta onde estao.
use crate::{
    ajustes::Ajustes,
    atras::Atras,
    freio::Freio,
    gpu::{Constantes, Desenho, Gpu, Superficie, Textura},
    janela,
    registrar, tap::{self, Hospede},
    toque::Toque,
    volume::Mola,
};
use std::{cell::{Cell, RefCell}, sync::mpsc::{Receiver, channel}, thread, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromRect, MonitorFromWindow}},
        UI::{Accessibility::*, Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LWIN, VK_RBUTTON, VK_RWIN}, WindowsAndMessaging::*},
    },
    core::*,
};

/// Largura da faixa direita da tela onde os paineis abrem, em 96 dpi.
const LARGURA: f32 = 480.0;
/// O vidro passa um pouco do painel, e e nessa beirada que a luz entorta.
const BEIRA: f32 = 7.0;
const CANTO: f32 = 24.0;
/// Quanto a beirada pode ceder balancando, em 96 dpi.
const CEDE: f32 = 13.0;
const FORMAS: usize = 4;
/// Miniaturas e dicas: faixa logo acima da barra, com vidro menor.
const ALTURA: f32 = 300.0;
const BEIRA_PREVIA: f32 = 3.0;
const CANTO_PREVIA: f32 = 13.0;
const MINIATURA: u32 = 1;
const DICA: u32 = 2;
const INICIO: u32 = 3;
const BUSCA: u32 = 4;
const MENU: u32 = 5;
const LISTA: u32 = 6;
const PASTA: u32 = 7;
const CASA_INICIAR: usize = 3;
const CASA_BUSCA: usize = 4;
/// Ela nao tem vidro nosso por baixo: a DLL troca o fundo la dentro (tap/src/configuracoes.rs).
const CONFIGURACOES: &str = "SystemSettings.exe";
/// No menu Iniciar os dois blocos ficam quase encostados.
const BEIRA_INICIAR: f32 = 2.0;
/// Folga em volta do menu, para a lente ter o que puxar.
const FOLGA: f32 = 48.0;

/// Folga em volta dos menus do botao direito, e a area reservada em volta do ponteiro antes de o menu aparecer.
const FOLGA_MENU: f32 = 24.0;
const PALPITE: (f32, f32) = (360.0, 620.0);
/// Nas pastas a area ja nasce com lugar para o submenu, dos dois lados.
const LADO_PASTA: f32 = 640.0;
/// Sombra na janela de um menu ou dica: quanto sobra em cima, e o maximo que pode sobrar ao todo.
const TOPO_DICA: f32 = 1.0;
const TOPO_MENU: f32 = 2.0;
const SOBRA: f32 = 64.0;

/// O menu Iniciar desce em 167 ms, e nesse tempo o processo dele nao responde: a descida e calculada aqui.
const DESCIDA: f32 = 0.167;
/// Depois disto, se ele continuar aberto, nao era um fechamento.
const DESISTE: f32 = 0.26;
/// Fechado, o painel ainda guarda o fundo por este tempo, para quem abre e fecha seguido.
const GUARDA: Duration = Duration::from_secs(4);
/// Sem imagem nenhuma ate aqui, desenha assim mesmo: so a cor e melhor que painel sem fundo.
const SEM_IMAGEM: Duration = Duration::from_millis(400);
/// Quanto da descida ja passou, de 0 a 1: parte devagar e sai acelerando.
fn descida(t: f32) -> f32 {
    let s = 1.0 - (1.0 - (t / DESCIDA).clamp(0.0, 1.0)).cbrt();
    s * s * (3.0 - 2.0 * s)
}

/// Cada faixa de vidro cuida de uns tipos de janela do Windows.
#[derive(Clone, Copy, PartialEq)]
pub enum Faixa { Paineis, Previa, Iniciar, Menus }
impl Faixa {
    fn de(tipo: u32) -> Self {
        match tipo {
            MINIATURA | DICA => Self::Previa,
            INICIO | BUSCA => Self::Iniciar,
            MENU | LISTA | PASTA => Self::Menus,
            _ => Self::Paineis,
        }
    }
}

thread_local! {
    /// Algum painel apareceu ou sumiu, e os processos que deram sinal de vida.
    static MEXEU: Cell<bool> = const { Cell::new(true) };
    /// Trocou a janela da frente: e quando um painel aberto comeca a fechar.
    static FRENTE: Cell<bool> = const { Cell::new(false) };
    static ACORDARAM: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

/// Um processo do Windows que mostra paineis.
struct Casa {
    nome: &'static str,
    hospede: Option<Hospede>,
    chegando: Option<Receiver<Result<Hospede>>>,
    ganchos: Vec<HWINEVENTHOOK>,
    pid: u32,
    tentar: Option<Instant>,
    /// O processo acabou de dar sinal de vida: tenta varias vezes seguidas ate aqui.
    insistir: Option<Instant>,
    /// Ja recusou uma vez: so tenta de novo quando acordar.
    recusou: bool,
    /// Ja trocou uma conexao surda neste processo: nao fica trocando para sempre.
    refez: bool,
    /// Conexoes vazias trocadas neste processo, e a ultima.
    vazias: (u32, Option<Instant>),
    /// Ate quando vale trocar uma conexao vazia: ele acabou de mostrar alguma coisa.
    mostrou: Option<Instant>,
    erro: String,
    freio: Freio,
    /// Caiu demais com o vidro ligado: fica com o visual do Windows ate o programa ser reaberto.
    desistiu: bool,
}
pub struct Casas {
    casas: [Casa; 6],
    registro: String,
    /// Na tela agora: (janela, processo, tipo).
    abertas: Vec<(isize, usize, u32)>,
    olhou: Option<Instant>,
    cor: [f32; 5],
    /// Cor e fosco da janela de Configuracoes; `None` = como o Windows a fez.
    fundo: Option<(u32, f32)>,
    frente: HWINEVENTHOOK,
    /// Trocou a janela da frente nesta volta.
    trocou: bool,
    /// Janelinha na tela que o Windows ainda nao mediu, e desde quando.
    duvida: Cell<Option<(isize, Instant)>>,
}

unsafe extern "system" fn avisou(_: HWINEVENTHOOK, evento: u32, h: HWND, objeto: i32, _: i32, _: u32, _: u32) {
    if objeto == OBJID_WINDOW.0 {
        MEXEU.with(|m| m.set(true));
        if evento == EVENT_SYSTEM_FOREGROUND {
            FRENTE.with(|m| m.set(true));
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        // O Explorer avisa o tempo todo; quem ja tem conexao ignora este recado.
        if pid != 0 {
            ACORDARAM.with(|v| {
                let mut v = v.borrow_mut();
                if !v.contains(&pid) {
                    v.push(pid);
                }
            });
        }
    }
}

/// A janela da frente e de um aplicativo do Windows, como a de Configuracoes?
fn moldura_de_app() -> bool {
    let mut c = [0u16; 32];
    let n = unsafe { GetClassNameW(GetForegroundWindow(), &mut c) } as usize;
    String::from_utf16_lossy(&c[..n]) == "ApplicationFrameWindow"
}

impl Casa {
    fn sair(&mut self) {
        self.hospede = None;
        for g in self.ganchos.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(g);
            }
        }
    }
}
impl Casas {
    pub fn nova(registro: &str) -> Self {
        let casa = |nome| Casa { nome, hospede: None, chegando: None, ganchos: Vec::new(), pid: 0, tentar: None, insistir: None, recusou: false, refez: false, vazias: (0, None), mostrou: None, erro: String::new(), freio: Freio::novo(4, Duration::from_secs(90)), desistiu: false };
        Self { casas: [casa("explorer.exe"), casa("ShellHost.exe"), casa("ShellExperienceHost.exe"), casa("StartMenuExperienceHost.exe"), casa("SearchHost.exe"), casa(CONFIGURACOES)], registro: registro.to_owned(), abertas: Vec::new(), olhou: None, cor: [0.0; 5], fundo: None, trocou: false, duvida: Cell::new(None),
            frente: unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(avisou), 0, 0, WINEVENT_OUTOFCONTEXT) } }
    }

    /// Entra nos processos que estao vivos e volta a entrar se algum reiniciar.
    pub fn cuidar(&mut self, paineis: bool, fundo: Option<(u32, f32)>, agora: Instant, cor: [f32; 5]) {
        let trocou = cor != self.cor || fundo != self.fundo;
        self.cor = cor;
        self.fundo = fundo;
        let acordaram = ACORDARAM.with(|v| v.take());
        let frente = self.trocou;
        for c in &mut self.casas {
            let ligado = if c.nome == CONFIGURACOES { fundo.is_some() } else { paineis };
            // Sem uso, ela nem entra na conta: nao procura o processo.
            let pintar = |h: &Hospede, nome| match fundo { Some((cor, fosco)) if nome == CONFIGURACOES => h.fundo(cor, fosco), _ => h.cor(cor) };
            if let (true, Some(h)) = (trocou, &c.hospede) {
                pintar(h, c.nome);
            }
            let morreu = c.hospede.as_ref().is_some_and(|h| !h.vivo());
            // A queda do Explorer e contada no laco principal.
            // A janela de Configuracoes fecha de verdade: so conta quando termina por erro.
            if morreu && c.nome != "explorer.exe" && (c.nome != CONFIGURACOES || c.hospede.as_ref().is_some_and(|h| h.quebrou())) && c.freio.caiu(agora) {
                c.desistiu = true;
                registrar(&format!("{}: fechou varias vezes seguidas, fica sem vidro", c.nome));
            }
            if !c.refez && c.hospede.as_ref().is_some_and(|h| h.surda()) {
                c.refez = true;
                c.hospede = None;
                c.tentar = None;
                c.insistir = Some(agora + Duration::from_secs(2));
                registrar(&format!("{}: conexao refeita", c.nome));
            }
            // O processo nasceu antes de ter tela, e a conexao daquela hora nunca recebe nada: troca quando ele mostrar algo.
            if c.pid != 0 && acordaram.contains(&c.pid) {
                c.mostrou = Some(agora + Duration::from_secs(2));
            }
            if c.mostrou.is_some_and(|t| agora < t)
                && c.vazias.0 < 20
                && c.vazias.1.is_none_or(|t| agora - t > Duration::from_millis(200))
                && c.hospede.as_ref().is_some_and(|h| h.vazia())
            {
                if c.vazias.0 == 0 {
                    registrar(&format!("{}: conexao vazia, trocada", c.nome));
                }
                c.vazias = (c.vazias.0 + 1, Some(agora));
                c.hospede = None;
                c.tentar = None;
                c.insistir = c.mostrou;
            }
            if !ligado || morreu {
                c.sair();
                c.pid = 0;
                c.tentar = None;
            }
            if let Some(r) = c.chegando.as_ref().and_then(|r| r.try_recv().ok()) {
                c.chegando = None;
                c.recusou = r.is_err();
                match r {
                    Ok(h) if ligado && c.pid != 0 => {
                        pintar(&h, c.nome);
                        c.hospede = Some(h);
                        c.insistir = None;
                        // Um tempo para ela receber a lista antes de ser julgada vazia.
                        c.vazias.1 = Some(agora);
                        MEXEU.with(|m| m.set(true));
                    }
                    Ok(_) => {}
                    // Calendario congelado recusa; so vale registrar uma vez.
                    Err(e) if e.to_string() != c.erro => {
                        c.erro = e.to_string();
                        registrar(&format!("{}: {e} (tenta de novo quando ele abrir)", c.nome));
                    }
                    Err(_) => {}
                }
            }
            if !ligado || c.desistiu || c.hospede.is_some() || c.chegando.is_some() {
                continue;
            }
            if acordaram.contains(&c.pid) {
                c.insistir = Some(agora + Duration::from_secs(2));
            }
            // Ela costuma nascer agora: sem isto o vidro so chegaria na proxima ronda.
            if frente && c.pid == 0 && c.nome == CONFIGURACOES && moldura_de_app() {
                c.insistir = Some(agora + Duration::from_secs(3));
            }
            let insistindo = c.insistir.is_some_and(|t| agora < t);
            // Quem ainda nem tinha nascido costuma nascer junto com a troca da janela da frente.
            let espera = Duration::from_millis(if insistindo { 60 } else if c.pid == 0 && frente { 500 } else { 10_000 });
            if c.tentar.is_some_and(|t| agora - t < espera) {
                continue;
            }
            c.tentar = Some(agora);
            let pid = if c.nome == "explorer.exe" { janela::dono_da_barra() } else { tap::processo(c.nome) };
            let Some(pid) = pid else { continue };
            if pid != c.pid {
                c.sair();
                c.pid = pid;
                c.recusou = false;
                c.refez = false;
                (c.vazias, c.mostrou) = ((0, None), None);
                for (a, b) in [(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE), (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED)] {
                    c.ganchos.push(unsafe { SetWinEventHook(a, b, None, Some(avisou), pid, 0, WINEVENT_OUTOFCONTEXT) });
                }
            }
            if c.recusou && !insistindo {
                continue;
            }
            if c.nome == "explorer.exe" {
                match Hospede::no_explorer(pid) {
                    Ok(h) => {
                        h.cor(cor);
                        c.hospede = Some(h);
                    }
                    Err(e) => registrar(&format!("{}: {e}", c.nome)),
                }
                MEXEU.with(|m| m.set(true));
                continue;
            }
            // Em outra thread: um processo suspenso so responde quando acorda.
            let (manda, recebe) = channel();
            let registro = if self.registro.is_empty() { String::new() } else { format!("{}.{}.txt", self.registro, c.nome) };
            thread::spawn(move || {
                let _ = manda.send(Hospede::novo(pid, &registro));
            });
            c.chegando = Some(recebe);
        }
    }

    /// Ve o que esta na tela. Uma vez por volta, para todas as faixas de vidro.
    pub fn olhar(&mut self, agora: Instant) {
        self.trocou = FRENTE.with(|m| m.take());
        if MEXEU.with(|m| m.take()) || self.olhou.is_none_or(|t| agora - t > Duration::from_millis(50)) {
            self.olhou = Some(agora);
            self.abertas = self.procurar();
        }
    }
    /// Um menu acabou de abrir e a medida dele esta chegando: vale olhar a cada quadro.
    pub fn pressa(&self) -> bool {
        self.duvida.get().is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(300))
    }
    /// Onde o menu Iniciar vai aparecer, medido com ele ainda fechado (ai ele fica guardado abaixo da tela).
    fn iniciar_fechado(&self) -> Option<(RECT, f32, Vec<[f32; 4]>)> {
        let c = &self.casas[CASA_INICIAR];
        let hospede = c.hospede.as_ref()?;
        unsafe {
            let mut h = None;
            while let Ok(x) = FindWindowExW(None, h, w!("Windows.UI.Core.CoreWindow"), None) {
                h = Some(x);
                let mut pid = 0;
                let t = GetWindowThreadProcessId(x, Some(&mut pid));
                if pid != c.pid {
                    continue;
                }
                let mut r = RECT::default();
                let _ = GetWindowRect(x, &mut r);
                let esc = janela::escala(x);
                let mon = janela::util(MonitorFromWindow(x, MONITOR_DEFAULTTONEAREST));
                let v: Vec<_> = hospede.vagas().filter(|v| v.thread == t && v.tipo == INICIO && v.lugar[2] > 100.0 && v.lugar[3] > 100.0)
                    .map(|v| {
                        let [x, y, w, h] = v.lugar.map(|n| n * esc);
                        [r.left as f32 + x, (r.top as f32 + y).min(mon.bottom as f32 - 12.0 * esc - h), w, h]
                    }).collect();
                if !v.is_empty() {
                    return Some((mon, esc, v));
                }
            }
        }
        None
    }
    /// O Iniciar ou a busca abertos no monitor desta janela? Eles ficam logo acima da barra, bem onde a dock cresce.
    pub fn iniciar_em(&self, nativa: HWND) -> bool {
        let monitor = |h: HWND| unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
        self.abertas.iter().any(|a| matches!(a.2, INICIO | BUSCA) && monitor(HWND(a.0 as _)) == monitor(nativa))
    }
    /// Algum painel, o Iniciar ou a busca esta em cima deste pedaco da tela?
    pub fn cobre(&self, onde: &RECT) -> bool {
        self.abertas.iter().filter(|a| matches!(a.2, 0 | LISTA | INICIO | BUSCA)).any(|&(h, casa, tipo)| unsafe {
            let h = HWND(h as _);
            let mut r = RECT::default();
            let _ = GetWindowRect(h, &mut r);
            let t = GetWindowThreadProcessId(h, None);
            let Some(dono) = &self.casas[casa].hospede else { return false };
            na_tela(&r, janela::escala(h), dono.vagas().filter(|v| v.thread == t && v.tipo == tipo).map(|v| v.lugar)).iter()
                .any(|[x, y, w, h]| (*x as i32) < onde.right && (x + w) as i32 > onde.left && (*y as i32) < onde.bottom && (y + h) as i32 > onde.top)
        })
    }
    fn procurar(&self) -> Vec<(isize, usize, u32)> {
        let mut v = Vec::new();
        let antes = self.duvida.take();
        unsafe {
            // Uma passada por classe, na ordem das janelas da frente para o fundo.
            for (classe, donos) in [
                (w!("TopLevelWindowForOverflowXamlIsland"), &[(0, 0)][..]),
                (w!("Shell_InputSwitchTopLevelWindow"), &[(0, 0)]),
                // Antes do 24H2 quem mostra a internet e o som e o mesmo processo do calendario.
                (w!("ControlCenterWindow"), &[(1, 0), (2, 0)]),
                (w!("Windows.UI.Core.CoreWindow"), &[(2, 0), (2, LISTA), (CASA_INICIAR, INICIO), (CASA_BUSCA, BUSCA)]),
                (w!("XamlExplorerHostIslandWindow"), &[(0, MINIATURA)]),
                (w!("Xaml_WindowedPopupClass"), &[(0, DICA)]),
                (w!("Microsoft.UI.Content.PopupWindowSiteBridge"), &[(0, PASTA)]),
            ] {
                if !donos.iter().any(|&(i, _)| self.casas[i].hospede.is_some()) { continue }
                let mut h = None;
                while let Ok(x) = FindWindowExW(None, h, classe, None) {
                    h = Some(x);
                    let (mut pid, mut escondida) = (0, 0u32);
                    let t = GetWindowThreadProcessId(x, Some(&mut pid));
                    let Some(&(casa, tipo)) = donos.iter().find(|&&(i, _)| self.casas[i].pid == pid) else { continue };
                    let Some(hospede) = &self.casas[casa].hospede else { continue };
                    if !IsWindowVisible(x).as_bool() { continue }
                    let _ = DwmGetWindowAttribute(x, DWMWA_CLOAKED, &mut escondida as *mut u32 as _, 4);
                    // Guardada atras do Iniciar, a busca nao tem forma: alguem precisa perguntar se ela ja apareceu.
                    if escondida == 0 && tipo == BUSCA {
                        hospede.olhar();
                    }
                    if escondida != 0 { continue }
                    if tipo == PASTA && !hospede.vagas().any(|v| v.tipo == PASTA) {
                        // Primeiro menu: a DLL ainda esta tirando o fundo. Olha a cada quadro ate ela anotar.
                        if self.duvida.get().is_none() {
                            let h = x.0 as isize;
                            self.duvida.set(Some(antes.filter(|a| a.0 == h).unwrap_or((h, Instant::now()))));
                            if self.pressa() {
                                MEXEU.with(|m| m.set(true));
                            }
                        }
                        continue;
                    }
                    if matches!(tipo, DICA | PASTA) {
                        // Dica e menu moram na mesma classe de janela: o tamanho diz qual e.
                        let mut r = RECT::default();
                        let _ = GetWindowRect(x, &mut r);
                        let vagas = hospede.vagas().filter(|v| v.thread == t && if tipo == PASTA { v.tipo == PASTA } else { matches!(v.tipo, DICA | MENU) }).map(|v| (v.tipo, v.lugar));
                        if let Some((tipo, _)) = encaixar(&r, janela::escala(x), vagas) {
                            v.push((x.0 as isize, casa, tipo));
                        } else if self.duvida.get().is_none() {
                            // Acabou de nascer e ainda nao tem tamanho: pergunta de novo, sem insistir em janela que nao e nossa.
                            let h = x.0 as isize;
                            self.duvida.set(Some(antes.filter(|a| a.0 == h).unwrap_or((h, Instant::now()))));
                            // Tres segundos sobram para nascer: depois disso seria acordar o Explorer a toa.
                            if self.duvida.get().is_some_and(|(_, t)| t.elapsed() < Duration::from_secs(3)) {
                                hospede.olhar();
                            }
                            if self.pressa() {
                                MEXEU.with(|m| m.set(true));
                            }
                        }
                    } else if let Some(&(_, tipo)) = donos.iter().find(|&&(i, tipo)| i == casa && hospede.vagas().any(|v| v.thread == t && v.tipo == tipo)) {
                        v.push((x.0 as isize, casa, tipo));
                    }
                }
            }
        }
        v
    }
}
impl Drop for Casas {
    fn drop(&mut self) {
        self.casas.iter_mut().for_each(Casa::sair);
        unsafe {
            let _ = UnhookWinEvent(self.frente);
        }
    }
}

/// Paineis de uma janela, ja em coordenadas da tela. Fora da janela dele, o painel esta fechado.
fn na_tela(janela: &RECT, esc: f32, vagas: impl Iterator<Item = [f32; 4]>) -> Vec<[f32; 4]> {
    vagas
        .map(|[x, y, w, h]| [janela.left as f32 + x * esc, janela.top as f32 + y * esc, w * esc, h * esc])
        .filter(|[_, y, w, h]| *w > 8.0 && *h > 8.0 && *y < janela.bottom as f32)
        .collect()
}

/// Area que cobre o menu Iniciar com folga. `None` se a atual ja serve; no mesmo monitor so cresce.
fn caber(atual: &RECT, mon: &RECT, esc: f32, formas: &[[f32; 4]]) -> Option<RECT> {
    let f = (FOLGA * esc) as i32;
    let mut n = formas.iter().map(|[x, y, w, h]| RECT { left: *x as i32, top: *y as i32, right: (x + w) as i32, bottom: (y + h) as i32 })
        .reduce(|a, b| RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) })?;
    let dentro = |a: &RECT, f: i32| RECT { left: (a.left - f).max(mon.left), top: (a.top - f).max(mon.top), right: (a.right + f).min(mon.right), bottom: mon.bottom };
    let precisa = dentro(&n, 4);
    if precisa.left >= precisa.right || precisa.top >= precisa.bottom {
        return None;
    }
    if atual.left <= precisa.left && atual.top <= precisa.top && atual.right >= precisa.right && atual.bottom == mon.bottom {
        return None;
    }
    // Ainda nem foi medido (a area inicial e um cantinho) ou esta em outro monitor: comeca do zero.
    if atual.right - atual.left > 16 && atual.left >= mon.left && atual.right <= mon.right && atual.bottom == mon.bottom {
        n = RECT { left: n.left.min(atual.left + f), top: n.top.min(atual.top + f), right: n.right.max(atual.right - f), bottom: n.bottom };
    }
    Some(dentro(&n, f))
}

/// Dica e menu moram numa janela so deles, um pouco maior por causa da sombra (pouco em cima, o resto embaixo);
/// so o tamanho anotado serve. Devolve o tipo e o lugar na tela de quem melhor cabe.
fn encaixar(janela: &RECT, esc: f32, vagas: impl Iterator<Item = (u32, [f32; 4])>) -> Option<(u32, [f32; 4])> {
    let (jw, jh) = ((janela.right - janela.left) as f32, (janela.bottom - janela.top) as f32);
    let sobra = |l: &[f32; 4]| (jw - l[2] * esc, jh - l[3] * esc);
    let cabe = |s: f32| s > -2.0 && s < SOBRA * esc;
    vagas
        .filter(|(_, l)| l[2] > 8.0 && l[3] > 8.0 && cabe(sobra(l).0) && cabe(sobra(l).1))
        .min_by(|(_, a), (_, b)| (sobra(a).0 + sobra(a).1).total_cmp(&(sobra(b).0 + sobra(b).1)))
        .map(|(t, l)| (t, [janela.left as f32 + sobra(&l).0 / 2.0, janela.top as f32 + if matches!(t, MENU | PASTA) { TOPO_MENU } else { TOPO_DICA } * esc, l[2] * esc, l[3] * esc]))
}

/// Area em volta dos menus abertos. `None` se a atual ja serve; no mesmo monitor so cresce.
fn caber_menus(atual: &RECT, mon: &RECT, esc: f32, formas: &[[f32; 4]]) -> Option<RECT> {
    let f = (FOLGA_MENU * esc) as i32;
    let n = formas.iter().map(|[x, y, w, h]| RECT { left: *x as i32, top: *y as i32, right: (x + w).ceil() as i32, bottom: (y + h).ceil() as i32 })
        .reduce(|a, b| unir(&a, &b))?;
    let dentro = |f: i32| RECT { left: (n.left - f).max(mon.left), top: (n.top - f).max(mon.top), right: (n.right + f).min(mon.right), bottom: (n.bottom + f).min(mon.bottom) };
    let precisa = dentro((8.0 * esc) as i32);
    if precisa.left >= precisa.right || precisa.top >= precisa.bottom || unir(atual, &precisa) == *atual {
        return None;
    }
    let mesmo = atual.right - atual.left > 16 && unir(mon, atual) == *mon;
    Some(if mesmo { unir(atual, &dentro(f)) } else { dentro(f) })
}
fn unir(a: &RECT, b: &RECT) -> RECT {
    RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}
/// Ate onde o vidro dos menus pode ir. O da barra encosta nela, e o contorno passa um pouco: sem esta folga ele saia cortado embaixo.
fn dos_menus(m: windows::Win32::Graphics::Gdi::HMONITOR, esc: f32) -> RECT {
    let u = janela::util(m);
    RECT { bottom: (u.bottom + ((BEIRA_PREVIA + 2.0) * esc).ceil() as i32).min(janela::monitor(m).bottom), ..u }
}
/// Onde o menu deve abrir, com o botao direito ainda apertado em cima da barra.
/// `true` = em cima de uma pasta.
fn palpite(p: POINT, esc: f32) -> Option<(RECT, bool)> {
    unsafe {
        if GetAsyncKeyState(VK_RBUTTON.0 as i32) >= 0 { return None }
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let util = janela::util(m);
        if p.x < util.left || p.x >= util.right { return None }
        let (w, h) = ((PALPITE.0 * esc) as i32, (PALPITE.1 * esc) as i32);
        let fim = dos_menus(m, esc).bottom;
        if p.y < util.bottom {
            // Fora da barra, so a area de trabalho e as pastas; ali o menu abre para qualquer lado.
            let mut nome = [0u16; 64];
            let n = GetClassNameW(GetAncestor(WindowFromPoint(p), GA_ROOT), &mut nome) as usize;
            let nome = String::from_utf16_lossy(&nome[..n]);
            let pasta = nome == "CabinetWClass";
            let w = if pasta { (LADO_PASTA * esc) as i32 } else { w };
            return (pasta || nome == "Progman" || nome == "WorkerW").then(|| (RECT { left: (p.x - w).max(util.left), top: (p.y - h).max(util.top), right: (p.x + w).min(util.right), bottom: (p.y + h).min(fim) }, pasta));
        }
        // Em cima da dock quem abre o menu e ela.
        if janela::barra_sumida(m).is_some() { return None }
        Some((RECT { left: (p.x - w).max(util.left), top: (util.bottom - h).max(util.top), right: (p.x + w).min(util.right), bottom: fim }, false))
    }
}

fn fotografar(gpu: &Gpu, a: &RECT) -> Option<Textura> {
    let (w, h) = (a.right - a.left, a.bottom - a.top);
    let mut px = janela::fotografar(a.left, a.top, w, h)?;
    px.iter_mut().skip(3).step_by(4).for_each(|x| *x = 255);
    let t = gpu.textura(w as u32, h as u32).ok()?;
    gpu.enviar(&t, &px);
    Some(t)
}

/// A janela da busca inclui a caixa da barra. So a grade acima dela ganha vidro.
fn da_busca(r: &RECT, mon: &RECT, esc: f32, vagas: impl Iterator<Item = (u64, [f32; 4])>) -> Option<(u64, [f32; 4])> {
    vagas.filter_map(|(id, [x, y, w, h])| {
        let (x, y) = (r.left as f32 + x * esc, r.top as f32 + y * esc);
        let (w, h) = (w * esc, h * esc);
        (w > 8.0 && h > 8.0 && x < r.right.min(mon.right) as f32 && x + w > r.left.max(mon.left) as f32
            && y < r.bottom.min(mon.bottom) as f32 && y + h > r.top.max(mon.top) as f32)
            .then_some((id, [x, y, w, h]))
    }).max_by(|(_, a), (_, b)| (a[2] * a[3]).total_cmp(&(b[2] * b[3])))
}

/// Reserva a altura toda ja na subida, sem mudar a posicao do desenho.
fn caber_busca(atual: &RECT, mon: &RECT, esc: f32, [x, y, w, h]: [f32; 4]) -> Option<RECT> {
    caber(atual, mon, esc, &[[x, y.min(mon.bottom as f32 - h), w, h]])
}

/// A busca so tem forma quando a pagina dela esta mesmo na tela, e ai cobre o Iniciar. Escondida atras dele, vale o Iniciar.
fn priorizar_menu(abertos: &mut [(isize, usize, u32)]) {
    abertos.sort_by_key(|a| a.2 != BUSCA);
}

fn na_frente_iniciar(casas: &Casas) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid != 0 && (pid == casas.casas[CASA_INICIAR].pid || pid == casas.casas[CASA_BUSCA].pid)
}

/// Uma faixa da tela com vidro solto: a coluna da direita (paineis) ou a de cima da barra (miniaturas e dicas).
pub struct Coluna {
    qual: Faixa,
    previa: bool,
    beira: f32,
    canto: f32,
    /// Faixa da tela coberta, em coordenadas da tela.
    pub area: RECT,
    /// So existe com o painel aberto ou prestes a abrir: parada, cada uma custava uns 4 MB e uma copia por quadro.
    pub fundo: Option<Textura>,
    pub vazio: bool,
    /// O fundo ja recebeu alguma imagem; antes disso, quando ele nasceu.
    pronta: bool,
    nasceu: Instant,
    /// Ultima vez que o fundo fez falta.
    usou: Instant,
    pub suja: bool,
    esc: f32,
    vidro: Option<(HWND, Superficie)>,
    abertos: Vec<(isize, usize, u32)>,
    formas: Vec<[f32; 4]>,
    /// O painel deslizando chega um quadro antes da medida: quanto adiantar o vidro.
    avanco: Vec<f32>,
    atras: Atras,
    /// O que estava na tela no clique direito numa pasta. Acompanhar a janela dela prenderia memoria da placa a cada pasta nova.
    foto: Option<Textura>,
    /// Ja fotografou neste aperto do botao.
    clicado: bool,
    perto: bool,
    /// Ultimo ponto do ponteiro perto dos botoes, e quando ele se mexeu.
    rondando: Option<(POINT, Instant)>,
    alfa: f32,
    gel: Mola,
    toque: Toque,
    tocando: bool,
    mudou: Option<Instant>,
    /// Janela desenhada na faixa do Iniciar e id da grade da busca, se houver.
    menu: Option<(isize, u32)>,
    busca: u64,
    /// O menu Iniciar comecou a descer, e de onde saiu.
    saindo: Option<(Instant, Vec<[f32; 4]>)>,
}

impl Coluna {
    pub fn nova(barra: RECT, esc: f32, qual: Faixa) -> Result<Self> {
        let m = unsafe { MonitorFromRect(&barra, MONITOR_DEFAULTTONEAREST) };
        let mon = match qual { Faixa::Paineis => janela::dos_paineis(m), Faixa::Menus => dos_menus(m, esc), _ => janela::util(m) };
        if matches!(qual, Faixa::Iniciar | Faixa::Menus) {
            // So se sabe o tamanho quando o menu contar onde fica.
            return Self::na(RECT { right: mon.left + 16, top: mon.bottom - 16, ..mon }, esc, qual);
        }
        Self::em(mon, esc, qual == Faixa::Previa, i32::MAX)
    }
    /// `topo`: ate onde a faixa das miniaturas precisa subir.
    fn em(mon: RECT, esc: f32, previa: bool, topo: i32) -> Result<Self> {
        let area = if previa {
            RECT { top: (mon.bottom - (ALTURA * esc) as i32).min(topo).max(mon.top), ..mon }
        } else {
            RECT { left: (mon.right - (LARGURA * esc) as i32).max(mon.left), ..mon }
        };
        Self::na(area, esc, if previa { Faixa::Previa } else { Faixa::Paineis })
    }
    fn na(area: RECT, esc: f32, qual: Faixa) -> Result<Self> {
        let previa = qual == Faixa::Previa;
        if area.right <= area.left || area.bottom <= area.top {
            return Err(E_FAIL.into());
        }
        Ok(Self {
            qual,
            fundo: None, pronta: false, nasceu: Instant::now(), usou: Instant::now(),
            previa, beira: match qual { Faixa::Paineis => BEIRA, Faixa::Previa | Faixa::Menus => BEIRA_PREVIA, Faixa::Iniciar => BEIRA_INICIAR }, canto: if previa || qual == Faixa::Menus { CANTO_PREVIA } else { CANTO },
            area, esc, vazio: true, suja: false, vidro: None, abertos: Vec::new(), formas: Vec::new(), avanco: Vec::new(), atras: Atras::default(), foto: None, clicado: false,
            perto: false, rondando: None, alfa: 0.0, gel: Mola::default(), toque: Toque::default(), tocando: false, mudou: None, menu: None, busca: 0, saindo: None,
        })
    }

    pub fn aberta(&self) -> bool {
        !self.abertos.is_empty()
    }
    /// Aberta, ou com o ponteiro perto dos botoes que abrem: hora de saber que janelas estao atras.
    pub fn atenta(&self) -> bool {
        self.aberta() || self.perto
    }

    /// `parada`: o papel de parede nao manda imagem sozinho.
    /// Ve que paineis estao abertos e onde. `true` = mudou de lugar na tela e precisa de papel de parede novo.
    pub fn seguir(&mut self, gpu: &Gpu, casas: &Casas, ponteiro: POINT, parada: bool) -> bool {
        let agora = Instant::now();
        let a = &self.area;
        let perto = !matches!(self.qual, Faixa::Iniciar | Faixa::Menus) && ponteiro.x >= a.left && ponteiro.x < a.right && (0..(60.0 * self.esc) as i32).contains(&(ponteiro.y - a.bottom));
        // O menu so abre quando o botao direito solta: ate la da tempo de ter a imagem de tras.
        let aperto = if self.qual == Faixa::Menus && !self.aberta() { palpite(ponteiro, self.esc) } else { None };
        if let Some((area, pasta)) = aperto {
            // Arrastando com o botao apertado, so quando o ponteiro para: refazer a cada passo encheria a placa.
            if unir(&self.area, &area) != self.area
                && (!self.clicado || self.rondando.is_some_and(|(p, _)| p == ponteiro))
                && let Ok(n) = Self::na(area, self.esc, self.qual)
            {
                *self = n;
                gpu.liberar();
            }
            self.rondando = Some((ponteiro, agora));
            // O menu anterior pode ainda estar sumindo: ai vale o acompanhamento normal.
            let limpo = self.mudou.is_none_or(|t| agora - t > Duration::from_millis(250));
            if !self.clicado {
                self.foto = if pasta && limpo { fotografar(gpu, &self.area) } else { None };
                self.clicado = true;
                self.suja = true;
            }
        } else {
            self.clicado = false;
        }
        // Ponteiro esquecido em cima da barra nao segura captura ligada.
        if self.qual == Faixa::Menus {
            if self.rondando.is_some_and(|(_, t)| agora - t > Duration::from_millis(1500)) {
                self.rondando = None;
            }
        } else if !perto {
            self.rondando = None;
        } else if self.rondando.is_none_or(|(p, _)| p != ponteiro) {
            self.rondando = Some((ponteiro, agora));
        }
        // Win+A, Win+N ou so Win: a tecla desce um pouco antes de o painel aparecer.
        let tecla = !matches!(self.qual, Faixa::Previa | Faixa::Menus) && unsafe { GetAsyncKeyState(VK_LWIN.0 as i32) < 0 || GetAsyncKeyState(VK_RWIN.0 as i32) < 0 };
        self.perto = tecla || self.rondando.is_some_and(|(_, t)| agora - t < Duration::from_millis(1500));
        if !self.perto && !self.aberta() {
            self.foto = None;
        }
        let mut abertos: Vec<_> = casas.abertas.iter().copied().filter(|a| Faixa::de(a.2) == self.qual).collect();
        if self.qual == Faixa::Iniciar && abertos.len() > 1 {
            priorizar_menu(&mut abertos);
        }
        if abertos != self.abertos {
            self.mudou = Some(agora);
            self.abertos = abertos;
            self.arrumar_camada();
        }
        // Vai fechar: segue a cada quadro desde o primeiro.
        if casas.trocou && !self.abertos.is_empty() {
            self.mudou = Some(agora);
            if let Some((_, INICIO)) = self.menu {
                if na_frente_iniciar(casas) {
                    self.saindo = None;
                } else if self.saindo.is_none() && !self.formas.is_empty() {
                    self.saindo = Some((agora, self.formas.clone()));
                }
            }
        }
        if self.abertos.is_empty() || self.saindo.as_ref().is_some_and(|(t, _)| (agora - *t).as_secs_f32() > DESISTE) {
            self.saindo = None;
        }
        let mut formas = Vec::new();
        let mut menu = None;
        let mut busca = 0;
        let mut renovou = false;
        // Deixa a area pronta antes da primeira vez, para o vidro subir junto com o menu.
        if self.qual == Faixa::Iniciar && self.abertos.is_empty() && self.area.right - self.area.left <= 16
            && let Some((mon, esc, novas)) = casas.iniciar_fechado()
            && let Some(area) = caber(&self.area, &mon, esc, &novas)
            && let Ok(n) = Self::na(area, esc, self.qual)
        {
            registrar(&format!("iniciar pronto em {area:?}"));
            *self = n;
        }
        if self.qual == Faixa::Menus && self.aberta() {
            let (novas, area) = self.menus(casas);
            if let Some((area, esc)) = area
                && let Ok(mut n) = Self::na(area, esc, self.qual)
            {
                // Submenu ao lado: a area cresce, mas o vidro que ja estava la nao recomeca.
                (n.abertos, n.mudou, n.formas, n.avanco, n.alfa) = (self.abertos.clone(), self.mudou, self.formas.clone(), self.avanco.clone(), self.alfa);
                *self = n;
            }
            formas = novas;
        }
        for (h, casa, tipo) in self.abertos.clone() {
            if self.qual == Faixa::Menus { break }
            let Some(hospede) = &casas.casas[casa].hospede else { continue };
            hospede.olhar();
            unsafe {
                let h = HWND(h as _);
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_err() { continue }
                let esc = janela::escala(h);
                let t = GetWindowThreadProcessId(h, None);
                let vagas = hospede.vagas().filter(|v| v.thread == t && v.tipo == tipo);
                if self.qual == Faixa::Iniciar {
                    let mon = janela::util(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST));
                    let area = if tipo == BUSCA {
                        let Some((id, forma)) = da_busca(&r, &mon, esc, vagas.map(|v| (v.id, v.lugar))) else { continue };
                        busca = id;
                        formas.push(forma);
                        caber_busca(&self.area, &mon, esc, forma)
                    } else {
                        formas = na_tela(&r, esc, vagas.map(|v| v.lugar));
                        if formas.is_empty() { continue }
                        caber(&self.area, &mon, esc, &formas)
                    };
                    menu = Some((h.0 as isize, tipo));
                    if let Some(area) = area {
                        let Ok(mut n) = Self::na(area, esc, self.qual) else { formas.clear(); break };
                        (n.abertos, n.mudou) = (self.abertos.clone(), self.mudou);
                        *self = n;
                    }
                    break;
                }
                let lugares: Vec<_> = vagas.map(|v| v.lugar).collect();
                if self.previa {
                    let novas = if tipo == DICA { encaixar(&r, esc, lugares.iter().map(|l| (DICA, *l))).map(|x| x.1).into_iter().collect() } else { na_tela(&r, esc, lugares.into_iter()) };
                    let mon = janela::util(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST));
                    let topo = novas.iter().map(|f| f[1] as i32 - (40.0 * esc) as i32).min().unwrap_or(i32::MAX);
                    if !novas.is_empty() && !renovou && (mon.left != self.area.left || mon.right != self.area.right || mon.bottom != self.area.bottom || (topo < self.area.top && self.area.top > mon.top))
                        && let Ok(mut n) = Self::em(mon, esc, true, topo)
                    {
                        (n.abertos, n.mudou) = (self.abertos.clone(), self.mudou);
                        *self = n;
                        renovou = true;
                    }
                    // Encostada na beira da tela, a dica cede um pouco para o contorno caber.
                    let fim = self.area.right as f32 - self.beira * self.esc;
                    formas.extend(novas.into_iter().map(|[x, y, w, h]| [x, y, w.min(fim - x), h]).filter(|f| f[2] > 8.0));
                    continue;
                }
                if (r.left < self.area.left || r.right > self.area.right || r.top < self.area.top || r.bottom > self.area.bottom) && !renovou {
                    // Abriu em outro monitor, ou mais para a esquerda.
                    let mon = janela::dos_paineis(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST));
                    if let Ok(mut n) = Self::em(mon, esc, false, i32::MAX) {
                        let esq = r.left.max(mon.left);
                        n.area.left = n.area.left.min(esq);
                        if n.area != self.area {
                            (n.abertos, n.mudou) = (self.abertos.clone(), self.mudou);
                            *self = n;
                            renovou = true;
                        }
                    }
                }
                formas.extend(na_tela(&r, esc, lugares.into_iter()));
            }
        }
        if self.menu != menu || self.busca != busca {
            // A nova janela nao herda nem a descida nem a velocidade da outra.
            (self.menu, self.busca, self.saindo) = (menu, busca, None);
            self.formas.clear();
            self.gel = Mola::default();
            self.toque = Toque::default();
        }
        formas.truncate(FORMAS);
        if let Some((t, antes)) = &self.saindo {
            // O quadro so aparece na proxima volta do monitor: conta um pouco a frente. O Windows some com o menu antes do fim.
            let p = descida((agora - *t).as_secs_f32() + 0.008);
            let fim = self.area.bottom as f32;
            formas = antes.iter().map(|[x, y, w, h]| [*x, y + (fim - y) * p, *w, *h]).filter(|_| p < 0.72).collect();
        }
        let limite = 90.0 * self.esc;
        let avanco: Vec<f32> = if self.saindo.is_none() && formas.len() == self.formas.len() {
            formas.iter().zip(&self.formas).map(|(n, a)| ((n[1] - a[1]) * 1.3).clamp(-limite, limite)).collect()
        } else {
            vec![0.0; formas.len()]
        };
        if avanco != self.avanco {
            self.avanco = avanco;
            self.suja = true;
        }
        if formas != self.formas {
            self.formas = formas;
            self.suja = true;
            self.mudou = Some(agora);
        }
        self.cuidar_fundo(gpu, agora, parada)
    }

    /// Menus e submenus abertos, e a area nova se eles nao cabem na de agora.
    fn menus(&self, casas: &Casas) -> (Vec<[f32; 4]>, Option<(RECT, f32)>) {
        let mut formas = Vec::new();
        let mut onde = None;
        for &(h, casa, tipo) in &self.abertos {
            let Some(hospede) = &casas.casas[casa].hospede else { continue };
            hospede.olhar();
            unsafe {
                let h = HWND(h as _);
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_err() { continue }
                let (esc, t) = (janela::escala(h), GetWindowThreadProcessId(h, None));
                let vagas = hospede.vagas().filter(|v| v.thread == t && v.tipo == tipo);
                let novas = if tipo == LISTA {
                    na_tela(&r, esc, vagas.map(|v| v.lugar))
                } else {
                    encaixar(&r, esc, vagas.map(|v| (MENU, v.lugar))).map(|x| x.1).into_iter().collect()
                };
                if !novas.is_empty() {
                    formas.extend(novas);
                    onde = Some((dos_menus(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), esc), esc));
                }
            }
        }
        let area = onde.and_then(|(mon, esc)| caber_menus(&self.area, &mon, esc, &formas).map(|a| (a, esc)));
        (formas, area)
    }

    /// Cria o fundo quando o painel vai aparecer e solta quando ele ja se foi. `true` = acabou de criar e precisa de imagem.
    fn cuidar_fundo(&mut self, gpu: &Gpu, agora: Instant, parada: bool) -> bool {
        let (w, h) = ((self.area.right - self.area.left) as u32, (self.area.bottom - self.area.top) as u32);
        // A tecla Windows nao avisa antes: se a imagem for demorar, o Iniciar fica com a dele guardada.
        if (self.atenta() || parada && self.qual == Faixa::Iniciar) && w > 16 {
            self.usou = agora;
            if self.fundo.is_none() {
                self.fundo = gpu.textura(w, h).ok();
                (self.vazio, self.pronta, self.nasceu) = (true, false, agora);
                return self.fundo.is_some();
            }
        } else if self.fundo.is_some() && agora - self.usou > GUARDA {
            self.fundo = None;
            (self.vazio, self.pronta) = (true, false);
            gpu.liberar();
        }
        false
    }
    /// Tem fundo e ele ainda nao recebeu a imagem de agora.
    pub fn espera(&self) -> bool {
        self.fundo.is_some() && self.vazio
    }
    fn sem_imagem(&self) -> bool {
        !self.pronta && self.nasceu.elapsed() < SEM_IMAGEM
    }

    /// Os icones escondidos e as dicas ficam na mesma camada do vidro; os outros paineis, sempre acima.
    fn arrumar_camada(&self) {
        if let (Some((v, _)), false) = (&self.vidro, self.abertos.is_empty()) {
            unsafe {
                let gaveta = FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).map_or(0, |h| h.0 as isize);
                // Menu com submenu: embaixo do ultimo, que e o de tras.
                let depois = self.abertos.iter().rfind(|a| matches!(a.2, DICA | MENU | PASTA) || a.0 == gaveta).map_or(HWND_TOPMOST, |a| HWND(a.0 as _));
                let _ = SetWindowPos(*v, Some(depois), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    pub fn acompanhar(&mut self, gpu: &Gpu, abertas: &[(isize, RECT)], movendo: bool, avisar: HWND, msg: u32, dt: f32) {
        let abertas = (self.atenta() && self.foto.is_none()).then_some(abertas);
        self.suja |= self.atras.seguir(gpu, &self.area, abertas, movendo, avisar, msg, dt);
    }
    pub fn papel_novo(&mut self) {
        (self.suja, self.vazio, self.pronta) = (true, false, true);
        self.atras.papel_novo();
    }
    pub fn receber_janelas(&mut self) {
        self.suja |= self.atras.conferir();
    }

    /// Lente e brilho no ponteiro, e o balanco de quem acabou de abrir ou parar.
    pub fn mover(&mut self, dt: f32, p: POINT, clicou: bool) {
        if self.formas.is_empty() || self.sem_imagem() {
            (self.gel, self.toque) = Default::default();
            return;
        }
        let e = self.esc;
        // Acabou de aparecer: empurrao inicial.
        if self.alfa == 0.0 {
            self.gel.v = if self.previa || self.qual == Faixa::Menus { -60.0 } else { -170.0 } * e;
        }
        // Subindo, a beirada estufa para a frente; quando o painel para, ela passa do ponto e volta.
        let puxa = self.avanco.iter().copied().fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a });
        let alvo = (puxa * 0.8).clamp(-CEDE * e, CEDE * e);
        if alvo == 0.0 && self.gel.x.abs() < 0.12 && self.gel.v.abs() < 3.0 {
            self.suja |= self.gel.x != 0.0;
            self.gel = Mola::default();
        } else {
            self.gel.passo(alvo, 250.0, 9.5, dt);
            self.suja = true;
        }
        let (x, y) = (p.x as f32, p.y as f32);
        let dentro = self.formas.iter().any(|[a, b, w, h]| x >= *a && x < a + w && y >= *b && y < b + h);
        let ponto = (x - self.area.left as f32, y - self.area.top as f32);
        self.tocando = self.toque.passo(dt, dentro, ponto, clicou);
        self.suja |= self.tocando;
    }

    pub fn quadro(&mut self, gpu: &Gpu, dt: f32, claro: bool, aj: &Ajustes, casas: &Casas) -> Result<bool> {
        let r = self.apresentar(gpu, dt, claro, aj);
        if self.qual == Faixa::Iniciar && let Some(h) = &casas.casas[CASA_BUSCA].hospede {
            let pronto = r.is_ok() && !self.vazio && !self.formas.is_empty();
            h.vidro_busca(if pronto { self.busca } else { 0 });
        }
        r
    }

    fn apresentar(&mut self, gpu: &Gpu, dt: f32, claro: bool, aj: &Ajustes) -> Result<bool> {
        if self.formas.is_empty() {
            self.alfa = 0.0;
            if self.vidro.is_some() && self.abertos.is_empty() {
                self.esconder();
                gpu.liberar();
            } else if let Some((v, _)) = &self.vidro {
                unsafe {
                    let _ = ShowWindow(*v, SW_HIDE);
                }
            }
            return Ok(!self.abertos.is_empty() && self.mudou.is_some_and(|t| t.elapsed() < Duration::from_millis(400)));
        }
        let Some(papel) = &self.fundo else { return Ok(false) };
        if self.sem_imagem() {
            return Ok(true);
        }
        let (w, h) = ((self.area.right - self.area.left) as u32, (self.area.bottom - self.area.top) as u32);
        if self.vidro.is_none() {
            let v = janela::vidro(self.area)?;
            match gpu.superficie(v, w, h) {
                Ok(s) => self.vidro = Some((v, s)),
                Err(e) => {
                    unsafe {
                        let _ = DestroyWindow(v);
                    }
                    return Err(e);
                }
            }
            self.arrumar_camada();
            self.suja = true;
        }
        if self.alfa < 1.0 {
            self.alfa = (self.alfa + dt / 0.03).min(1.0);
            self.suja = true;
        }
        if self.suja {
            let e = self.esc;
            let mut ilhas = [[0.0f32; 4]; FORMAS];
            for ((i, [x, y, fw, fh]), avanco) in ilhas.iter_mut().zip(&self.formas).zip(&self.avanco) {
                *i = [
                    x - self.area.left as f32 + fw / 2.0,
                    fw / 2.0 + self.beira * e,
                    fh / 2.0 + self.beira * e,
                    y + avanco - self.area.top as f32 + fh / 2.0,
                ];
            }
            let menor = self.formas.iter().map(|f| f[2].min(f[3]) / 2.0).fold(f32::MAX, f32::min) + self.beira * e;
            let [cor, fundura, ..] = aj.vetor2();
            let (rato, onda) = self.toque.vetores(60.0 * e);
            // Mais cristal que a barra: aqui o apoio do texto so entra em fundo claro.
            let menu = matches!(self.qual, Faixa::Iniciar | Faixa::Menus);
            let pequeno = self.previa || self.qual == Faixa::Menus;
            let proprio = Ajustes { transparencia: if menu { aj.iniciar } else { 1.0 - (1.0 - aj.transparencia) * 0.6 }, borda: if pequeno { aj.borda * 0.5 } else { aj.borda }, ..*aj };
            let c = Constantes {
                tam: [w as f32, h as f32],
                tex_tam: [w as f32, h as f32],
                esc: e,
                claro: claro as u8 as f32,
                rato,
                onda,
                forma: [w as f32 / 2.0, h as f32 / 2.0, menor, menor],
                vol: [self.gel.x.clamp(-CEDE * e, CEDE * e), self.alfa, if menu { 1.0 - aj.iniciar } else { 0.0 }, 0.0],
                ajuste: proprio.vetor(self.canto * e),
                // O ultimo e o tamanho da dobra: numa dica ela nao pode comer o texto.
                ajuste2: [cor, if pequeno { fundura * 0.35 } else { fundura }, 0.30, if pequeno { 0.3 } else { 1.0 }],
                tinta: aj.tinta(),
                ilhas,
                ..Default::default()
            };
            let fundo = match &self.foto {
                Some(f) => f,
                None => self.atras.compor(gpu, papel, &self.area).unwrap_or(papel),
            };
            let (v, s) = self.vidro.as_ref().unwrap();
            gpu.desenhar(s, Desenho::Soltos, &c, fundo, None)?;
            self.suja = false;
            unsafe {
                if !IsWindowVisible(*v).as_bool() {
                    let _ = ShowWindow(*v, SW_SHOWNOACTIVATE);
                }
            }
        }
        // Enquanto o painel desliza ou balanca, um quadro atras do outro.
        Ok(self.alfa < 1.0 || self.tocando || self.gel.x != 0.0 || self.gel.v != 0.0 || self.mudou.is_some_and(|t| t.elapsed() < Duration::from_millis(400)))
    }

    fn esconder(&mut self) {
        if let Some((v, s)) = self.vidro.take() {
            drop(s);
            unsafe {
                let _ = DestroyWindow(v);
            }
        }
    }
}
impl Drop for Coluna {
    fn drop(&mut self) {
        self.esconder();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn busca_mede_so_a_grade_e_para_antes_da_barra() {
        let r = RECT { left: 1002, top: 502, right: 1860, bottom: 1440 };
        let mon = RECT { left: 0, top: 0, right: 2560, bottom: 1392 };
        let vagas = [(1, [0.0; 4]), (2, [12.0, 12.0, 834.0, 866.0]), (3, [12.0, 12.0, 200.0, 80.0])];
        let (id, forma) = da_busca(&r, &mon, 1.0, vagas.into_iter()).unwrap();
        assert_eq!((id, forma), (2, [1014.0, 514.0, 834.0, 866.0]));
        let area = caber_busca(&RECT::default(), &mon, 1.0, forma).unwrap();
        assert_eq!(area.bottom, 1392);
        let fora = [(2, [12.0, 890.0, 834.0, 866.0]), (3, [858.0, 0.0, 200.0, 80.0])];
        assert!(da_busca(&r, &mon, 1.0, fora.into_iter()).is_none());
    }

    #[test]
    fn busca_em_outro_monitor_segue_a_escala_e_a_subida() {
        let r = RECT { left: -1500, top: 100, right: -200, bottom: 1440 };
        let mon = RECT { left: -2560, top: 0, right: 0, bottom: 1368 };
        let medir = |y| da_busca(&r, &mon, 1.5, [(7, [12.0, y, 834.0, 820.0])].into_iter());
        assert!(medir(850.0).is_none());
        assert_eq!(medir(800.0), Some((7, [-1482.0, 1300.0, 1251.0, 1230.0])));
        assert_eq!(medir(12.0), Some((7, [-1482.0, 118.0, 1251.0, 1230.0])));
        let area = caber_busca(&RECT::default(), &mon, 1.5, medir(800.0).unwrap().1).unwrap();
        assert_eq!(caber_busca(&area, &mon, 1.5, medir(12.0).unwrap().1), None);
    }

    #[test]
    fn busca_e_iniciar_disputam_a_mesma_faixa() {
        assert!(Faixa::de(BUSCA) == Faixa::Iniciar);
        let inicio = (10, CASA_INICIAR, INICIO);
        let busca = (20, CASA_BUSCA, BUSCA);
        for mut abertos in [[inicio, busca], [busca, inicio]] {
            priorizar_menu(&mut abertos);
            assert_eq!(abertos, [busca, inicio]);
        }
    }

    #[test]
    fn menu_e_dica_se_reconhecem_pelo_tamanho() {
        let vagas = [(DICA, [0.0, 0.0, 90.0, 32.0]), (MENU, [0.0, 0.0, 157.0, 70.0]), (MENU, [0.0, 0.0, 204.0, 553.0])];
        let j = |x, y, w, h| RECT { left: x, top: y, right: x + w, bottom: y + h };
        assert_eq!(encaixar(&j(790, 1317, 179, 93), 1.0, vagas.into_iter()), Some((MENU, [801.0, 1319.0, 157.0, 70.0])));
        assert_eq!(encaixar(&j(100, 100, 104, 45), 1.0, vagas.into_iter()).unwrap().0, DICA);
        // Janela de outra coisa, bem maior que tudo que foi anotado.
        assert_eq!(encaixar(&j(0, 0, 900, 900), 1.0, vagas.into_iter()), None);
    }
    #[test]
    fn area_dos_menus_cresce_com_o_submenu() {
        let mon = RECT { left: 0, top: 0, right: 2560, bottom: 1392 };
        let canto = RECT { left: 0, top: 1376, right: 16, bottom: 1392 };
        let menu = [800.0, 900.0, 200.0, 480.0];
        let a = caber_menus(&canto, &mon, 1.0, &[menu]).unwrap();
        assert_eq!(a, RECT { left: 776, top: 876, right: 1024, bottom: 1392 });
        assert_eq!(caber_menus(&a, &mon, 1.0, &[menu]), None);
        let b = caber_menus(&a, &mon, 1.0, &[menu, [998.0, 1200.0, 150.0, 120.0]]).unwrap();
        assert_eq!(b, RECT { left: 776, top: 876, right: 1172, bottom: 1392 });
        // Outro monitor comeca do zero.
        let v = RECT { left: -1440, top: 0, right: 0, bottom: 2512 };
        assert_eq!(caber_menus(&b, &v, 1.0, &[[-500.0, 2400.0, 200.0, 100.0]]).unwrap(), RECT { left: -524, top: 2376, right: -276, bottom: 2512 });
    }

    #[test]
    fn painel_vira_coordenada_da_tela() {
        let j = RECT { left: 2176, top: 0, right: 2560, bottom: 1392 };
        let v = na_tela(&j, 1.0, [[12.0, 1045.0, 360.0, 335.0], [12.0, 1045.0, 0.0, 0.0]].into_iter());
        assert_eq!(v, vec![[2188.0, 1045.0, 360.0, 335.0]]);
        let j = RECT { left: 100, top: 50, right: 700, bottom: 900 };
        assert_eq!(na_tela(&j, 1.5, [[10.0, 20.0, 100.0, 40.0]].into_iter()), vec![[115.0, 80.0, 150.0, 60.0]]);
    }
    #[test]
    fn descida_do_iniciar_parte_devagar_e_termina() {
        assert_eq!(descida(0.0), 0.0);
        assert_eq!(descida(DESCIDA), 1.0);
        assert_eq!(descida(1.0), 1.0);
        // Medido no Windows: perto da metade do tempo ele andou menos de um quinto.
        assert!((0.08..0.2).contains(&descida(DESCIDA / 2.0)));
        assert!((0..100).all(|i| descida(i as f32 * 0.002) <= descida((i + 1) as f32 * 0.002)));
    }
    #[test]
    fn area_do_iniciar_cresce_so_quando_precisa() {
        let mon = RECT { left: 0, top: 0, right: 2560, bottom: 1392 };
        let canto = RECT { left: 0, top: 1376, right: 16, bottom: 1392 };
        let menu = [723.0, 515.0, 832.0, 864.0];
        let a = caber(&canto, &mon, 1.0, &[menu]).unwrap();
        assert_eq!(a, RECT { left: 675, top: 467, right: 1603, bottom: 1392 });
        assert_eq!(caber(&a, &mon, 1.0, &[menu]), None);
        // Deslizando para baixo da tela nao muda nada; com o bloco do celular, cresce para a direita.
        assert_eq!(caber(&a, &mon, 1.0, &[[723.0, 900.0, 832.0, 864.0]]), None);
        let b = caber(&a, &mon, 1.0, &[menu, [1561.0, 515.0, 277.0, 864.0]]).unwrap();
        assert_eq!(b, RECT { left: 675, top: 467, right: 1886, bottom: 1392 });
        // Outro monitor: esquece a area antiga.
        let v = RECT { left: -1440, top: 0, right: 0, bottom: 2512 };
        assert_eq!(caber(&b, &v, 1.0, &[[-1200.0, 1600.0, 832.0, 864.0]]).unwrap().left, -1248);
        assert_eq!(caber(&b, &mon, 1.0, &[]), None);
    }
    #[test]
    fn guardado_abaixo_da_janela_nao_conta() {
        let j = RECT { left: 2201, top: 1118, right: 2435, bottom: 1392 };
        assert!(na_tela(&j, 1.0, [[12.0, 274.0, 210.0, 250.0]].into_iter()).is_empty());
    }
}
