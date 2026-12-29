//! Quais apps aparecem na dock e o que fazer com eles.
//! So a thread STA fala com o Shell. A dock troca mensagens com ela, ate para sair.
use super::{genio, tipos::{App, Icone, Novidade, Pedido}};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs, io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::SeqCst}, mpsc::{self, Receiver, Sender}},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        Storage::{EnhancedStorage::PKEY_AppUserModel_ID, FileSystem::*, Packaging::Appx::GetApplicationUserModelId},
        System::{Com::{*, StructuredStorage::*}, Diagnostics::ToolHelp::*, LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Accessibility::*, Shell::{*, PropertiesSystem::*}, WindowsAndMessaging::*},
    },
};

const EXPLORADOR: &str = "Microsoft.Windows.Explorer";
const RAJADA: Duration = Duration::from_millis(60);
const CONFERENCIA: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Sinal {
    janela: AtomicIsize,
    fim: AtomicBool,
}

impl Sinal {
    fn acordar(&self) {
        let h = self.janela.load(SeqCst);
        if h != 0 {
            // Antes de criar a janela a thread ainda vai ler a fila de qualquer jeito.
            unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_NULL, WPARAM(0), LPARAM(0)); }
        }
    }
}

pub struct Apps {
    sinal: Arc<Sinal>,
    enviar: Sender<Pedido>,
    receber: Receiver<Novidade>,
}

impl Apps {
    /// lista = arquivo com os fixados; lado = lado do icone em pixels; a cada novidade faz PostMessageW(avisar, msg, 0, 0).
    pub fn novo(lista: PathBuf, lado: u32, avisar: isize, msg: u32) -> Self {
        let (enviar, pedidos) = mpsc::channel();
        let (saida, receber) = mpsc::channel();
        let sinal = Arc::new(Sinal::default());
        let s = sinal.clone();
        let _ = thread::Builder::new().name("apps".into()).spawn(move || {
            if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                return;
            }
            if let Some(h) = criar_janela() {
                s.janela.store(h.0 as isize, SeqCst);
                let mut dock = Dock::nova(lista, lado, avisar, msg, saida);
                dock.rodar(&s, pedidos);
                s.janela.store(0, SeqCst);
                unsafe {
                    let _ = DeregisterShellHookWindow(h);
                    let _ = DestroyWindow(h);
                }
            }
            unsafe { CoUninitialize(); }
        });
        Self { sinal, enviar, receber }
    }

    /// Tudo que chegou desde a ultima vez. Nunca bloqueia.
    pub fn novidades(&self) -> Vec<Novidade> {
        self.receber.try_iter().collect()
    }

    pub fn pedir(&self, p: Pedido) {
        if self.enviar.send(p).is_ok() {
            self.sinal.acordar();
        }
    }
}

impl Drop for Apps {
    fn drop(&mut self) {
        self.sinal.fim.store(true, SeqCst);
        self.sinal.acordar();
    }
}

// O COM pode bombear mensagens dentro de uma consulta. O callback so anota o evento.
#[derive(Default)]
struct Eventos {
    shell: u32,
    mudou: bool,
    criadas: Vec<isize>,
    atencao: Vec<(isize, bool)>,
    sumiram: HashSet<isize>,
}

thread_local!(static EVENTOS: RefCell<Eventos> = RefCell::default());

unsafe extern "system" fn receber(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let shell = EVENTOS.with_borrow_mut(|e| {
        if m != e.shell || m == 0 {
            return false;
        }
        match w.0 as u32 {
            HSHELL_WINDOWCREATED => e.criadas.push(l.0),
            HSHELL_REDRAW => (),
            HSHELL_WINDOWDESTROYED => {
                e.sumiram.insert(l.0);
                e.criadas.retain(|&h| h != l.0);
                e.atencao.retain(|&(h, _)| h != l.0);
            }
            HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED => e.atencao.push((l.0, false)),
            HSHELL_FLASH => e.atencao.push((l.0, true)),
            _ => return true,
        }
        e.mudou = true;
        true
    });
    if shell || m == WM_CLOSE {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
}

unsafe extern "system" fn ocultacao(_: HWINEVENTHOOK, _: u32, _: HWND, objeto: i32, _: i32, _: u32, _: u32) {
    if objeto == 0 {
        EVENTOS.with_borrow_mut(|e| e.mudou = true);
    }
}

fn criar_janela() -> Option<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let classe = w!("PearGlassApps");
        RegisterClassW(&WNDCLASSW { hInstance: inst, lpszClassName: classe, lpfnWndProc: Some(receber), ..Default::default() });
        // HWND_MESSAGE nao recebe as notificacoes do Shell.
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, classe, w!(""), WS_POPUP,
            0, 0, 0, 0, None, None, Some(inst), None).ok()?;
        let shell = RegisterWindowMessageW(w!("SHELLHOOK"));
        EVENTOS.with_borrow_mut(|e| e.shell = shell);
        let _ = RegisterShellHookWindow(h);
        Some(h)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Fixo {
    id: String,
    nome: String,
}

fn normalizar(id: &str, pasta: impl FnOnce(&str) -> Option<String>) -> String {
    let id = id.trim().replace('/', "\\");
    if let Some((guid, resto)) = id.split_once('\\')
        && guid.starts_with('{') && guid.ends_with('}')
        && let Some(base) = pasta(guid)
    {
        return format!("{}\\{}", base.trim_end_matches('\\'), resto.trim_start_matches('\\'));
    }
    id
}

fn chave(id: &str) -> String {
    id.to_lowercase()
}

fn tomar_texto(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    unsafe {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s.filter(|s| !s.trim().is_empty())
    }
}

fn pasta_conhecida(guid: &str) -> Option<String> {
    unsafe {
        let g = CLSIDFromString(&HSTRING::from(guid)).ok()?;
        tomar_texto(SHGetKnownFolderPath(&g, KF_FLAG_DEFAULT, None).ok()?)
    }
}

fn valido(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control)
}

fn ler(bytes: &[u8], pasta: impl Fn(&str) -> Option<String>) -> Vec<Fixo> {
    let mut vistos = HashSet::new();
    bytes.split(|&b| b == b'\n').filter_map(|linha| {
        let linha = std::str::from_utf8(linha).ok()?.trim_start_matches('\u{feff}').trim_end_matches('\r');
        let (id, nome) = linha.split_once('\t')?;
        if !valido(id) || !valido(nome) {
            return None;
        }
        let id = normalizar(id, &pasta);
        vistos.insert(chave(&id)).then(|| Fixo { id, nome: nome.trim().into() })
    }).collect()
}

fn escrever(fixos: &[Fixo]) -> String {
    let mut texto = String::new();
    for f in fixos {
        if valido(&f.id) && valido(&f.nome) {
            texto.push_str(&f.id);
            texto.push('\t');
            texto.push_str(&f.nome);
            texto.push('\n');
        }
    }
    texto
}

fn gravar(lista: &Path, fixos: &[Fixo]) -> io::Result<()> {
    if let Some(dir) = lista.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut nome = lista.as_os_str().to_owned();
    // Ao trocar de dock a thread velha ainda pode estar gravando.
    static VEZ: AtomicU32 = AtomicU32::new(0);
    nome.push(format!(".{}.{}.tmp", std::process::id(), VEZ.fetch_add(1, SeqCst)));
    let tmp = PathBuf::from(nome);
    let mut arquivo = fs::File::create(&tmp)?;
    let resultado = arquivo.write_all(escrever(fixos).as_bytes()).and_then(|_| arquivo.sync_all());
    drop(arquivo);
    let resultado = resultado.and_then(|_| fs::rename(&tmp, lista));
    if resultado.is_err() {
        let _ = fs::remove_file(tmp);
    }
    resultado
}

fn propriedade(loja: &IPropertyStore) -> Option<String> {
    unsafe {
        let mut valor = loja.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let s = PropVariantToStringAlloc(&valor).ok().and_then(tomar_texto);
        let _ = PropVariantClear(&mut valor);
        s.filter(|s| valido(s))
    }
}

fn atalho(caminho: &Path) -> Option<Fixo> {
    let nome = caminho.file_stem()?.to_string_lossy().into_owned();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let arquivo: IPersistFile = link.cast().ok()?;
        arquivo.Load(&HSTRING::from(caminho.as_os_str()), STGM_READ).ok()?;
        let id = if let Some(id) = link.cast::<IPropertyStore>().ok().as_ref().and_then(propriedade) {
            id
        } else if nome.eq_ignore_ascii_case("File Explorer") {
            EXPLORADOR.into()
        } else {
            // Resolve pode mostrar uma caixa de dialogo ou esperar pela rede.
            let mut buf = vec![0u16; 32768];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
            let alvo = texto_z(&buf);
            if !Path::new(&alvo).is_absolute() {
                return None;
            }
            if arquivo_exe(&alvo).eq_ignore_ascii_case("explorer.exe") { EXPLORADOR.into() } else { alvo }
        };
        let id = normalizar(&id, pasta_conhecida);
        let exibido = nome_de(&id, None);
        Some(Fixo { nome: if exibido == id { nome } else { exibido }, id })
    }
}

fn carregar(lista: &Path) -> Vec<Fixo> {
    match fs::read(lista) {
        Ok(bytes) => return ler(&bytes, pasta_conhecida),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(_) => return Vec::new(),
    }
    let mut fixos = Vec::new();
    let mut vistos = HashSet::new();
    if let Some(base) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(base).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        if let Ok(itens) = fs::read_dir(dir) {
            for item in itens.flatten() {
                let p = item.path();
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                    && let Some(f) = atalho(&p)
                    && vistos.insert(chave(&f.id))
                {
                    fixos.push(f);
                }
            }
        }
    }
    let _ = gravar(lista, &fixos);
    fixos
}

fn texto_z(buf: &[u16]) -> String {
    String::from_utf16_lossy(buf.split(|&x| x == 0).next().unwrap_or_default())
}

fn arquivo_exe(exe: &str) -> &str {
    Path::new(exe).file_name().and_then(|s| s.to_str()).unwrap_or(exe)
}

const HSHELL_RUDEAPPACTIVATED: u32 = HSHELL_WINDOWACTIVATED | 0x8000;
const HSHELL_FLASH: u32 = HSHELL_REDRAW | 0x8000;

/// Quem esta na frente de verdade: o Windows as vezes continua apontando para a janela que acabou de ser minimizada.
fn da_frente() -> isize {
    unsafe {
        let h = GetForegroundWindow();
        if IsIconic(h).as_bool() { 0 } else { h.0 as isize }
    }
}

fn pid_de(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); }
    pid
}

fn classe(h: HWND) -> String {
    let mut buf = [0; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn enumerar() -> Vec<(isize, u32)> {
    unsafe extern "system" fn visitar(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let pid = pid_de(h);
            if pid == 0 || pid == std::process::id() || !IsWindowVisible(h).as_bool() || h == GetShellWindow() {
                return true.into();
            }
            let estilo = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if estilo & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0
                || (estilo & WS_EX_APPWINDOW.0 == 0 && GetWindow(h, GW_OWNER).is_ok_and(|d| !d.is_invalid()))
                || GetWindowTextLengthW(h) <= 0
            {
                return true.into();
            }
            let mut oculta = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut oculta).cast(), 4);
            if oculta == 0 && !matches!(classe(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                let lista = &mut *(l.0 as *mut Vec<(isize, u32)>);
                lista.push((h.0 as isize, pid));
            }
        }
        true.into()
    }
    // EnumWindows ja entrega na ordem Z. Nao consulte o Shell de dentro do callback.
    let mut lista = Vec::new();
    unsafe { let _ = EnumWindows(Some(visitar), LPARAM(&raw mut lista as isize)); }
    lista
}

pub(super) fn processo(pid: u32) -> (Option<String>, Option<String>) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (None, None);
        };
        let mut buf = vec![0u16; 32768];
        let mut n = buf.len() as u32;
        let id = GetApplicationUserModelId(p, &mut n, Some(PWSTR(buf.as_mut_ptr())))
            .is_ok().then(|| texto_z(&buf)).filter(|s| valido(s));
        n = buf.len() as u32;
        let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n)
            .ok().and_then(|_| buf.get(..n as usize)).map(String::from_utf16_lossy);
        let _ = CloseHandle(p);
        (id, exe)
    }
}

// Mesmo sem permissao para abrir o processo, o instantaneo costuma trazer o nome.
fn executavel_restrito(pid: u32) -> Option<String> {
    unsafe {
        let foto = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut dados = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut achou = Process32FirstW(foto, &mut dados).is_ok();
        while achou && dados.th32ProcessID != pid {
            achou = Process32NextW(foto, &mut dados).is_ok();
        }
        let _ = CloseHandle(foto);
        achou.then(|| texto_z(&dados.szExeFile)).filter(|s| valido(s))
    }
}

fn processo_do_quadro(h: HWND, host: u32) -> (Option<String>, Option<String>) {
    unsafe extern "system" fn filha(h: HWND, l: LPARAM) -> BOOL {
        let pid = pid_de(h);
        if pid != 0 && classe(h) == "Windows.UI.Core.CoreWindow" {
            unsafe { *(l.0 as *mut u32) = pid; }
            return false.into();
        }
        true.into()
    }
    let mut pid = 0u32;
    unsafe { let _ = EnumChildWindows(Some(h), Some(filha), LPARAM(&raw mut pid as isize)); }
    if pid != 0 && pid != host { processo(pid) } else { (None, None) }
}

struct Janela {
    h: isize,
    id: String,
    exe: Option<String>,
    adiada: bool,
    rever: Option<Instant>,
}

fn identificar(h: isize, pid: u32) -> Janela {
    let janela = HWND(h as _);
    let classe = classe(janela);
    let adiada = unsafe { IsHungAppWindow(janela).as_bool() };
    let da_janela = if adiada {
        None
    } else {
        unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(janela) }.ok().as_ref().and_then(propriedade)
    };
    // O executavel do ApplicationFrameHost e o mesmo para apps diferentes.
    let quadro = classe == "ApplicationFrameWindow";
    let (do_processo, exe) = if quadro {
        if da_janela.is_some() { (None, None) } else { processo_do_quadro(janela, pid) }
    } else {
        processo(pid)
    };
    // Ha quadros criados antes de o app publicar a propriedade ou a janela filha.
    let rever = (quadro && da_janela.is_none() && do_processo.is_none()).then(|| Instant::now() + CONFERENCIA);
    let explorador = matches!(classe.as_str(), "CabinetWClass" | "ExploreWClass")
        && exe.as_deref().is_none_or(|p| arquivo_exe(p).eq_ignore_ascii_case("explorer.exe"));
    let id = if explorador {
        EXPLORADOR.into()
    } else if let Some(id) = da_janela.or(do_processo) {
        normalizar(&id, pasta_conhecida)
    } else if let Some(caminho) = &exe {
        caminho.clone()
    } else if quadro {
        format!("ApplicationFrameWindow-{h}")
    } else {
        // Sem acesso ao processo, ainda da para ativar, minimizar e fechar a janela.
        executavel_restrito(pid).unwrap_or_else(|| format!("{classe}-{pid}"))
    };
    Janela { h, id, exe, adiada, rever }
}

fn item(id: &str) -> Option<IShellItem> {
    let caminho = if Path::new(id).is_absolute() { id.to_owned() } else { format!(r"shell:AppsFolder\{id}") };
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(caminho), None).ok() }
}

fn descricao(exe: &str) -> Option<String> {
    let caminho = HSTRING::from(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(&caminho, None);
        if n == 0 || n > 4 * 1024 * 1024 {
            return None;
        }
        let mut dados = vec![0u32; (n as usize).div_ceil(4)];
        GetFileVersionInfoW(&caminho, None, n, dados.as_mut_ptr().cast()).ok()?;
        let mut p = std::ptr::null_mut();
        let mut tam = 0;
        let base = dados.as_ptr().cast();
        if !VerQueryValueW(base, w!("\\VarFileInfo\\Translation"), &mut p, &mut tam).as_bool() || p.is_null() {
            return None;
        }
        // A tabela de idiomas tem tamanho em bytes; cada texto, em caracteres.
        let idiomas = std::slice::from_raw_parts(p.cast::<u16>(), tam as usize / 2);
        for par in idiomas.chunks_exact(2) {
            let campo = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", par[0], par[1]));
            if VerQueryValueW(base, &campo, &mut p, &mut tam).as_bool() && !p.is_null() && tam > 0 {
                let s = texto_z(std::slice::from_raw_parts(p.cast::<u16>(), tam as usize));
                if valido(&s) {
                    return Some(s.trim().into());
                }
            }
        }
    }
    None
}

fn nome_de(id: &str, exe: Option<&str>) -> String {
    if !Path::new(id).is_absolute()
        && let Some(item) = item(id)
        && let Ok(p) = unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }
        && let Some(nome) = tomar_texto(p).filter(|n| valido(n))
    {
        return nome;
    }
    let alvo = exe.unwrap_or(id);
    if Path::new(alvo).is_absolute() || alvo.to_ascii_lowercase().ends_with(".exe") {
        let nome = Path::new(alvo).is_absolute().then(|| descricao(alvo)).flatten();
        nome.unwrap_or_else(|| Path::new(alvo).file_stem().and_then(|s| s.to_str()).unwrap_or(alvo).into())
    } else {
        id.into()
    }
}


// A chave do atalho sem AppUserModelID continua sendo o exe mesmo depois que o app abre.
fn juntar(fixos: &[Fixo], abertas: &[&Janela], antes: &[App], frente: isize, eventos: &Eventos) -> Vec<App> {
    let mut lista = Vec::new();
    let mut lugares = HashMap::new();
    for f in fixos {
        lugares.insert(chave(&f.id), lista.len());
        lista.push(App { id: f.id.clone(), nome: f.nome.clone(), fixado: true, janelas: Vec::new(), ativo: false, chama: false });
    }
    for j in abertas {
        let id = chave(&j.id);
        let lugar = lugares.get(&id).copied().or_else(|| {
            let i = *lugares.get(&chave(j.exe.as_ref()?))?;
            (i < fixos.len()).then_some(i)
        });
        let i = lugar.unwrap_or_else(|| {
            let i = lista.len();
            lugares.insert(id, i);
            lista.push(App { id: j.id.clone(), nome: String::new(), fixado: false, janelas: Vec::new(), ativo: false, chama: false });
            i
        });
        lista[i].janelas.push(j.h);
        lista[i].ativo |= j.h == frente;
    }
    let ordem: HashMap<_, _> = antes.iter().enumerate().map(|(i, a)| (chave(&a.id), i)).collect();
    // Ordenacao estavel: os recem-chegados ficam no fim, mesmo mudando o foco.
    lista[fixos.len()..].sort_by_key(|a| {
        let antiga = ordem.get(&chave(&a.id)).copied().unwrap_or(usize::MAX);
        let chegada = eventos.criadas.iter().position(|h| a.janelas.contains(h)).unwrap_or(usize::MAX);
        (antiga, chegada)
    });
    for a in &mut lista {
        if let Some(&i) = ordem.get(&chave(&a.id)) {
            let antigo = &antes[i];
            if !a.fixado {
                a.id.clone_from(&antigo.id);
            }
            if a.nome.is_empty() {
                a.nome.clone_from(&antigo.nome);
            }
            a.chama = antigo.chama && !a.janelas.is_empty();
        }
        for &(h, flash) in &eventos.atencao {
            if a.janelas.contains(&h) {
                a.chama = flash;
            }
        }
        a.chama &= !a.ativo;
    }
    lista
}

#[derive(Debug, PartialEq)]
enum Acao {
    Abrir,
    Minimizar(isize),
    Mostrar(isize),
}

fn clique(janelas: &[isize], frente: isize) -> Acao {
    match janelas {
        [] => Acao::Abrir,
        [h] if *h == frente => Acao::Minimizar(*h),
        // A de tras de todas: indo para a segunda, os cliques alternariam so entre duas.
        [.., ultima] if janelas.contains(&frente) => Acao::Mostrar(*ultima),
        [h, ..] => Acao::Mostrar(*h),
    }
}

fn executar(alvo: &str, pasta: Option<&Path>) -> bool {
    let arquivo = HSTRING::from(alvo);
    let dir = pasta.map(|p| HSTRING::from(p.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_ASYNCOK,
        lpVerb: w!("open"),
        lpFile: PCWSTR(arquivo.as_ptr()),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info).is_ok() }
}

fn abrir(id: &str, exe: Option<&str>) {
    let alvo = if Path::new(id).is_absolute() {
        id
    } else if executar(&format!(r"shell:AppsFolder\{id}"), None) {
        return;
    } else if let Some(exe) = exe {
        exe
    } else {
        return;
    };
    let _ = executar(alvo, Path::new(alvo).parent());
}

struct Dock {
    arquivo: PathBuf,
    lado: u32,
    avisar: HWND,
    msg: u32,
    saida: Sender<Novidade>,
    fixos: Vec<Fixo>,
    cache: HashMap<(isize, u32), Janela>,
    lista: Vec<App>,
    pedidos_icone: HashSet<String>,
    /// Icones que nao vieram, e quantas vezes: no logon o Shell pode ainda nao estar pronto.
    faltam: HashMap<String, u8>,
}

impl Dock {
    fn nova(arquivo: PathBuf, lado: u32, avisar: isize, msg: u32, saida: Sender<Novidade>) -> Self {
        Self {
            fixos: carregar(&arquivo), arquivo, lado, avisar: HWND(avisar as _), msg, saida,
            cache: HashMap::new(), lista: Vec::new(), pedidos_icone: HashSet::new(), faltam: HashMap::new(),
        }
    }

    fn avisar(&self, n: Novidade) {
        if self.saida.send(n).is_ok() && !self.avisar.is_invalid() {
            unsafe { let _ = PostMessageW(Some(self.avisar), self.msg, WPARAM(0), LPARAM(0)); }
        }
    }

    /// Com o efeito genio quem mexe na janela e o laco principal, que o desenha.
    fn mexer(&self, h: isize, mostrar: bool) {
        if !genio::pedir(h, mostrar) {
            genio::direto(h, mostrar);
        } else if !self.avisar.is_invalid() {
            unsafe { let _ = PostMessageW(Some(self.avisar), self.msg, WPARAM(0), LPARAM(0)); }
        }
    }

    fn exe(&self, app: &App) -> Option<&str> {
        self.cache.values().find(|j| app.janelas.contains(&j.h) && j.exe.is_some())?.exe.as_deref()
    }

    fn atualizar(&mut self, primeira: bool) {
        let eventos = EVENTOS.with_borrow_mut(|e| std::mem::replace(e, Eventos { shell: e.shell, ..Default::default() }));
        let ordem = enumerar();
        self.cache.retain(|k, j| ordem.contains(k) && !eventos.sumiram.contains(&k.0)
            && j.rever.is_none_or(|t| Instant::now() < t)
            && (!j.adiada || unsafe { IsHungAppWindow(HWND(j.h as _)).as_bool() }));
        for &(h, pid) in &ordem {
            self.cache.entry((h, pid)).or_insert_with(|| identificar(h, pid));
        }
        let abertas: Vec<_> = ordem.iter().filter_map(|k| self.cache.get(k)).collect();
        let frente = da_frente();
        let mut lista = juntar(&self.fixos, &abertas, &self.lista, frente, &eventos);
        for app in &mut lista {
            if app.nome.is_empty() {
                app.nome = nome_de(&app.id, self.exe(app));
            }
        }
        if primeira || lista != self.lista {
            // Quem saiu da lista e esquecido aqui e na dock, para os icones nao se acumularem.
            self.pedidos_icone.retain(|id| lista.iter().any(|a| a.id == *id));
            self.faltam.retain(|id, _| lista.iter().any(|a| a.id == *id));
            self.avisar(Novidade::Lista(lista.clone()));
            self.lista = lista;
        }
    }

    fn proximo_icone(&mut self) -> bool {
        let Some(a) = self.lista.iter().find(|a| self.pedidos_icone.insert(a.id.clone())) else {
            return false;
        };
        if let Some(px) = icone(&a.id, self.exe(a), self.lado) {
            self.avisar(Novidade::Icone(Icone { id: a.id.clone(), lado: self.lado, px }));
            let id = a.id.clone();
            self.faltam.remove(&id);
        } else {
            *self.faltam.entry(a.id.clone()).or_default() += 1;
        }
        true
    }

    fn tratar(&mut self, p: Pedido) -> bool {
        let id = match &p {
            Pedido::Clicar(id) | Pedido::NovaJanela(id) | Pedido::Fechar(id) | Pedido::Fixar(id, _) => id,
        };
        let Some(a) = self.lista.iter().find(|a| a.id == *id) else { return false };
        if let Pedido::Fixar(_, sim) = p {
            if sim == a.fixado {
                return false;
            }
            let mut novos = self.fixos.clone();
            if sim {
                novos.push(Fixo { id: a.id.clone(), nome: a.nome.clone() });
            } else {
                novos.retain(|f| f.id != a.id);
            }
            if gravar(&self.arquivo, &novos).is_ok() {
                self.fixos = novos;
                return true;
            }
            return false;
        }
        // O Windows pode ter reutilizado o HWND desde o ultimo aviso.
        let janelas: Vec<_> = a.janelas.iter().copied().filter(|&h| {
            self.cache.contains_key(&(h, pid_de(HWND(h as _))))
        }).collect();
        let acao = match p {
            Pedido::Fechar(_) => {
                for h in janelas {
                    unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                }
                return false;
            }
            Pedido::Clicar(_) => clique(&janelas, da_frente()),
            Pedido::NovaJanela(_) => Acao::Abrir,
            Pedido::Fixar(_, _) => return false,
        };
        match acao {
            Acao::Abrir => abrir(&a.id, self.exe(a)),
            Acao::Minimizar(h) => self.mexer(h, false),
            Acao::Mostrar(h) => self.mexer(h, true),
        }
        false
    }

    fn rodar(&mut self, sinal: &Sinal, pedidos: Receiver<Pedido>) {
        let gancho = unsafe {
            SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(ocultacao),
                0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
        };
        let mut primeira = true;
        let mut prazo = Instant::now();
        'rodar: while !sinal.fim.load(SeqCst) {
            let mut m = MSG::default();
            // Mesmo uma rajada continua nao deve impedir os pedidos e a conferencia.
            for _ in 0..128 {
                if !unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                    break;
                }
                if m.message == WM_QUIT {
                    break 'rodar;
                }
                unsafe {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            if EVENTOS.with_borrow(|e| e.mudou) {
                prazo = prazo.min(Instant::now() + RAJADA);
            }
            if primeira || Instant::now() >= prazo {
                self.atualizar(primeira);
                primeira = false;
                for (id, _) in self.faltam.iter().filter(|f| *f.1 < 4) {
                    self.pedidos_icone.remove(id);
                }
                prazo = Instant::now() + CONFERENCIA;
            }
            for p in pedidos.try_iter() {
                if sinal.fim.load(SeqCst) {
                    break 'rodar;
                }
                if self.tratar(p) {
                    self.atualizar(false);
                }
            }
            // Entre duas imagens volta a bombear mensagens e a atender cliques.
            if sinal.fim.load(SeqCst) || self.proximo_icone() {
                continue;
            }
            if EVENTOS.with_borrow(|e| e.mudou) {
                prazo = prazo.min(Instant::now() + RAJADA);
            }
            let ms = prazo.saturating_duration_since(Instant::now()).as_millis() as u32;
            unsafe { MsgWaitForMultipleObjectsEx(None, ms + 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE); }
        }
        if !gancho.is_invalid() {
            unsafe { let _ = UnhookWinEvent(gancho); }
        }
    }
}

// O Shell costuma entregar BGRA pre-multiplicado. Um canal acima do alfa prova o contrario.
fn preparar(px: &mut [u8]) {
    let mut opaco = true;
    let mut reto = false;
    for p in px.chunks_exact(4) {
        opaco &= p[3] == 0;
        reto |= p[..3].iter().any(|&c| c > p[3]);
    }
    if opaco || reto {
        for p in px.chunks_exact_mut(4) {
            if opaco {
                p[3] = 255;
            } else {
                let a = u16::from(p[3]);
                for c in &mut p[..3] {
                    *c = ((u16::from(*c) * a + 127) / 255) as u8;
                }
            }
        }
    }
}

fn recorte(px: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (i, p) in px.chunks_exact(4).enumerate() {
        // O Windows poe uma moldura fraquinha em volta do quadro de icone pequeno: ela nao conta.
        if p[3] >= 64 {
            x0 = x0.min(i % w);
            x1 = x1.max(i % w + 1);
            y0 = y0.min(i / w);
            y1 = y1.max(i / w + 1);
        }
    }
    if x1 > x0 && y1 > y0 && (x1 - x0).max(y1 - y0) * 3 <= w.max(h) * 2 {
        Some((x0, y0, x1 - x0, y1 - y0))
    } else {
        None
    }
}

// Ao reduzir, integra toda a area do pixel. Ao ampliar, uma largura de 1 interpola os vizinhos.
fn pesos(i: usize, origem: usize, tamanho: usize, destino: usize) -> impl Iterator<Item = (usize, f32)> {
    let passo = tamanho as f32 / destino as f32;
    let centro = (i as f32 + 0.5) * passo;
    let raio = passo.max(1.0) * 0.5;
    let a = (centro - raio).max(0.0);
    let b = (centro + raio).min(tamanho as f32);
    (a.floor() as usize..b.ceil() as usize).map(move |x| {
        let peso = (b.min((x + 1) as f32) - a.max(x as f32)) / (b - a);
        (origem + x, peso)
    })
}

fn ajustar(mut px: Vec<u8>, w: usize, h: usize, lado: usize) -> Option<Vec<u8>> {
    if !(1..=2048).contains(&lado) || w == 0 || h == 0 || w.max(h) > 2048 || px.len() != w * h * 4 {
        return None;
    }
    preparar(&mut px);
    let corte = recorte(&px, w, h);
    if corte.is_none() && lado == w && lado == h {
        return Some(px);
    }
    let (x0, y0, largura, altura) = corte.unwrap_or((0, 0, w, h));
    let alvo = if corte.is_some() { ((lado * 85 + 50) / 100).max(1) } else { lado };
    let maior = largura.max(altura);
    let escala = |n: usize| ((n * alvo + maior / 2) / maior).max(1);
    let (dw, dh) = (escala(largura), escala(altura));
    let mut saida = vec![0; lado * lado * 4];
    for y in 0..dh {
        for x in 0..dw {
            let mut soma = [0.0; 4];
            for (sy, py) in pesos(y, y0, altura, dh) {
                for (sx, px_x) in pesos(x, x0, largura, dw) {
                    let i = (sy * w + sx) * 4;
                    for c in 0..4 {
                        soma[c] += px[i + c] as f32 * (py * px_x);
                    }
                }
            }
            let i = ((y + (lado - dh) / 2) * lado + x + (lado - dw) / 2) * 4;
            for c in 0..4 {
                saida[i + c] = soma[c].round() as u8;
            }
        }
    }
    Some(saida)
}

fn pixels(bmp: HBITMAP) -> Option<(Vec<u8>, usize, usize)> {
    unsafe {
        let mut b = BITMAP::default();
        if GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast())) == 0
            || !(1..=2048).contains(&b.bmWidth) || !(1..=2048).contains(&b.bmHeight)
        {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: b.bmWidth, biHeight: -b.bmHeight, biPlanes: 1, biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let (w, h) = (b.bmWidth as usize, b.bmHeight as usize);
        let mut px = vec![0u8; w * h * 4];
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let linhas = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        (linhas == b.bmHeight).then_some((px, w, h))
    }
}

fn imagem(id: &str, lado: u32) -> Option<Vec<u8>> {
    let fabrica: IShellItemImageFactory = item(id)?.cast().ok()?;
    let tamanho = SIZE { cx: lado as i32, cy: lado as i32 };
    let bmp = unsafe { fabrica.GetImage(tamanho, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK) }.ok()?;
    let dados = pixels(bmp);
    unsafe { let _ = DeleteObject(bmp.into()); }
    let (px, w, h) = dados?;
    ajustar(px, w, h, lado as usize)
}

fn icone(id: &str, exe: Option<&str>, lado: u32) -> Option<Vec<u8>> {
    if !(1..=2048).contains(&lado) {
        return None;
    }
    imagem(id, lado).or_else(|| {
        let exe = exe.filter(|p| chave(p) != chave(id))?;
        imagem(exe, lado)
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn janela(h: isize, id: &str, exe: &str) -> Janela {
        Janela { h, id: id.into(), exe: Some(exe.into()), adiada: false, rever: None }
    }

    #[test]
    fn pasta_conhecida_e_caixa() {
        let guid = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}";
        let id = normalizar(&format!(r"{guid}\cmd.exe"), |g| (g == guid).then(|| r"C:\Windows\System32\".into()));
        assert_eq!(chave(&id), chave(r"c:\WINDOWS\system32\CMD.exe"));
        for id in ["308046B0AF4A39CB", "Pacote_abc!App", EXPLORADOR, r"{outra}\prog.exe"] {
            assert_eq!(normalizar(id, |_| None), id);
        }
    }

    #[test]
    fn linhas_ruins_nao_estragam_a_lista() {
        let bytes = b"\xef\xbb\xbfABC\tPrimeiro\r\nabc\tOutro\n\tvazio\nsem nome\nx\t\nx\ty\tz\n\xff\tx\nB\tCaf\xc3\xa9";
        let fixos = ler(bytes, |_| None);
        assert_eq!(escrever(&fixos), "ABC\tPrimeiro\nB\tCaf\u{e9}\n");
        assert_eq!(ler(escrever(&fixos).as_bytes(), |_| None), fixos);
    }

    fn temporaria() -> PathBuf {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("pear-apps-{}-{t}", std::process::id()))
    }

    #[test]
    fn troca_arquivo_inteiro() -> io::Result<()> {
        let dir = temporaria();
        let lista = dir.join("fixos.txt");
        let fixos = ler(b"app\tNome\n", |_| None);
        gravar(&lista, &fixos)?;
        assert_eq!(carregar(&lista), fixos);
        gravar(&lista, &[])?;
        assert!(fs::read(&lista)?.is_empty());
        fs::remove_file(lista)?;
        fs::remove_dir(dir)
    }

    #[test]
    fn fixados_por_id_ou_destino_e_janelas_em_ordem_z() {
        let fixos = ler(b"Fechado\tF\nC:\\Bin\\A.exe\tA\nLoja!App\tB\n", |_| None);
        let a = janela(1, "308046B0AF4A39CB", r"c:\bin\a.EXE");
        let b = janela(2, "LOJA!app", "host.exe");
        let c = janela(3, "308046B0AF4A39CB", r"C:\Bin\A.exe");
        let lista = juntar(&fixos, &[&b, &c, &a], &[], 3, &Eventos::default());
        assert_eq!(lista.len(), 3);
        assert!(lista.iter().all(|a| a.fixado));
        assert!(lista[0].janelas.is_empty());
        assert_eq!(lista[1].janelas, [3, 1]);
        assert!(lista[1].ativo);
        assert_eq!(lista[2].janelas, [2]);
        assert!(!lista[2].ativo);
    }

    #[test]
    fn foco_nao_reordena_apps_e_limpa_flash_do_grupo() {
        let a = janela(1, "A", "a.exe");
        let b = janela(2, "B", "b.exe");
        let c = janela(3, "a", "a.exe");
        let d = janela(4, "D", "d.exe");
        let eventos = Eventos { atencao: vec![(1, true)], ..Default::default() };
        let lista = juntar(&[], &[&a, &b, &c], &[], 2, &eventos);
        assert!(lista[0].chama);
        let outra = juntar(&[], &[&d, &b, &c, &a], &lista, 4, &Eventos::default());
        assert_eq!(outra.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["A", "B", "D"]);
        assert!(outra[0].chama);
        assert_eq!(outra[0].janelas, [3, 1]);
        let eventos = Eventos { atencao: vec![(3, false)], ..Default::default() };
        let vista = juntar(&[], &[&b, &c, &a], &outra, 2, &eventos);
        assert!(!vista[0].chama);
        assert_eq!(vista.len(), 2);
        assert_eq!(juntar(&[], &[&b, &c, &a], &vista, 2, &Eventos::default()), vista);
    }

    #[test]
    fn varias_criacoes_na_mesma_rajada() {
        let a = janela(1, "A", "a.exe");
        let b = janela(2, "B", "b.exe");
        let eventos = Eventos { criadas: vec![1, 2], ..Default::default() };
        let lista = juntar(&[], &[&b, &a], &[], 2, &eventos);
        assert_eq!(lista[0].id, "A");
        assert_eq!(lista[1].id, "B");
        assert!(lista[1].ativo);
    }

    #[test]
    fn clique_conforme_o_foco() {
        assert_eq!(clique(&[], 5), Acao::Abrir);
        assert_eq!(clique(&[5], 5), Acao::Minimizar(5));
        assert_eq!(clique(&[5, 8], 0), Acao::Mostrar(5));
        assert_eq!(clique(&[5, 8, 9], 5), Acao::Mostrar(9));
        // Clicando sem parar passa por todas: a escolhida vai para a frente das outras.
        let (mut z, mut vistas) = (vec![5, 8, 9], HashSet::new());
        for _ in 0..3 {
            let Acao::Mostrar(h) = clique(&z, z[0]) else { panic!() };
            z.retain(|x| *x != h);
            z.insert(0, h);
            vistas.insert(h);
        }
        assert_eq!(vistas.len(), 3);
    }

    #[test]
    fn alfa_zerado_reto_ou_ja_multiplicado() {
        let mut px = [10, 20, 30, 0];
        preparar(&mut px);
        assert_eq!(px, [10, 20, 30, 255]);
        let mut px = [255, 120, 20, 128, 20, 0, 0, 0];
        preparar(&mut px);
        assert_eq!(px, [128, 60, 10, 128, 0, 0, 0, 0]);
        preparar(&mut px);
        assert_eq!(px, [128, 60, 10, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn reducao_integra_a_area_e_mantem_o_topo() {
        let px = [[0, 0, 255, 255], [0, 0, 0, 255], [255, 0, 0, 255], [255, 0, 0, 255]].concat();
        assert_eq!(ajustar(px.clone(), 2, 2, 1).unwrap(), [128, 0, 64, 255]);
        let ampliado = ajustar(px, 2, 2, 4).unwrap();
        assert_eq!(&ampliado[..4], &[0, 0, 255, 255]);
        assert_eq!(&ampliado[60..], &[255, 0, 0, 255]);
        assert!(ajustar(vec![], 3, 3, 4).is_none());
    }

    #[test]
    fn icone_antigo_ocupa_oitenta_e_cinco_por_cento() {
        let mut px = vec![0; 128 * 128 * 4];
        for y in 48..80 {
            for x in 48..80 {
                px[(y * 128 + x) * 4 + 3] = 255;
            }
        }
        for i in 0..128 {
            for p in [i, 127 * 128 + i, i * 128, i * 128 + 127] {
                px[p * 4 + 3] = 48;
            }
        }
        let px = ajustar(px, 128, 128, 100).unwrap();
        assert_eq!(px.len(), 40000);
        assert_eq!(px.chunks_exact(4).filter(|p| p[3] != 0).count(), 85 * 85);
        assert_eq!(px[(7 * 100 + 7) * 4 + 3], 255);
        assert_eq!(px[(92 * 100 + 92) * 4 + 3], 0);
    }

    // PROCESS_MEMORY_COUNTERS_EX, so para este diagnostico.
    fn memoria_privada() -> io::Result<usize> {
        #[repr(C)]
        #[derive(Default)]
        struct Contadores {
            tamanho: u32,
            faltas: u32,
            conjuntos_e_cotas: [usize; 8],
            privada: usize,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn K32GetProcessMemoryInfo(processo: HANDLE, dados: *mut Contadores, tamanho: u32) -> BOOL;
        }
        let n = size_of::<Contadores>() as u32;
        let mut dados = Contadores { tamanho: n, ..Default::default() };
        if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut dados, n) }.as_bool() {
            Ok(dados.privada)
        } else {
            Err(io::Error::last_os_error())
        }
    }

    fn bmp(caminho: &Path, icone: &Icone) -> io::Result<()> {
        // BITMAPV4HEADER com mascaras explicitas, inclusive a do alfa.
        let mut cab = [0u8; 122];
        cab[..2].copy_from_slice(b"BM");
        for (i, valor) in [
            (2, 122 + icone.px.len() as u32), (10, 122), (14, 108), (18, icone.lado),
            (22, (-(icone.lado as i32)) as u32), (26, 1 | (32 << 16)), (30, 3),
            (34, icone.px.len() as u32), (54, 0xff0000), (58, 0xff00), (62, 0xff),
            (66, 0xff000000), (70, 0x73524742),
        ] {
            cab[i..i + 4].copy_from_slice(&valor.to_le_bytes());
        }
        let mut arquivo = fs::File::create(caminho)?;
        arquivo.write_all(&cab)?;
        arquivo.write_all(&icone.px)
    }

    #[test]
    #[ignore]
    fn apps_de_verdade() -> io::Result<()> {
        let destino = std::env::var_os("PEAR_ICONES").map(PathBuf::from);
        if let Some(dir) = &destino {
            fs::create_dir_all(dir)?;
        }
        let dir = temporaria();
        let lista = dir.join("fixos.txt");
        let antes = memoria_privada()?;
        let apps = Apps::novo(lista.clone(), 96, 0, 0);
        let inicio = Instant::now();
        let (mut total, mut icones) = (0, 0);
        while inicio.elapsed() < Duration::from_secs(4) {
            for n in apps.novidades() {
                match n {
                    Novidade::Lista(l) => total = l.len(),
                    Novidade::Icone(i) => {
                        icones += 1;
                        if let Some(dir) = &destino {
                            bmp(&dir.join(format!("icone-{icones:03}.bmp")), &i)?;
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(16));
        }
        let depois = memoria_privada()?;
        println!("{total} apps, {icones} icones. Memoria privada em bytes: antes {antes}, depois {depois}");
        drop(apps);
        let _ = fs::remove_file(lista);
        let _ = fs::remove_dir(dir);
        Ok(())
    }
}
