//! Pear Glass: abriu, aplicou. Fechou (ou travou), o Windows volta ao normal.
#![windows_subsystem = "windows"]
mod ajustes;
mod atras;
mod barra;
mod captura;
mod dock;
mod flutuante;
mod freio;
mod gpu;
mod inicio;
mod janela;
mod linguas;
mod medidor;
mod musica;
mod opcoes;
mod painel;
mod pastas;
mod pera;
mod remover;
mod renascer;
mod som;
mod tap;
mod toque;
mod volume;

use ajustes::Ajustes;
use barra::Barra;
use flutuante::{Casas, Coluna, Faixa};
use captura::{Captura, Pedaco};
use dock::{Alvo, Doca, Palco, genio::Genio};
use freio::Freio;
use linguas::fala;
use gpu::Gpu;
use painel::Painel;
use som::Som;
use std::{
    cell::Cell,
    io::Write,
    time::{Duration, Instant},
};
use volume::Volume;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::DwmFlush, Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromRect, MonitorFromWindow}},
        System::{Com::*, LibraryLoader::GetModuleHandleW, SystemInformation::{GetLocalTime, GetTickCount64}, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

const MSG_QUADRO: u32 = WM_APP + 1;
const MSG_VOLUME: u32 = WM_APP + 2;
const MSG_TROCA_SOM: u32 = WM_APP + 3;
const MSG_BANDEJA: u32 = WM_APP + 4;
const MSG_PAINEL: u32 = WM_APP + 5;
/// So acorda o laco: a novidade fica guardada em `Musica`.
const MSG_MUSICA: u32 = WM_APP + 6;
/// Lista ou icone novo para a dock.
const MSG_DOCK: u32 = WM_APP + 7;

const M_AJUSTES: usize = 1;
const M_SAIR: usize = 2;
const M_REGISTRO: usize = 3;
const M_DOCK: usize = 4;

/// Nenhuma imagem nova antes disto. Um pouco menos que o ritmo pedido ao Windows, para nunca perder uma.
const RITMO: Duration = Duration::from_millis(28);
/// Com o processador desenhando.
const RITMO_FRACO: Duration = Duration::from_millis(95);
/// Tamanho em que o registro comeca de novo; o anterior fica guardado.
const REGISTRO: u64 = 256 * 1024;

/// Recados da janela de controle para o laco principal.
#[derive(Default)]
struct Recados {
    quadro: Cell<bool>,
    volume: Cell<bool>,
    troca_som: Cell<bool>,
    explorer_novo: Cell<bool>,
    refazer: Cell<bool>,
    tema: Cell<bool>,
    papel: Cell<bool>,
    painel: Cell<bool>,
    /// O espaco livre da tela mudou: pode ter sido a barra, ou a nossa dock.
    espaco: Cell<bool>,
    dock: Cell<bool>,
    trocar_dock: Cell<bool>,
    /// A barra do Windows volta: 1 = no monitor principal, 2 = nos outros.
    tirar_dock: Cell<u8>,
    trocar_lupa: Cell<bool>,
    trocar_idioma: Cell<bool>,
    /// Para o menu da bandeja mostrar marcado.
    tem_dock: Cell<bool>,
    sair: Cell<bool>,
    msg_barra_criada: Cell<u32>,
}
thread_local!(static R: Recados = Recados::default());

fn registrar(texto: &str) {
    // Os testes nao escrevem no registro de quem usa o programa.
    if cfg!(test) {
        return;
    }
    let dir = tap::pasta();
    let _ = std::fs::create_dir_all(&dir);
    let arquivo = dir.join("registro.txt");
    if std::fs::metadata(&arquivo).is_ok_and(|m| m.len() > REGISTRO) {
        let _ = std::fs::rename(&arquivo, dir.join("registro-antigo.txt"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(arquivo) {
        let h = unsafe { GetLocalTime() };
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {texto}", h.wYear, h.wMonth, h.wDay, h.wHour, h.wMinute, h.wSecond);
    }
}

fn avisar(texto: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(texto), w!("Pear Glass"), MB_ICONWARNING | MB_SETFOREGROUND);
    }
}

/// Marca que esta versao foi parada pelo freio: ela nao volta sozinha no proximo logon.
fn parado() -> std::path::PathBuf {
    tap::pasta().join("parado.txt")
}

/// O que mudou nas configuracoes do Windows que interessa ao vidro.
fn configuracao(r: &Recados, w: WPARAM, l: LPARAM) {
    let area = unsafe { (l.0 != 0).then(|| PCWSTR(l.0 as *const u16).to_string().unwrap_or_default()) }.unwrap_or_default();
    match SYSTEM_PARAMETERS_INFO_ACTION(w.0 as u32) {
        SPI_SETDESKWALLPAPER => r.papel.set(true),
        SPI_SETWORKAREA => r.espaco.set(true),
        _ if area == "ImmersiveColorSet" => r.tema.set(true),
        _ => {}
    }
}

unsafe extern "system" fn controle(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        R.with(|r| {
            match m {
            MSG_QUADRO => r.quadro.set(true),
            MSG_VOLUME => r.volume.set(true),
            MSG_TROCA_SOM => r.troca_som.set(true),
            MSG_BANDEJA if l.0 as u32 == WM_LBUTTONUP => r.painel.set(true),
            MSG_BANDEJA if l.0 as u32 == WM_RBUTTONUP => menu(h, r),
            MSG_PAINEL => r.painel.set(true),
            MSG_DOCK => r.dock.set(true),
            WM_DISPLAYCHANGE | WM_DPICHANGED => r.refazer.set(true),
            // Voltou da suspensao: a imagem e o som podem ter ficado para tras.
            WM_POWERBROADCAST if w.0 as u32 == PBT_APMRESUMEAUTOMATIC => {
                r.refazer.set(true);
                r.troca_som.set(true);
            }
            WM_SETTINGCHANGE => configuracao(r, w, l),
            // Um menu nosso aberto seguraria o laco, e a saida com ele.
            WM_CLOSE => {
                let _ = EndMenu();
                r.sair.set(true);
            }
            // Zero = outro programa cancelou o desligamento.
            WM_ENDSESSION if w.0 != 0 => {
                let _ = EndMenu();
                r.sair.set(true);
            }
            _ if m == r.msg_barra_criada.get() && m != 0 => r.explorer_novo.set(true),
            _ => return DefWindowProcW(h, m, w, l),
            }
            LRESULT(1)
        })
    }
}

unsafe fn menu(h: HWND, r: &Recados) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MENU_ITEM_FLAGS(0), M_AJUSTES, &HSTRING::from(fala("Ajustes", "Settings")));
        let _ = AppendMenuW(m, if r.tem_dock.get() { MF_CHECKED } else { MF_UNCHECKED }, M_DOCK, &HSTRING::from("Dock"));
        let _ = AppendMenuW(m, MENU_ITEM_FLAGS(0), M_REGISTRO, &HSTRING::from(fala("Abrir a pasta do registro", "Open log folder")));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MENU_ITEM_FLAGS(0), M_SAIR, &HSTRING::from(fala("Desfazer e sair", "Undo and quit")));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Sem isto o menu nao fecha ao clicar fora.
        let _ = SetForegroundWindow(h);
        let escolha = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
        match escolha.0 as usize {
            M_AJUSTES => r.painel.set(true),
            M_REGISTRO => {
                ShellExecuteW(None, w!("open"), &HSTRING::from(tap::pasta().as_os_str()), None, None, SW_SHOWNORMAL);
            }
            M_DOCK => r.trocar_dock.set(true),
            M_SAIR => r.sair.set(true),
            _ => {}
        }
    }
}

fn bandeja(h: HWND, icone: HICON, acao: NOTIFY_ICON_MESSAGE) {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: MSG_BANDEJA,
        hIcon: icone,
        ..Default::default()
    };
    for (d, s) in d.szTip.iter_mut().zip(concat!("Pear Glass ", env!("CARGO_PKG_VERSION")).encode_utf16()) {
        *d = s;
    }
    unsafe {
        let _ = Shell_NotifyIconW(acao, &d);
    }
}

/// Tudo que depende da placa de video. Se algo falhar, joga fora e monta outro.
struct Cena {
    // A ordem importa: a captura fecha antes das texturas.
    captura: Option<Captura>,
    barras: Vec<Barra>,
    volume: Volume,
    /// De onde o volume nasce agora, se nao for da barra.
    teto: Option<i32>,
    /// Vidro solto: primeiro a coluna dos paineis, depois a faixa das miniaturas e dicas.
    soltos: Vec<Coluna>,
    painel: Option<Painel>,
    /// Uma por monitor que tem dock.
    docks: Vec<Palco>,
    genio: Option<Genio>,
    recebeu: Option<Instant>,
    /// O papel de parede foi trocado aqui e a imagem dele ainda nao chegou.
    trocou: Option<Instant>,
    gpu: Gpu,
}

impl Drop for Cena {
    fn drop(&mut self) {
        atras::soltar();
    }
}

impl Cena {
    /// `vidro` = o Windows tambem fica de vidro; sem ele so ha as docks.
    fn montar(doca: Option<&mut Doca>, vidro: bool) -> Result<Self> {
        let gpu = Gpu::novo()?;
        let nativas = barra::nativas();
        let principal = *nativas.first().ok_or_else(|| Error::new(E_FAIL, fala("barra de tarefas não encontrada", "taskbar not found")))?;
        // A dock fica de fora se nao der: o resto do vidro nao depende dela.
        let mut docks = Vec::new();
        if let Some(Doca { comum, telas, .. }) = doca {
            for t in telas {
                let (chao, _) = t.lugar();
                docks.extend(t.palco(comum, &gpu, chao).inspect_err(|e| registrar(&format!("dock: {e}"))));
            }
        }
        let teto = teto(&docks);
        let volume = Volume::novo(&gpu, principal, teto)?;
        // Todas ou nenhuma: a que ficasse de fora perderia o fundo sem ganhar vidro.
        let barras = if vidro { barras_de_vidro(&gpu)? } else { Vec::new() };
        Ok(Self { captura: None, barras, teto, volume, soltos: Vec::new(), painel: None, docks, genio: None, recebeu: None, trocou: None, gpu })
    }

    /// O que esta sempre na tela: vem da captura sem reduzir.
    fn faixas(&self) -> Vec<RECT> {
        self.barras.iter().map(|b| b.faixa).chain(self.docks.iter().map(|d| d.papel)).collect()
    }
    /// Com todas as barras escondidas (jogo em tela cheia), para de capturar.
    fn ajustar_captura(&mut self, controle: HWND, ao_vivo: bool) {
        let precisa = self.painel.as_ref().is_some_and(|p| p.visivel()) || self.barras.iter().any(|b| !b.oculta) || self.soltos.iter().any(|c| c.aberta())
            || self.docks.iter().any(|d| !d.oculta);
        if !precisa {
            // Dormindo ela nao gasta quase nada; fechada, prenderia memoria da placa (veja `Captura`).
            if self.captura.as_ref().is_some_and(|c| !c.dormir()) {
                self.soltar_captura();
            }
            return;
        }
        let acordou = match &self.captura {
            Some(c) => c.acordar(ao_vivo),
            None => {
                match Captura::nova(&self.gpu, controle, MSG_QUADRO, ao_vivo, &self.faixas()) {
                    Ok(c) => self.captura = Some(c),
                    Err(e) => registrar(&format!("captura: {e}")),
                }
                true
            }
        };
        if acordou {
            self.barras.iter_mut().for_each(|b| b.vazio = true);
            self.soltos.iter_mut().for_each(|c| c.vazio = true);
            self.painel.iter_mut().for_each(|p| p.vazio = true);
            self.docks.iter_mut().for_each(|d| d.vazio = true);
        }
    }
    /// Sem a limpeza, o driver guardava a imagem da captura antiga: uns 50 MB na placa e 8 aqui, a cada troca.
    fn soltar_captura(&mut self) {
        if self.captura.take().is_some() {
            self.gpu.liberar();
        }
    }
    /// Trocou o papel de parede: a imagem nova costuma vir sozinha. Se nao vier, so uma captura nova resolve.
    fn cobrar_papel(&mut self, controle: HWND, ao_vivo: bool, agora: Instant) {
        let Some(t) = self.trocou else { return };
        if self.captura.as_ref().is_none_or(|c| c.chegou_depois(t)) {
            self.trocou = None;
        } else if agora - t > Duration::from_millis(1500) {
            self.trocou = None;
            self.soltar_captura();
            self.ajustar_captura(controle, ao_vivo);
        }
    }
    /// Alguem visivel ainda sem fundo, com imagem guardada para dar.
    fn falta_fundo(&self) -> bool {
        self.captura.as_ref().is_some_and(|c| !c.dormindo() && c.tem_imagem())
            && (self.barras.iter().any(|b| b.vazio && !b.oculta) || self.soltos.iter().any(|c| c.espera()) || self.painel.as_ref().is_some_and(|p| p.vazio && p.visivel()) || self.dock_vazia())
    }
    fn dock_vazia(&self) -> bool {
        self.docks.iter().any(|d| d.vazio && !d.oculta)
    }

    /// Pega as imagens novas. Se ainda e cedo, devolve quanto falta e elas esperam na fila.
    fn receber(&mut self, agora: Instant) -> Option<Duration> {
        let vazio = self.barras.iter().any(|b| b.vazio && !b.oculta) || self.soltos.iter().any(|c| c.espera()) || self.painel.as_ref().is_some_and(|p| p.vazio && p.visivel()) || self.dock_vazia();
        let ritmo = if self.gpu.fraca { RITMO_FRACO } else { RITMO };
        if let Some(t) = self.recebeu
            && !vazio
            && agora - t < ritmo
        {
            return Some(ritmo - (agora - t));
        }
        self.recebeu = Some(agora);
        atras::receber(&self.gpu);
        for b in &mut self.barras {
            b.receber_janelas();
        }
        for c in &mut self.soltos {
            c.receber_janelas();
        }
        for d in &mut self.docks {
            d.receber_janelas();
        }
        let c = self.captura.as_ref()?;
        if c.dormindo() {
            c.guardar();
            return None;
        }
        c.arranjar(&self.gpu, &self.faixas());
        if let Some(f) = c.falta(agora, vazio) {
            return Some(f);
        }
        if let Some(p) = self.painel.as_mut().filter(|p| !p.visivel()) {
            p.dormiu = true;
        }
        let mut pedacos: Vec<_> = self.barras.iter().map(|b| Pedaco { area: if b.oculta { captura::FORA } else { b.faixa }, destino: &b.fundo, vazio: b.vazio }).collect();
        // Depois das barras vem os soltos que tem fundo agora, e o painel e sempre o ultimo.
        pedacos.extend(self.soltos.iter().filter_map(|c| Some(Pedaco { area: c.area, destino: c.fundo.as_ref()?, vazio: c.vazio })));
        let antes_do_painel = self.barras.len() + self.soltos.iter().filter(|c| c.fundo.is_some()).count();
        pedacos.extend(self.painel.as_ref().filter(|p| p.visivel()).map(|p| Pedaco { area: p.area, destino: &p.fundo, vazio: p.vazio }));
        // As docks vao depois de todos: quem vem antes continua achando o seu pela posicao.
        let antes_da_dock = pedacos.len();
        pedacos.extend(self.docks.iter().map(|d| Pedaco { area: if d.oculta { captura::FORA } else { d.papel }, destino: &d.fundo, vazio: d.vazio }));
        let mudou = c.receber(&self.gpu, &pedacos);
        for (b, m) in self.barras.iter_mut().zip(&mudou) {
            if *m {
                b.papel_novo();
            }
        }
        for (c, m) in self.soltos.iter_mut().filter(|c| c.fundo.is_some()).zip(mudou.iter().skip(self.barras.len())) {
            if *m {
                c.papel_novo();
            }
        }
        for (d, m) in self.docks.iter_mut().zip(mudou.iter().skip(antes_da_dock)) {
            if *m {
                d.papel_novo();
            }
        }
        if let (Some(p), Some(m)) = (&mut self.painel, mudou.get(antes_do_painel).filter(|_| antes_da_dock > antes_do_painel)) {
            p.suja |= m;
            p.vazio &= !m;
        }
        None
    }

    /// Tudo precisa ser desenhado de novo.
    fn sujar(&mut self) {
        self.barras.iter_mut().for_each(|b| b.suja = true);
        self.soltos.iter_mut().for_each(|k| k.suja = true);
        self.painel.iter_mut().for_each(|p| p.suja = true);
        self.docks.iter_mut().for_each(|d| d.suja = true);
    }
}

fn main() {
    // Sem janela de terminal, um defeito interno sumiria sem deixar rastro.
    std::panic::set_hook(Box::new(|p| registrar(&format!("defeito: {p}"))));
    if opcoes::tem("--remover") {
        let r = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }.and_then(|_| remover::remover());
        if let Err(e) = r {
            avisar(&e.message());
        }
        return;
    }
    if let Err(e) = rodar() {
        registrar(&format!("erro: {e}"));
        avisar(&format!("{}\n\n{e}", fala("Não deu para aplicar o vidro.", "The glass could not be applied.")));
    }
}

/// Ligando junto com o Windows, a barra e o som podem ainda nao existir: tenta de novo ate dar.
fn insistir<T>(vezes: u32, pausa: Duration, mut f: impl FnMut() -> Result<T>) -> Result<T> {
    for n in 1..vezes {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) if n == 1 => registrar(&format!("esperando o Windows: {e}")),
            Err(_) => {}
        }
        std::thread::sleep(pausa);
    }
    f()
}

/// No logon chegamos quase junto com o Explorer: espera a barra existir e terminar de nascer.
/// `nova` = o Explorer acabou de voltar: a barra ja existe, mas a do outro monitor pode vir depois.
unsafe fn esperar_barra(nova: bool) {
    unsafe {
        let comeco = Instant::now();
        let mut esperou = nova;
        while !FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|h| IsWindowVisible(h).as_bool()) {
            if comeco.elapsed() > Duration::from_secs(120) {
                return;
            }
            esperou = true;
            std::thread::sleep(Duration::from_millis(100));
        }
        // Mesma folga usada quando o Explorer reinicia.
        if esperou || GetTickCount64() < 180_000 {
            std::thread::sleep(Duration::from_millis(1500));
        }
    }
}

fn rodar() -> Result<()> {
    unsafe {
        let (nasceu, chegou) = (GetTickCount64(), Instant::now());
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let quieto = opcoes::tem(janela::QUIETO);
        let renasceu = renascer::esperar_pai();
        let build = opcoes::windows_build();
        if build < opcoes::MINIMO {
            registrar(&format!("Windows {build}: antigo demais"));
            if !quieto {
                avisar(fala("O Pear Glass precisa do Windows 11 versão 22H2 ou mais nova.", "Pear Glass needs Windows 11 version 22H2 or newer."));
            }
            return Ok(());
        }
        let Some(vivo) = tap::Vivo::novo()? else {
            // Ja ligado: so abre os ajustes da copia que esta rodando.
            if quieto {
                return Ok(());
            }
            if let Ok(h) = FindWindowW(w!("LiquidWindowsControle"), None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                PostMessageW(Some(h), MSG_PAINEL, WPARAM(0), LPARAM(0))?;
            }
            return Ok(());
        };
        if quieto && std::fs::read_to_string(parado()).is_ok_and(|v| v == tap::versao()) {
            registrar("parado pelo freio: abra o programa na mao para tentar de novo");
            return Ok(());
        }
        let _ = std::fs::remove_file(parado());
        let mut vivo = Some(vivo);
        let mut aj = Ajustes::ler();
        linguas::usar(aj.lingua);
        R.with(|r| {
            r.painel.set(!quieto);
            r.msg_barra_criada.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        });
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let classe = w!("LiquidWindowsControle");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(controle), hInstance: inst, lpszClassName: classe, ..Default::default() });
        let ctl = CreateWindowExW(WS_EX_TOOLWINDOW, classe, w!("Pear Glass"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
        // A DLL sinaliza este evento quando o Windows tenta mostrar o volume dele.
        let ev_volume = CreateEventW(None, false, false, w!("Local\\LiquidWindows.Volume"))?;
        // Aberto na mao, um erro aparece na hora; no inicio do Windows, espera ate dois minutos.
        let vezes = if quieto { 480 } else { 1 };
        let pausa = Duration::from_millis(250);
        if quieto {
            esperar_barra(renasceu);
        }
        let mut som = insistir(vezes, pausa, || Som::novo(ctl, MSG_VOLUME, MSG_TROCA_SOM))?;
        let mut doca = None;
        montar_docas(&mut doca, &mut aj, ctl);
        let mut cena = Some(insistir(vezes, pausa, || Cena::montar(doca.as_mut(), aj.vidro))?);
        // O vidro ja esta montado por baixo antes de a barra ficar transparente.
        let diagnostico = opcoes::valor("--registro").unwrap_or_default().to_owned();
        insistir(vezes, pausa, || tap::aplicar(&diagnostico, aj.vidro))?;
        registrar(&format!("Pear Glass {} no Windows {build}, {} barra(s), {}", env!("CARGO_PKG_VERSION"),
            cena.as_ref().map_or(0, |c| c.barras.len()), cena.as_ref().map_or("", |c| &c.gpu.nome)));
        if quieto {
            registrar(&format!("início: aberto {:.1}s e vidro {:.1}s depois de o Windows ligar", nasceu as f64 / 1000.0, GetTickCount64() as f64 / 1000.0));
        }
        // Aviso de barra nova que chegou durante a espera: ela ja esta com vidro.
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
        R.with(|r| r.explorer_novo.set(false));
        inicio::atualizar();
        let icone = janela::icone()?;
        bandeja(ctl, icone, NIM_ADD);

        let mut casas = Casas::nova(&diagnostico);
        let mut pastas = pastas::Pastas::nova(&diagnostico);
        let mut escuras = janela::pastas_escuras();
        let medidor = medidor::Medidor::novo();
        let mut musica = musica::Musica::nova(ctl, MSG_MUSICA, opcoes::valor("--sessao").map(str::to_owned));
        let mut claro = janela::tema_claro();
        let mut antes = Instant::now();
        let mut conferido: Option<Instant> = None;
        let mut refazer_em: Option<Instant> = None;
        let mut animando = false;
        let mut freio = Freio::novo(3, Duration::from_secs(90)).com(renascer::quedas(chegou));
        let mut falhas = 0u32;
        let mut parou = false;
        // Ha imagem esperando na fila, e a partir de quando pode ser usada.
        let mut imagem: Option<Instant> = None;
        let mut botao = false;
        // Para quais escolhas as docks de agora foram feitas. `None` = conferir de novo.
        let mut docas_de = Some((aj.dock, aj.dock2));
        // Com o vidro do Windows, ou so as docks.
        let mut vidro_de = aj.vidro;
        // Ate quando procurar o volume do Windows para tira-lo de cima da dock.
        let mut subir_volume: Option<Instant> = None;
        let mut olhou_barra: Option<Instant> = None;
        let mut abertas: Vec<(isize, RECT)> = Vec::new();
        let (mut olhou, mut moveu): (Option<Instant>, Option<Instant>) = (None, None);
        let mut gravado = aj;
        // Posicao do painel enquanto a cena e refeita.
        let mut reabrir = renascer::reabrir();
        loop {
            let espera = match &cena {
                _ if animando => 0,
                Some(c) if c.volume.ativo() => (c.volume.espera() * 1000.0).min(50.0) as u32,
                Some(c) if c.barras.iter().any(|b| !b.oculta) || c.docks.iter().any(|d| !d.oculta) => 50,
                _ => 250,
            };
            // Esperando um clique que o efeito precisa pegar na hora.
            let espera = if cena.as_ref().is_some_and(|c| c.genio.as_ref().is_some_and(|g| g.atenta())) { espera.min(8) } else { espera };
            let espera = imagem.map_or(espera, |t| espera.min(t.saturating_duration_since(Instant::now()).as_millis() as u32 + 1));
            let sinal = MsgWaitForMultipleObjectsEx(Some(&[ev_volume]), espera, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let agora = Instant::now();
            let dt = (agora - antes).as_secs_f32().min(0.05);
            antes = agora;

            let (tema, papel) = R.with(|r| (r.tema.take(), r.papel.take()));
            let (sair, novo, refazer, quadro, mut volume, troca, mut abrir) = R.with(|r| {
                (r.sair.take(), r.explorer_novo.take(), r.refazer.take(), r.quadro.take(), r.volume.take(), r.troca_som.take(), r.painel.take())
            });
            let (espaco, dock_nova, trocar_dock, trocar_lupa, trocar_idioma) = R.with(|r| (r.espaco.take(), r.dock.take(), r.trocar_dock.take(), r.trocar_lupa.take(), r.trocar_idioma.take()));
            // Com a dock, so ela se ajusta: refazer tudo prenderia memoria da placa a cada aviso.
            // Se a barra tiver mudado mesmo, a conferencia de sempre percebe.
            let lugar = espaco && doca.is_some();
            let refazer = refazer || espaco && doca.is_none();
            // Antes de qualquer desvio, para o pedido e a lista nao se perderem com a cena desmontada.
            aj.dock ^= trocar_dock;
            let tirar = R.with(|r| r.tirar_dock.take());
            aj.dock &= tirar & 1 == 0;
            aj.dock2 &= tirar & 2 == 0;
            aj.lupa ^= trocar_lupa;
            aj.idioma ^= trocar_idioma;
            let mut dock_mudou = dock_nova && doca.as_mut().is_some_and(|d| d.ouvir());
            dock_mudou |= doca.as_mut().is_some_and(|d| d.usar_lupa(aj.lupa));
            dock_mudou |= doca.as_mut().is_some_and(|d| d.usar_idioma(aj.idioma));
            dock_mudou |= doca.as_mut().is_some_and(|d| d.olhar(|| som.ler(), claro, volume || sinal == WAIT_OBJECT_0 || tema || troca, agora));
            // Antes do desvio da cena desmontada: sem dock na tela a barra do Windows tem que voltar.
            if olhou_barra.is_none_or(|t| agora - t > Duration::from_millis(150))
                && let Some(d) = &mut doca
            {
                olhou_barra = Some(agora);
                for t in &mut d.telas {
                    let palco = cena.as_ref().and_then(|c| c.docks.iter().find(|p| p.nativa == t.nativa));
                    if !t.cuidar_barra(palco, agora) {
                        registrar("dock: o Windows nao deixou esconder a barra");
                        *t.chave(&mut aj) = false;
                    }
                }
            }
            volume |= sinal == WAIT_OBJECT_0;
            if sair {
                break;
            }
            if troca {
                som.religar();
            }
            if tema {
                claro = janela::tema_claro();
                escuras = janela::pastas_escuras();
            }
            // Com a barra desmontada tambem: as pastas nao dependem dela.
            pastas.cuidar((aj.vidro && aj.pastas && escuras && vivo.is_some()).then_some((aj.fosco_pasta, aj.tinta(), aj.luz)), agora);
            toque::SEGUE.store(aj.luz, std::sync::atomic::Ordering::Relaxed);
            if novo && freio.caiu(agora) {
                registrar("o Explorer reiniciou varias vezes seguidas: o vidro parou");
                let _ = tap::gravar(&parado(), tap::versao().as_bytes());
                parou = true;
                break;
            }
            if novo {
                // O Explorer reiniciou: espera a barra terminar de nascer.
                reabrir = cena.as_ref().and_then(|c| c.painel.as_ref()).and_then(|p| p.guardar()).or(reabrir);
                match renascer::abrir(&freio.idades(agora), reabrir) {
                    Ok(()) => {
                        registrar("o Explorer reiniciou: uma copia nova assume");
                        break;
                    }
                    Err(e) => registrar(&format!("copia nova: {e}")),
                }
                cena = None;
                if let Some(d) = &mut doca {
                    d.esconder();
                    d.esquecer_barra();
                }
                refazer_em = Some(agora + Duration::from_millis(1500));
                bandeja(ctl, icone, NIM_ADD);
            } else if refazer {
                registrar("refazer: a tela ou o tema mudou");
                claro = janela::tema_claro();
                refazer_em.get_or_insert(agora + Duration::from_millis(400));
            }
            if refazer_em.is_some_and(|t| agora >= t) {
                reabrir = cena.as_ref().and_then(|c| c.painel.as_ref()).and_then(|p| p.guardar()).or(reabrir);
                drop(cena.take());
                doca.iter_mut().for_each(|d| d.esconder());
                montar_docas(&mut doca, &mut aj, ctl);
                docas_de = Some((aj.dock, aj.dock2));
                vidro_de = aj.vidro;
                let nova = Cena::montar(doca.as_mut(), aj.vidro).and_then(|c| {
                    if vivo.is_none() {
                        vivo = tap::Vivo::novo()?;
                        if vivo.is_none() {
                            // Abriram outra copia enquanto esta se recuperava: duas brigariam pela barra.
                            R.with(|r| r.sair.set(true));
                            return Err(Error::new(E_FAIL, "outra copia ja esta aberta"));
                        }
                    }
                    tap::aplicar(&diagnostico, aj.vidro).map(|_| c)
                });
                match nova {
                    Ok(c) => {
                        cena = Some(c);
                        refazer_em = None;
                        falhas = 0;
                    }
                    Err(e) => {
                        falhas += 1;
                        if falhas <= 5 {
                            registrar(&format!("refazer: {e}"));
                        }
                        // Sem vidro por baixo, a barra transparente ficaria ilegivel: devolve a original e tenta com calma.
                        if falhas == 5 {
                            vivo = None;
                            casas = Casas::nova(&diagnostico);
                            // A barra do Windows tambem volta; a dock renasce com a cena.
                            drop(doca.take());
                        }
                        refazer_em = Some(agora + Duration::from_secs(if falhas < 5 { 2 } else { 20 }));
                    }
                }
                conferido = None;
            }
            let Some(c) = &mut cena else {
                (animando, imagem) = (false, None);
                // O pedido espera a cena ficar pronta.
                R.with(|r| r.painel.set(abrir));
                continue;
            };

            if docas_de != Some((aj.dock, aj.dock2)) {
                montar_docas(&mut doca, &mut aj, ctl);
                docas_de = Some((aj.dock, aj.dock2));
                c.docks.retain(|p| doca.as_ref().is_some_and(|d| d.telas.iter().any(|t| t.nativa == p.nativa)));
                c.gpu.liberar();
            }
            if vidro_de != aj.vidro {
                if !aj.vidro {
                    // Primeiro o Windows recupera o fundo dele, depois o nosso sai.
                    tap::vidro(false);
                    std::thread::sleep(Duration::from_millis(120));
                    c.barras.clear();
                    c.soltos.clear();
                    c.gpu.liberar();
                } else {
                    match barras_de_vidro(&c.gpu) {
                        Ok(b) => {
                            c.barras = b;
                            tap::vidro(true);
                        }
                        Err(e) => {
                            registrar(&format!("vidro: {e}"));
                            aj.vidro = false;
                        }
                    }
                }
                vidro_de = aj.vidro;
                conferido = None;
            }
            doca.iter_mut().for_each(|d| d.usar_fator(aj.fator()));
            let mudou_de_lado = doca.as_mut().is_some_and(|d| d.usar_beira(aj.lado));
            let mut caidas = Vec::new();
            if let Some(d) = &mut doca {
                let (comum, telas) = (&mut d.comum, &mut d.telas);
                for t in telas {
                    let tem = c.docks.iter().any(|p| p.nativa == t.nativa);
                    if tem && !lugar && !mudou_de_lado || t.caiu_em.is_some_and(|q| agora - q <= Duration::from_secs(2)) || !t.viva() {
                        continue;
                    }
                    let (chao, mudou) = t.lugar();
                    if mudou || mudou_de_lado || !tem {
                        c.docks.retain(|p| p.nativa != t.nativa);
                        c.gpu.liberar();
                        match t.palco(comum, &c.gpu, chao) {
                            Ok(p) => c.docks.push(p),
                            Err(e) => caidas.push((t.nativa, e)),
                        }
                    }
                }
            }
            // O volume nasce de cima da dock quando ela existe, e da barra quando nao.
            let teto = teto(&c.docks);
            if let (Some(t), Some(_)) = (teto, c.teto)
                && teto != c.teto
            {
                c.teto = teto;
                c.volume.encostar(t);
            } else if teto != c.teto
                && let Some(b) = barra::nativas().first()
            {
                c.teto = teto;
                match Volume::novo(&c.gpu, *b, teto) {
                    Ok(v) => c.volume = v,
                    Err(e) => registrar(&format!("volume: {e}")),
                }
            }
            if dock_mudou {
                c.docks.iter_mut().for_each(|p| p.suja = true);
            }

            if tema {
                c.sujar();
            }
            if papel {
                c.trocou = Some(agora);
            }
            abrir |= reabrir.is_some();
            if abrir {
                if let Some(p) = &c.painel {
                    p.trazer();
                } else if let Some(b) = barra::nativas().first() {
                    match Painel::novo(&c.gpu, *b, icone, reabrir, &aj) {
                        Ok(p) => c.painel = Some(p),
                        Err(e) => registrar(&format!("painel: {e}")),
                    }
                }
                reabrir = None;
            }
            if let Some(p) = &mut c.painel {
                let antes = aj;
                let pedido = p.atender(&mut aj);
                p.seguir_janela(&c.gpu);
                if let Some(l) = pedido.iniciar {
                    inicio::ligar(l);
                    p.conferir_inicio();
                }
                if aj.lingua != antes.lingua {
                    linguas::usar(aj.lingua);
                    p.suja = true;
                    doca.iter_mut().for_each(|d| d.arrumar());
                }
                if aj != antes {
                    c.barras.iter_mut().for_each(|b| b.suja = true);
                    c.soltos.iter_mut().for_each(|k| k.suja = true);
                    c.docks.iter_mut().for_each(|d| d.suja = true);
                    if aj.ao_vivo != antes.ao_vivo {
                        c.ajustar_captura(ctl, aj.ao_vivo);
                    }
                }
                if pedido.fechar {
                    c.painel = None;
                    c.gpu.liberar();
                }
                if pedido.desfazer {
                    break;
                }
            }

            if conferido.is_none_or(|t| agora - t > Duration::from_millis(250)) {
                conferido = Some(agora);
                let mesmas = !vidro_de || barra::nativas().len() == c.barras.len();
                let a_vista = |c: &Cena| c.barras.iter().filter(|b| !b.oculta).count();
                let antes = a_vista(c);
                let inteiras = c.barras.iter_mut().all(|b| b.conferir());
                if a_vista(c) > antes {
                    // Escondida ela nao dava medida: sem isto voltaria emendada por alguns segundos.
                    medidor.agora();
                }
                if !(inteiras && mesmas) {
                    if refazer_em.is_none() {
                        registrar(&format!("refazer: barras inteiras {inteiras}, a mesma conta {mesmas}"));
                    }
                    refazer_em.get_or_insert(agora + Duration::from_millis(300));
                }
                c.docks.retain_mut(|d| d.conferir());
                // Uma barra que nasceu depois das outras (monitor ligado agora, Explorer novo).
                if doca.as_ref().map_or(0, |d| d.telas.len()) != alvos(&aj).len() {
                    docas_de = None;
                }
                if let Err(e) = c.gpu.dev.GetDeviceRemovedReason() {
                    registrar(&format!("placa de video: {e}"));
                    refazer_em.get_or_insert(agora + Duration::from_millis(500));
                }
                // Voltou de minimizado.
                if let Some(p) = c.painel.as_mut().filter(|p| p.dormiu && p.visivel()) {
                    (p.dormiu, p.vazio) = (false, true);
                }
                c.gpu.cuidar(agora);
                atras::cuidar(&c.gpu);
                // Uma captura que nasce agora morreria com a cena, e a memoria dela ficaria presa.
                if refazer_em.is_none() {
                    c.cobrar_papel(ctl, aj.ao_vivo, agora);
                    c.ajustar_captura(ctl, aj.ao_vivo);
                }
                // Grava aqui, no maximo 4 vezes por segundo, e nao a cada pixel arrastado.
                if aj != gravado {
                    gravado = aj;
                    if let Err(e) = aj.gravar() {
                        registrar(&format!("config: {e}"));
                    }
                }
            }
            if quadro || c.falta_fundo() || imagem.is_some_and(|t| agora >= t) {
                imagem = c.receber(agora).map(|d| agora + d);
            }
            // Sem leitura (fone desligado agora mesmo), procura o dispositivo de novo antes de desistir.
            // Sem o vidro, o volume e o do Windows.
            if volume && som.ler().is_none() {
                som.religar();
            }
            if volume
                && aj.vidro
                && let Some((n, mudo)) = som.ler()
                && !controle_aberto()
            {
                c.volume.mostrar(&c.gpu, n, mudo);
            }

            if volume && !aj.vidro {
                subir_volume = Some(agora + Duration::from_millis(500));
            }
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let tecla = GetAsyncKeyState(VK_LBUTTON.0 as i32);
            let apertado = tecla < 0;
            // O bit de baixo conta o clique rapido, que comecou e acabou entre duas olhadas.
            let clicou = (apertado || tecla & 1 != 0) && !botao;
            botao = apertado;
            animando = false;
            if let Some(t) = subir_volume {
                match c.docks.iter().find(|d| d.principal && d.embaixo()) {
                    Some(d) if agora < t && !aj.vidro => {
                        janela::subir_volume(d.nativa, d.teto());
                        animando = true;
                    }
                    _ => subir_volume = None,
                }
            }
            let mut erro = None;
            // Paineis do Windows (calendario, internet...): o vidro entra por baixo deles.
            let [r, g, b, forca] = aj.tinta();
            let paineis = aj.vidro && aj.paineis;
            let fundo = (aj.vidro && aj.configuracoes && escuras).then(|| (pastas::tom(aj.tinta()), aj.fosco_pasta));
            casas.cuidar(paineis, fundo, agora, [r, g, b, forca, claro as u8 as f32]);
            casas.olhar(agora);
            animando |= paineis && casas.pressa();
            if !paineis {
                c.soltos.clear();
            } else if c.soltos.is_empty()
                && let Some(b) = c.barras.first()
            {
                // Todas ou nenhuma, como as barras.
                match [Faixa::Paineis, Faixa::Previa, Faixa::Iniciar, Faixa::Menus].into_iter().map(|f| Coluna::nova(b.area, b.esc, f)).collect::<Result<_>>() {
                    Ok(v) => c.soltos = v,
                    Err(e) => erro = Some(e),
                }
            }
            let mut renovou = false;
            let parada = c.captura.as_ref().is_some_and(|x| x.parada(agora));
            for k in &mut c.soltos {
                renovou |= k.seguir(&c.gpu, &casas, p, parada);
            }
            if renovou && refazer_em.is_none() {
                c.ajustar_captura(ctl, aj.ao_vivo);
                if c.falta_fundo() {
                    imagem = c.receber(agora).map(|d| agora + d);
                }
            }
            let coluna_viva = c.soltos.iter().any(|k| k.atenta());
            musica.ligar(aj.vidro && aj.musica);
            medidor.ligar((aj.ilhas || c.barras.iter().any(|b| b.tem_musica())) && c.barras.iter().any(|b| !b.oculta));
            // Olha as janelas 20 vezes por segundo; enquanto uma se move, a cada quadro.
            let seguindo = moveu.is_some_and(|t| agora - t < Duration::from_millis(400));
            let acompanhar = coluna_viva || c.docks.iter().any(|d| !d.oculta) || aj.janelas && c.barras.iter().any(|b| !b.oculta);
            if acompanhar && (seguindo || olhou.is_none_or(|t| agora - t >= Duration::from_millis(45))) {
                olhou = Some(agora);
                let novas = atras::abertas();
                if novas != abertas {
                    abertas = novas;
                    if let Some(g) = &mut c.genio {
                        g.ver(&abertas);
                    }
                    moveu = Some(agora);
                }
            }
            animando |= acompanhar && seguindo;
            for b in &mut c.barras {
                animando |= b.deslizar(agora);
                b.acompanhar(&c.gpu, aj.janelas.then_some(&abertas[..]), seguindo, ctl, MSG_QUADRO, dt);
                b.ouvir(&c.gpu, &musica);
                if let Some(a) = b.pedido(p, clicou) {
                    musica.fazer(a);
                }
                let grupos = if aj.ilhas || b.tem_musica() { medidor.grupos(b.nativa) } else { None };
                animando |= b.moldar(dt, grupos, aj.ilhas);
                animando |= b.mover(dt, p, clicou);
                erro = erro.or(b.desenhar(&c.gpu, claro, &aj).err());
            }
            if let Some(d) = &mut doca {
                let (comum, telas) = (&mut d.comum, &mut d.telas);
                for t in telas {
                    let Some(k) = c.docks.iter_mut().find(|k| k.nativa == t.nativa) else { continue };
                    k.apertado = apertado;
                    k.acompanhar(&c.gpu, &casas, &abertas, aj.janelas, seguindo, ctl, MSG_QUADRO, dt, aj.fator(), aj.encolhe);
                    match t.quadro(comum, &c.gpu, k, dt, claro, &aj, p, clicou) {
                        Ok(v) => animando |= v,
                        Err(e) => caidas.push((t.nativa, e)),
                    }
                }
            }
            // So existe com uma dock na tela, que e para onde as janelas vao.
            let quer = aj.genio && !c.docks.is_empty();
            if quer != c.genio.is_some() || c.genio.as_ref().is_some_and(|g| g.estragado()) {
                c.genio = None;
                if quer {
                    match Genio::novo(&c.gpu) {
                        Ok(mut g) => {
                            g.ver(&abertas);
                            c.genio = Some(g);
                        }
                        Err(e) => {
                            registrar(&format!("genio: {e}"));
                            aj.genio = false;
                        }
                    }
                }
            }
            if let (Some(g), Some(d)) = (&mut c.genio, &doca) {
                let docks = &c.docks;
                animando |= g.cuidar(|h, r| {
                    let m = MonitorFromRect(r, MONITOR_DEFAULTTONEAREST);
                    let t = d.telas.iter().find(|t| MonitorFromWindow(t.nativa, MONITOR_DEFAULTTONEAREST) == m)?;
                    t.destino(docks.iter().find(|k| k.nativa == t.nativa)?, h)
                }, p, apertado, escuras, agora);
            }
            // Uma dock caiu sozinha: o resto do vidro, e a do outro monitor, continuam. Tenta de novo com calma, e desiste na terceira seguida.
            for (h, e) in caidas {
                registrar(&format!("dock: {e}"));
                c.docks.retain(|p| p.nativa != h);
                c.gpu.liberar();
                if let Some(t) = doca.iter_mut().flat_map(|d| &mut d.telas).find(|t| t.nativa == h)
                    && t.caiu(agora)
                {
                    *t.chave(&mut aj) = false;
                }
            }
            for k in &mut c.soltos {
                k.mover(dt, p, clicou);
                k.acompanhar(&c.gpu, &abertas, seguindo, ctl, MSG_QUADRO, dt);
                match k.quadro(&c.gpu, dt, claro, &aj, &casas) {
                    Ok(v) => animando |= v,
                    Err(e) => erro = Some(e),
                }
            }
            if let Some(t) = &mut c.painel {
                match t.quadro(&c.gpu, dt, &aj, claro, escuras, p, clicou) {
                    Ok(v) => animando |= v,
                    Err(e) => erro = Some(e),
                }
            }
            match c.volume.quadro(&c.gpu, dt, claro, &aj) {
                Ok(v) => animando |= v,
                Err(e) => erro = Some(e),
            }
            if let Some(x) = c.volume.pingo.take() {
                match (c.docks.iter_mut().find(|d| d.principal), c.barras.first_mut()) {
                    (Some(d), _) => d.pingar(x),
                    (None, Some(b)) => b.pingar(x),
                    _ => {}
                }
            }
            if let Some(e) = erro {
                registrar(&format!("desenho: {e}"));
                refazer_em.get_or_insert(agora + Duration::from_millis(500));
                animando = false;
            }
            if animando {
                let _ = DwmFlush();
            }
        }
        if aj != gravado {
            let _ = aj.gravar();
        }
        bandeja(ctl, icone, NIM_DELETE);
        // Primeiro a barra volta a ter fundo, depois o vidro some.
        drop(vivo);
        drop(casas);
        drop(pastas);
        std::thread::sleep(Duration::from_millis(120));
        drop(cena);
        drop(doca);
        drop(som);
        let _ = DestroyIcon(icone);
        if parou {
            avisar(fala("O Explorer do Windows reiniciou várias vezes seguidas, então o Pear Glass parou e devolveu a barra original.\n\nAbra o programa de novo para tentar outra vez.",
                "Windows Explorer restarted several times in a row, so Pear Glass stopped and restored the original taskbar.\n\nOpen the program again to retry."));
        }
        Ok(())
    }
}

fn barras_de_vidro(gpu: &Gpu) -> Result<Vec<Barra>> {
    barra::nativas().iter().map(|h| Barra::nova(gpu, *h)).collect()
}

/// De onde o volume nasce, quando o monitor principal tem dock.
fn teto(docks: &[Palco]) -> Option<i32> {
    docks.iter().find(|d| d.principal).map(|d| d.teto())
}

/// As barras do Windows que dao lugar a uma dock.
fn alvos(aj: &Ajustes) -> Vec<Alvo> {
    let principal = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok();
    barra::nativas().into_iter().map(|h| (h, Some(h) == principal)).filter(|a| if a.1 { aj.dock } else { aj.dock2 }).collect()
}

/// Uma dock em cada monitor escolhido. Sem ela o resto funciona igual: um defeito so nela fica anotado.
fn montar_docas(doca: &mut Option<Doca>, aj: &mut Ajustes, ctl: HWND) {
    let quer = alvos(aj);
    if doca.as_ref().is_some_and(|d| quer.is_empty() || !d.serve(&quer)) {
        drop(doca.take());
    }
    let r = match doca {
        Some(d) => d.usar_telas(&quer),
        None if quer.is_empty() => Ok(()),
        None => Doca::nova(&quer, ctl, MSG_DOCK, aj.lupa, aj.idioma, aj.lado, aj.fator()).map(|d| *doca = Some(d)),
    };
    if let Err(e) = r {
        registrar(&format!("dock: {e}"));
        drop(doca.take());
        (aj.dock, aj.dock2) = (false, false);
    }
    R.with(|r| r.tem_dock.set(aj.dock));
}

/// O painel rapido do Windows ja mostra o proprio volume; nao precisa de dois.
fn controle_aberto() -> bool {
    unsafe { FindWindowW(w!("ControlCenterWindow"), None).is_ok_and(|h| IsWindowVisible(h).as_bool()) }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn insiste_ate_o_windows_ficar_pronto() {
        let mut n = 0;
        let r = insistir(5, Duration::ZERO, || { n += 1; if n < 4 { Err(Error::new(E_FAIL, "ainda nao")) } else { Ok(n) } });
        assert_eq!(r.unwrap(), 4);
        let mut n = 0;
        assert!(insistir(1, Duration::ZERO, || -> Result<()> { n += 1; Err(Error::new(E_FAIL, "nao")) }).is_err());
        assert_eq!(n, 1);
    }
}
