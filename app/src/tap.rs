//! Liga e desliga a transparencia da barra: carrega a DLL no Explorer uma vez e segura o mutex de "estou vivo".
use std::{hash::{DefaultHasher, Hash, Hasher}, path::PathBuf};
use windows::{
    Win32::{
        Foundation::*,
        Security::{Authorization::*, *},
        System::{Diagnostics::ToolHelp::*, LibraryLoader::*, Memory::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::*,
};

static DLL: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/release/liquid_tap.dll"));
const CLSID_TAP: GUID = GUID::from_u128(0x7c1f0b52_3f0e_4c1a_9d57_1e6a2f9b8c41);

type Iniciar = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, GUID, PCWSTR) -> HRESULT;

/// Enquanto existir, a barra fica transparente.
pub struct Vivo(HANDLE);

impl Vivo {
    /// `None` se ja houver outra copia do programa aberta.
    pub fn novo() -> Result<Option<Self>> {
        unsafe {
            let m = CreateMutexW(None, true, w!("Local\\LiquidWindows.Vivo"))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                // A DLL tambem abre este mutex por um instante ao desfazer: espera um pouco antes de desistir.
                let r = WaitForSingleObject(m, 800);
                if r != WAIT_OBJECT_0 && r != WAIT_ABANDONED {
                    let _ = CloseHandle(m);
                    return Ok(None);
                }
            }
            Ok(Some(Self(m)))
        }
    }
}
impl Drop for Vivo {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn pasta() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".liquid-windows")
}

/// Escreve ao lado e troca de uma vez: queda de energia no meio nunca deixa arquivo pela metade.
pub fn gravar(alvo: &std::path::Path, dados: &[u8]) -> std::io::Result<()> {
    if let Some(d) = alvo.parent() {
        std::fs::create_dir_all(d)?;
    }
    let novo = alvo.with_extension(format!("{}.novo", std::process::id()));
    let r = std::fs::write(&novo, dados).and_then(|_| std::fs::rename(&novo, alvo));
    if r.is_err() {
        let _ = std::fs::remove_file(&novo);
    }
    r
}

/// Muda quando a parte que entra no Windows muda.
pub fn versao() -> String {
    let mut h = DefaultHasher::new();
    DLL.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// O nome leva o hash do conteudo: o Explorer trava o arquivo, entao cada versao tem o seu.
fn extrair(versao: &str) -> std::io::Result<PathBuf> {
    let dir = pasta();
    std::fs::create_dir_all(&dir)?;
    let alvo = dir.join(format!("tap-{versao}.dll"));
    // Sobras de versoes antigas; a que o Explorer ainda usa esta travada e fica.
    for x in std::fs::read_dir(&dir)?.flatten() {
        let nome = x.file_name().to_string_lossy().into_owned();
        if nome.starts_with("tap-") && nome.ends_with(".dll") && x.path() != alvo {
            let _ = std::fs::remove_file(x.path());
        }
    }
    if std::fs::read(&alvo).ok().as_deref() != Some(DLL) {
        gravar(&alvo, DLL)?;
    }
    Ok(alvo)
}

/// Um painel anotado pela DLL. O igual a este fica em tap/src/painel.rs.
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct Vaga {
    pub id: u64,
    pub thread: u32,
    vez: u32,
    /// x, y, largura e altura dentro da janela, sem a escala da tela.
    pub lugar: [f32; 4],
    /// 0 = painel, 1 = miniatura, 2 = dica, 3 = Iniciar, 4 = busca, 5 = menu do botao direito, 6 = lista de um programa da barra, 7 = menu da area de trabalho ou de uma pasta.
    pub tipo: u32,
    resto: u32,
}
/// As 16 dos paineis e as 16 dos menus das pastas.
const VAGAS: usize = 32;
/// Id da grade que ja tem vidro por baixo (so no SearchHost).
const VIDRO_BUSCA: usize = 4056;
/// Onde vao a cor escolhida, a forca dela e o tema.
const COR: usize = 4064;
/// Fundo da janela de Configuracoes, pronto para pintar. O igual a este fica em tap/src/configuracoes.rs.
const FUNDO: usize = 4084;
const LIGADO: usize = 4092;
/// Recado da DLL, no mesmo lugar: esta conexao nao acha nada.
const SURDA: u32 = 2;
/// Conectou cedo demais e nao recebeu nada ainda.
const VAZIA: u32 = 3;

/// Conexao com um processo que mostra paineis. Ao soltar, os fundos originais voltam.
pub struct Hospede {
    processo: HANDLE,
    mapa: HANDLE,
    vista: MEMORY_MAPPED_VIEW_ADDRESS,
    fim: HANDLE,
    olhar: HANDLE,
}
impl Hospede {
    /// No Explorer quem cuida dos paineis e a conexao da barra, que ja esta la. Aqui so se combina o recado.
    pub fn no_explorer(pid: u32) -> Result<Self> {
        unsafe {
            // Preenchido aos poucos: se algo falhar no meio, o que ja abriu e fechado.
            let mut este = Self::vazio();
            este.mapa = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 4096, w!("Local\\LiquidWindows.Paineis"))?;
            este.vista = MapViewOfFile(este.mapa, FILE_MAP_WRITE, 0, 0, 0);
            este.processo = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
            este.olhar = CreateEventW(None, false, false, w!("Local\\LiquidWindows.Olhar"))?;
            if este.vista.Value.is_null() {
                return Err(Error::from_thread());
            }
            este.ligar(1);
            Ok(este)
        }
    }
    fn vazio() -> Self {
        Self { processo: HANDLE::default(), mapa: HANDLE::default(), vista: MEMORY_MAPPED_VIEW_ADDRESS::default(), fim: HANDLE::default(), olhar: HANDLE::default() }
    }
    fn ligar(&self, v: u32) {
        if !self.vista.Value.is_null() {
            unsafe { std::ptr::write_volatile(self.vista.Value.byte_add(LIGADO) as *mut u32, v) };
        }
        self.olhar();
    }
    pub fn novo(pid: u32, registro: &str) -> Result<Self> {
        let versao = versao();
        let dll = extrair(&versao).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        liberar_leitura(&dll)?;
        unsafe {
            let mut este = Self::vazio();
            este.fim = CreateEventW(None, true, false, None)?;
            este.olhar = CreateEventW(None, false, false, None)?;
            este.processo = OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?;
            let mapa = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 4096, None)?;
            este.mapa = mapa;
            este.vista = MapViewOfFile(mapa, FILE_MAP_WRITE, 0, 0, 0);
            if este.vista.Value.is_null() {
                return Err(Error::from_thread());
            }
            let alvo = OpenProcess(PROCESS_DUP_HANDLE, false, pid)?;
            let nosso = OpenProcess(PROCESS_SYNCHRONIZE, false, GetCurrentProcessId()).inspect_err(|_| {
                let _ = CloseHandle(alvo);
            })?;
            let mut entregues: Vec<HANDLE> = Vec::new();
            let mut r = Ok(());
            let so_esperar = SYNCHRONIZATION_SYNCHRONIZE.0;
            for (h, acesso) in [(nosso, so_esperar), (este.fim, so_esperar), (este.olhar, so_esperar), (mapa, FILE_MAP_WRITE.0)] {
                let mut d = HANDLE::default();
                r = r.and_then(|_| DuplicateHandle(GetCurrentProcess(), h, alvo, &mut d, acesso, false, DUPLICATE_HANDLE_OPTIONS(0)));
                if r.is_ok() {
                    entregues.push(d);
                }
            }
            let _ = CloseHandle(nosso);
            let dados: Vec<_> = entregues.iter().map(|d| (d.0 as isize).to_string()).collect();
            r = r.and_then(|_| carregar(pid, &dll, &format!("{versao}|{registro}|{}", dados.join(","))));
            if r.is_err() {
                // Recusou: recolhe o que ja estava do lado de la.
                for d in entregues {
                    let _ = DuplicateHandle(alvo, d, HANDLE::default(), std::ptr::null_mut(), 0, false, DUPLICATE_CLOSE_SOURCE);
                }
            }
            let _ = CloseHandle(alvo);
            r.map(|_| este)
        }
    }
    /// Conta para o painel de que cor e o vidro.
    pub fn cor(&self, c: [f32; 5]) {
        unsafe { std::ptr::write_volatile(self.vista.Value.byte_add(COR) as *mut [f32; 5], c) };
        self.olhar();
    }
    /// Cor em 0xRRGGBB e a mesma conta de fosco das pastas (tap/src/explorador.rs).
    pub fn fundo(&self, cor: u32, fosco: f32) {
        let v = u32::from_be_bytes([cor as u8, (cor >> 8) as u8, (cor >> 16) as u8, (96.0 + fosco.clamp(0.0, 1.0) * 150.0) as u8]);
        unsafe { std::ptr::write_volatile(self.vista.Value.byte_add(FUNDO) as *mut u32, v) };
        self.olhar();
    }
    /// Terminou por erro, e nao porque fechou.
    pub fn quebrou(&self) -> bool {
        let mut c = 0;
        unsafe { GetExitCodeProcess(self.processo, &mut c) }.is_ok() && c >= 0x8000_0000
    }
    fn recado(&self) -> u32 {
        unsafe { std::ptr::read_volatile(self.vista.Value.byte_add(LIGADO) as *const u32) }
    }
    pub fn surda(&self) -> bool {
        self.recado() == SURDA
    }
    pub fn vazia(&self) -> bool {
        self.recado() == VAZIA
    }
    pub fn vivo(&self) -> bool {
        unsafe { WaitForSingleObject(self.processo, 0) == WAIT_TIMEOUT }
    }
    pub fn vagas(&self) -> impl Iterator<Item = Vaga> + '_ {
        let p = self.vista.Value as *const Vaga;
        // O outro processo pode estar escrevendo: so vale o que sair igual duas vezes seguidas.
        (0..VAGAS).map(move |i| unsafe {
            let mut v = std::ptr::read_volatile(p.add(i));
            for _ in 0..8 {
                let outra = std::ptr::read_volatile(p.add(i));
                if outra == v {
                    break;
                }
                v = outra;
            }
            v
        }).filter(|v| v.id != 0)
    }
    /// So tira o fundo da busca depois de apresentar o vidro.
    pub fn vidro_busca(&self, id: u64) {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed, Ordering::Release};
        let atual = unsafe { AtomicU64::from_ptr(self.vista.Value.byte_add(VIDRO_BUSCA).cast()) };
        if atual.load(Relaxed) != id {
            atual.store(id, Release);
            self.olhar();
        }
    }
    /// Pede posicoes novas; a resposta chega nas vagas em seguida.
    pub fn olhar(&self) {
        unsafe {
            let _ = SetEvent(self.olhar);
        }
    }
}
unsafe impl Send for Hospede {}
impl Drop for Hospede {
    fn drop(&mut self) {
        unsafe {
            if self.fim.is_invalid() {
                self.ligar(0);
            } else {
                let _ = SetEvent(self.fim);
            }
            if !self.vista.Value.is_null() {
                let _ = UnmapViewOfFile(self.vista);
            }
            for h in [self.fim, self.olhar, self.mapa, self.processo] {
                if !h.is_invalid() {
                    let _ = CloseHandle(h);
                }
            }
        }
    }
}

/// O calendario roda isolado: so le arquivo liberado para "todos os pacotes de aplicativo".
fn liberar_leitura(arquivo: &std::path::Path) -> Result<()> {
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;OW)(A;;0x1200a9;;;AU)(A;;0x1200a9;;;AC)"), SDDL_REVISION_1, &mut sd, None)?;
        let r = SetFileSecurityW(&HSTRING::from(arquivo.as_os_str()), DACL_SECURITY_INFORMATION, sd);
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        r.ok()
    }
}

/// So desta sessao: com dois usuarios logados existe um de cada para cada um.
pub fn processo(nome: &str) -> Option<u32> {
    unsafe {
        let sessao = |pid| {
            let mut s = 0;
            ProcessIdToSessionId(pid, &mut s).ok().map(|_| s)
        };
        let nossa = sessao(GetCurrentProcessId());
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        let mut achado = None;
        while ok && achado.is_none() {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(nome) && sessao(e.th32ProcessID) == nossa {
                achado = Some(e.th32ProcessID);
            }
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        achado
    }
}

/// Conta para a DLL se o Windows deve ficar de vidro. Quem tira a marca, se este programa cair, e ela (tap/src/sumir.rs).
pub fn vidro(sim: bool) {
    unsafe {
        let Ok(barra) = FindWindowW(w!("Shell_TrayWnd"), None) else { return };
        if sim {
            let _ = RemovePropW(barra, w!("PearGlass.SemVidro"));
        } else {
            let _ = SetPropW(barra, w!("PearGlass.SemVidro"), Some(HANDLE(1 as _)));
        }
        // Ainda nao existe na primeira vez: ai ela le a marca ao nascer.
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\LiquidWindows.Dock")) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
}

/// Pede ao Explorer para esconder o fundo da barra. `registro`: arquivo de diagnostico, vazio para nenhum.
pub fn aplicar(registro: &str, com_vidro: bool) -> Result<()> {
    vidro(com_vidro);
    let versao = versao();
    let evento = HSTRING::from(format!("Local\\LiquidWindows.Aplicar.{versao}"));
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, &evento) {
            let r = SetEvent(ev);
            let _ = CloseHandle(ev);
            return r;
        }
        let dll = extrair(&versao).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let barra = FindWindowW(w!("Shell_TrayWnd"), None)?;
        let mut pid = 0;
        GetWindowThreadProcessId(barra, Some(&mut pid));
        carregar(pid, &dll, &format!("{versao}|{registro}"))
    }
}

/// Processo que o Windows abriu so para uma pasta: la nao ha barra, e a DLL cuida so da janela.
pub fn entrar_em_pasta(pid: u32, registro: &str) -> Result<()> {
    let dll = extrair(&versao()).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    carregar(pid, &dll, &format!("pasta|{registro}"))
}

fn carregar(pid: u32, dll: &std::path::Path, dados: &str) -> Result<()> {
    unsafe {
        // Uma vez so: cada chamada seguraria mais uma referencia.
        static XAML: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
        let xaml = match XAML.get() {
            Some(x) => HMODULE(*x as _),
            None => {
                let x = LoadLibraryExW(w!("Windows.UI.Xaml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
                let _ = XAML.set(x.0 as isize);
                x
            }
        };
        let f = GetProcAddress(xaml, s!("InitializeXamlDiagnosticsEx")).ok_or_else(Error::from_thread)?;
        let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, Iniciar>(f);
        let (dll, reg) = (HSTRING::from(dll.as_os_str()), HSTRING::from(dados));
        let mut r = E_FAIL;
        // Cada conexao de diagnostico usa um numero; o primeiro livre serve.
        for n in 1..=64 {
            let ponto = HSTRING::from(format!("VisualDiagConnection{n}"));
            r = f(PCWSTR(ponto.as_ptr()), pid, w!(""), PCWSTR(dll.as_ptr()), CLSID_TAP, PCWSTR(reg.as_ptr()));
            if r != ERROR_NOT_FOUND.to_hresult() {
                break;
            }
        }
        r.ok()
    }
}

#[cfg(test)]
mod testes {
    /// Fora do Explorer os processos usam a biblioteca de controles antiga: se a DLL pedir algo que so existe na nova,
    /// ela nem abre la, e o calendario, o Iniciar e a busca ficam sem vidro.
    #[test]
    fn a_dll_abre_em_processo_comum() {
        use windows::{Win32::{Foundation::FreeLibrary, System::LibraryLoader::LoadLibraryW}, core::HSTRING};
        let alvo = std::env::temp_dir().join(format!("pear-glass-teste-{}.dll", std::process::id()));
        std::fs::write(&alvo, super::DLL).unwrap();
        let r = unsafe { LoadLibraryW(&HSTRING::from(alvo.as_os_str())) };
        let deu = r.as_ref().map(|_| ()).map_err(|e| e.to_string());
        if let Ok(h) = r {
            let _ = unsafe { FreeLibrary(h) };
        }
        let _ = std::fs::remove_file(&alvo);
        assert_eq!(deu, Ok(()));
    }
    /// So na mao: PASTA_PID, PASTA_DADOS.
    #[test]
    #[ignore]
    fn ensaiar_pasta() {
        let pid = std::env::var("PASTA_PID").unwrap().parse().unwrap();
        let dll = super::extrair(&super::versao()).unwrap();
        println!("{:?}", super::carregar(pid, &dll, &std::env::var("PASTA_DADOS").unwrap()));
    }
}
