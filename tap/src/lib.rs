//! DLL carregada pelo Explorer via XAML Diagnostics (API oficial do Windows, a mesma do inspetor de XAML).
//! Enquanto o programa estiver vivo, zera a opacidade de duas coisas: o fundo da barra de tarefas e o aviso de volume.
//!
//! Combinado com o programa:
//! - o programa segura o mutex `Local\LiquidWindows.Vivo`; se ele fechar OU for morto, o mutex solta e a barra volta;
//! - se a DLL ja estiver carregada, o programa so sinaliza o evento `Local\LiquidWindows.Aplicar.<versao>`.
#![allow(non_snake_case)]
mod configuracoes;
mod explorador;
mod painel;
mod pastas;
mod pecas;
mod retoque;
mod sumir;
mod tema;

use std::{
    ffi::c_void,
    io::Write,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Mutex,
};
use windows::{
    UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler},
    Win32::{
        Foundation::*,
        System::{Com::*, Ole::*, Threading::*},
    },
};
use windows_core::*;

pub const CLSID_TAP: GUID = GUID::from_u128(0x7c1f0b52_3f0e_4c1a_9d57_1e6a2f9b8c41);

#[repr(C)]
pub struct Relacao {
    pai: u64,
    filho: u64,
    indice: u32,
}
/// Textos sao BSTR emprestados: quem chama libera.
#[repr(C)]
pub struct Origem {
    arquivo: *const u16,
    linha: u32,
    coluna: u32,
    pos: u32,
    hash: *const u16,
}
#[repr(C)]
pub struct Elemento {
    id: u64,
    origem: Origem,
    tipo: *const u16,
    nome: *const u16,
    filhos: u32,
}

#[interface("AA7A8931-80E4-4FEC-8F3B-553F87B4966E")]
unsafe trait IVisualTreeServiceCallback: IUnknown {
    unsafe fn OnVisualTreeChange(&self, rel: Relacao, el: Elemento, mudanca: i32) -> HRESULT;
}
#[interface("BAD9EB88-AE77-4397-B948-5FA2DB0A19EA")]
unsafe trait IVisualTreeServiceCallback2: IVisualTreeServiceCallback {
    unsafe fn OnElementStateChanged(&self, el: u64, estado: i32, ctx: *const u16) -> HRESULT;
}
#[interface("A593B11A-D17F-48BB-8F66-83910731C8A5")]
unsafe trait IVisualTreeService: IUnknown {
    unsafe fn AdviseVisualTreeChange(&self, cb: *mut c_void) -> HRESULT;
    unsafe fn UnadviseVisualTreeChange(&self, cb: *mut c_void) -> HRESULT;
    unsafe fn GetEnums(&self, n: *mut u32, e: *mut *mut c_void) -> HRESULT;
    unsafe fn CreateInstance(&self, tipo: *const u16, valor: *const u16, id: *mut u64) -> HRESULT;
    unsafe fn GetPropertyValuesChain(&self, id: u64, a: *mut u32, b: *mut *mut c_void, c: *mut u32, d: *mut *mut c_void) -> HRESULT;
    unsafe fn SetProperty(&self, id: u64, valor: u64, prop: u32) -> HRESULT;
    unsafe fn ClearProperty(&self, id: u64, prop: u32) -> HRESULT;
    unsafe fn GetCollectionCount(&self, id: u64, n: *mut u32) -> HRESULT;
    unsafe fn GetCollectionElements(&self, id: u64, ini: u32, n: *mut u32, e: *mut *mut c_void) -> HRESULT;
    unsafe fn AddChild(&self, pai: u64, filho: u64, i: u32) -> HRESULT;
    unsafe fn RemoveChild(&self, pai: u64, i: u32) -> HRESULT;
    unsafe fn ClearChildren(&self, pai: u64) -> HRESULT;
}
#[interface("18C9E2B6-3F43-4116-9F2B-FF935D7770D2")]
unsafe trait IXamlDiagnostics: IUnknown {
    unsafe fn GetDispatcher(&self, d: *mut *mut c_void) -> HRESULT;
    unsafe fn GetUiLayer(&self, d: *mut *mut c_void) -> HRESULT;
    unsafe fn GetApplication(&self, d: *mut *mut c_void) -> HRESULT;
    unsafe fn GetIInspectableFromHandle(&self, id: u64, o: *mut *mut c_void) -> HRESULT;
    unsafe fn GetHandleFromIInspectable(&self, o: *mut c_void, id: *mut u64) -> HRESULT;
    unsafe fn HitTest(&self, r: RECT, n: *mut u32, h: *mut *mut u64) -> HRESULT;
    unsafe fn RegisterInstance(&self, o: *mut c_void, id: *mut u64) -> HRESULT;
    unsafe fn GetInitializationData(&self, s: *mut *mut u16) -> HRESULT;
}
/// Windows.UI.Xaml.IDependencyObject: so interessa o Dispatcher. Os tres primeiros sao os metodos de IInspectable.
#[interface("5C526665-F60E-4912-AF59-5FE0680F089D")]
unsafe trait IDependencyObject: IUnknown {
    unsafe fn i1(&self) -> HRESULT;
    unsafe fn i2(&self) -> HRESULT;
    unsafe fn i3(&self) -> HRESULT;
    unsafe fn GetValue(&self) -> HRESULT;
    unsafe fn SetValue(&self) -> HRESULT;
    unsafe fn ClearValue(&self) -> HRESULT;
    unsafe fn ReadLocalValue(&self) -> HRESULT;
    unsafe fn GetAnimationBaseValue(&self) -> HRESULT;
    unsafe fn Dispatcher(&self, d: *mut *mut c_void) -> HRESULT;
}

/// Windows.UI.Xaml.IUIElement: so interessa a opacidade.
#[interface("676D0BE9-B65C-41C6-BA40-58CF87F201C1")]
unsafe trait IUIElement: IUnknown {
    unsafe fn i1(&self) -> HRESULT;
    unsafe fn i2(&self) -> HRESULT;
    unsafe fn i3(&self) -> HRESULT;
    unsafe fn DesiredSize(&self) -> HRESULT;
    unsafe fn AllowDrop(&self) -> HRESULT;
    unsafe fn SetAllowDrop(&self) -> HRESULT;
    unsafe fn Opacity(&self, v: *mut f64) -> HRESULT;
    unsafe fn SetOpacity(&self, v: f64) -> HRESULT;
}

/// Os servicos de diagnostico aceitam chamada de qualquer thread; o que toca em elemento vai pelo dispatcher dele.
#[derive(Clone)]
struct Servicos {
    diag: IXamlDiagnostics,
    arvore: IVisualTreeService,
}
unsafe impl Send for Servicos {}
unsafe impl Sync for Servicos {}

struct Alvo {
    id: u64,
    /// Opacidade que o Windows usava, para devolver igual.
    original: f64,
    fila: CoreDispatcher,
}

static ALVOS: Mutex<Vec<Alvo>> = Mutex::new(Vec::new());
/// Grades diretamente dentro de uma barra. A miniatura das janelas usa o mesmo fundo, mas nao entra aqui.
static BARRAS: Mutex<(Vec<u64>, Vec<u64>)> = Mutex::new((Vec::new(), Vec::new()));
/// (moldura dos avisos, aviso de volume). Brilho e outros avisos usam a mesma moldura e nao podem sumir.
static VOLUME: Mutex<(Option<u64>, Option<u64>)> = Mutex::new((None, None));
static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn log(f: impl FnOnce() -> String) {
    if let Ok(mut g) = LOG.lock()
        && let Some(a) = g.as_mut()
    {
        let _ = writeln!(a, "{}", f());
    }
}

unsafe fn texto(p: *const u16) -> String {
    if p.is_null() { String::new() } else { unsafe { PCWSTR(p).to_string().unwrap_or_default() } }
}

/// Elementos que a conexao listou e depois nao achou.
static SEM_OBJETO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Servicos {
    unsafe fn objeto<T: Interface>(&self, id: u64) -> Result<T> {
        unsafe {
            let mut o = std::ptr::null_mut();
            self.diag.GetIInspectableFromHandle(id, &mut o).ok()?;
            IUnknown::from_raw(o).cast()
        }
    }

    unsafe fn dispatcher(&self, id: u64) -> Option<CoreDispatcher> {
        unsafe {
            let dep: IDependencyObject = self.objeto(id).inspect_err(|_| { SEM_OBJETO.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }).ok()?;
            let mut d = std::ptr::null_mut();
            dep.Dispatcher(&mut d).ok().ok()?;
            (!d.is_null()).then(|| CoreDispatcher::from_raw(d))
        }
    }

    /// Chamar na thread do elemento, como a proxima.
    unsafe fn original(&self, id: u64) -> f64 {
        let mut v = 1.0;
        unsafe {
            if let Ok(e) = self.objeto::<IUIElement>(id) {
                let _ = e.Opacity(&mut v);
            }
        }
        v
    }

    unsafe fn opacidade(&self, id: u64, valor: f64) -> Result<()> {
        unsafe { self.objeto::<IUIElement>(id)?.SetOpacity(valor).ok() }
    }

    fn agendar(&self, id: u64, fila: &CoreDispatcher, valor: f64) {
        let s = self.clone();
        let _ = fila.RunAsync(
            CoreDispatcherPriority::Normal,
            &DispatchedHandler::new(move || {
                let s = &s;
                let r = catch_unwind(AssertUnwindSafe(|| unsafe { s.opacidade(id, valor) }));
                log(|| format!("opacidade id={id:x} valor={valor} -> {r:?}"));
                Ok(())
            }),
        );
    }
}

#[implement(IVisualTreeServiceCallback2, IVisualTreeServiceCallback)]
struct Vigia(Servicos);

impl Vigia {
    /// Mesma thread da moldura: esconde na hora, antes de o aviso original aparecer.
    unsafe fn entrou(&self, id: u64, nome: &str) {
        unsafe {
            let Ok(mut v) = VOLUME.lock() else { return };
            match nome {
                "ConfirmatorFrameCanvas" => v.0 = Some(id),
                "VolumeConfirmator" => v.1 = Some(id),
                _ => return,
            }
            let (Some(moldura), Some(_)) = *v else { return };
            drop(v);
            if ALVOS.lock().is_ok_and(|a| a.iter().any(|x| x.id == moldura)) {
                return;
            }
            // Sem como devolver depois, nao esconde.
            let Some(fila) = self.0.dispatcher(moldura) else { return };
            let original = self.0.original(moldura);
            let r = self.0.opacidade(moldura, 0.0);
            log(|| format!("volume escondido -> {r:?}"));
            if let Ok(mut a) = ALVOS.lock() {
                a.push(Alvo { id: moldura, original, fila });
            }
            if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\LiquidWindows.Volume")) {
                let _ = SetEvent(ev);
                let _ = CloseHandle(ev);
            }
        }
    }

    unsafe fn saiu(&self, id: u64) {
        let Ok(mut v) = VOLUME.lock() else { return };
        if v.0 == Some(id) {
            v.0 = None;
        } else if v.1 == Some(id) {
            v.1 = None;
            let moldura = v.0;
            drop(v);
            if let Some(m) = moldura {
                let guardado = ALVOS.lock().ok().and_then(|mut a| {
                    let i = a.iter().position(|x| x.id == m)?;
                    Some(a.remove(i).original)
                });
                let _ = unsafe { self.0.opacidade(m, guardado.unwrap_or(1.0)) };
            }
        }
    }
}

impl IVisualTreeServiceCallback_Impl for Vigia_Impl {
    unsafe fn OnVisualTreeChange(&self, rel: Relacao, el: Elemento, mudanca: i32) -> HRESULT {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            painel::mudou(&self.0, &rel, &el, mudanca);
            if mudanca != 0 {
                if let Ok(mut b) = BARRAS.lock() {
                    b.0.retain(|x| *x != el.id);
                    b.1.retain(|x| *x != el.id);
                }
                let saiu = ALVOS.lock().ok().and_then(|mut a| {
                    let i = a.iter().position(|x| x.id == el.id)?;
                    Some(a.remove(i).original)
                });
                // O Windows pode reusar o mesmo elemento: ele vai embora como chegou.
                if let Some(v) = saiu {
                    let _ = self.0.opacidade(el.id, v);
                }
                self.saiu(el.id);
                return;
            }
            let tipo = texto(el.tipo);
            log(|| {
                format!("+ {:x} pai={:x} {} #{} t={}", el.id, rel.pai, tipo, texto(el.nome), GetCurrentThreadId())
            });
            let nome = texto(el.nome);
            self.entrou(el.id, &nome);
            let na_barra = BARRAS.lock().is_ok_and(|mut b| {
                if tipo == "Taskbar.TaskbarFrame" {
                    b.0.push(el.id);
                } else if b.0.contains(&rel.pai) {
                    b.1.push(el.id);
                }
                b.1.contains(&rel.pai)
            });
            if na_barra
                && (tipo == "Taskbar.TaskbarBackground" || nome == "ScreenEdgeStroke")
                && let Some(fila) = self.0.dispatcher(el.id)
            {
                let original = self.0.original(el.id);
                self.0.agendar(el.id, &fila, 0.0);
                if let Ok(mut a) = ALVOS.lock() {
                    a.push(Alvo { id: el.id, original, fila });
                }
            }
        }));
        S_OK
    }
}
impl IVisualTreeServiceCallback2_Impl for Vigia_Impl {
    unsafe fn OnElementStateChanged(&self, _: u64, _: i32, _: *const u16) -> HRESULT {
        S_OK
    }
}

/// Vive enquanto o Explorer viver: aplica quando o programa chama, desfaz quando ele some.
/// Comeca a olhar a tela do Explorer, o que ja tira o fundo da barra e o volume antigo.
unsafe fn envidracar(s: &Servicos, vigia: &IVisualTreeServiceCallback) {
    let r = unsafe { s.arvore.AdviseVisualTreeChange(vigia.as_raw()) };
    log(|| format!("aplicar -> {r:?}"));
}
/// Para de olhar e devolve tudo.
unsafe fn desenvidracar(s: &Servicos, vigia: &IVisualTreeServiceCallback) {
    let _ = unsafe { s.arvore.UnadviseVisualTreeChange(vigia.as_raw()) };
    unsafe { painel::desligar(true) };
    if let Ok(mut b) = BARRAS.lock() {
        *b = Default::default();
    }
    if let Ok(mut v) = VOLUME.lock() {
        *v = (None, None);
    }
    let alvos = ALVOS.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
    for a in &alvos {
        s.agendar(a.id, &a.fila, a.original);
    }
    log(|| format!("desfeito em {} barras", alvos.len()));
}

unsafe fn plantao(s: Servicos, versao: &str) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let aplicar = CreateEventW(None, false, true, &HSTRING::from(format!("Local\\LiquidWindows.Aplicar.{versao}")))?;
        painel::EXPLORER.store(true, std::sync::atomic::Ordering::Relaxed);
        // Uma conexao so por processo: com duas, a primeira para de receber o que muda na tela.
        let olhar = CreateEventW(None, false, false, w!("Local\\LiquidWindows.Olhar"))?;
        let dock = CreateEventW(None, false, false, w!("Local\\LiquidWindows.Dock"))?;
        let vigia: IVisualTreeServiceCallback = Vigia(s.clone()).into();
        let mut sumico = sumir::Sumico::default();
        loop {
            // Se a barra nao quis voltar da ultima vez, insiste.
            while WaitForSingleObject(aplicar, if sumico.escondeu() { 1000 } else { INFINITE }) == WAIT_TIMEOUT {
                sumico.mostrar();
            }
            let Ok(vivo) = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\LiquidWindows.Vivo")) else {
                continue;
            };
            let mut vidro = !sumir::sem_vidro();
            if vidro {
                envidracar(&s, &vigia);
            }
            pastas::vigiar();
            explorador::vigiar();
            // Volta quando o programa solta o mutex ou morre segurando ele.
            sumico.cuidar();
            loop {
                // Com a barra escondida, confere sempre: o programa pode travar sem morrer.
                match WaitForMultipleObjects(&[vivo, olhar, dock], false, sumico.espera().unwrap_or(INFINITE)) {
                    r if r.0 == 1 => painel::no_explorer(&s),
                    r if r.0 == 2 => {
                        sumico.cuidar();
                        let quer = !sumir::sem_vidro();
                        if quer != vidro {
                            vidro = quer;
                            if quer { envidracar(&s, &vigia) } else { desenvidracar(&s, &vigia) }
                        }
                    }
                    r if r == WAIT_TIMEOUT => {}
                    _ => break,
                }
                sumico.vigiar();
            }
            // Primeiro a barra: e o que mais faz falta.
            sumico.voltar();
            let _ = ReleaseMutex(vivo);
            let _ = CloseHandle(vivo);
            if vidro {
                desenvidracar(&s, &vigia);
            }
        }
    }
}

#[implement(IObjectWithSite)]
struct Tap;

impl IObjectWithSite_Impl for Tap_Impl {
    fn SetSite(&self, site: Ref<'_, IUnknown>) -> Result<()> {
        let Some(site) = site.as_ref() else { return Ok(()) };
        let s = Servicos { diag: site.cast()?, arvore: site.cast()? };
        let mut versao = String::new();
        let mut entrega = None;
        unsafe {
            let mut p = std::ptr::null_mut();
            if s.diag.GetInitializationData(&mut p).is_ok() && !p.is_null() {
                let dados = BSTR::from_raw(p).to_string();
                if dados == pastas::MARCA {
                    pastas::chegou(s);
                    return Ok(());
                }
                // Processo so de pastas: aqui nao ha barra nem paineis.
                if let Some(caminho) = dados.strip_prefix("pasta|") {
                    if !caminho.is_empty() && let Ok(mut g) = LOG.lock() && g.is_none() {
                        *g = std::fs::File::create(caminho).ok();
                    }
                    explorador::vigiar();
                    pastas::vigiar();
                    return Ok(());
                }
                let mut partes = dados.split('|');
                versao = partes.next().unwrap_or_default().to_owned();
                let caminho = partes.next().unwrap_or_default();
                let h: Vec<HANDLE> = partes.next().unwrap_or_default().split(',')
                    .filter_map(|x| x.parse::<isize>().ok()).map(|x| HANDLE(x as _)).collect();
                if let [programa, fim, olhar, mapa] = h[..] {
                    entrega = Some(painel::Entrega { programa, fim, olhar, mapa });
                }
                if !caminho.is_empty()
                    && let Ok(mut g) = LOG.lock()
                {
                    *g = std::fs::File::create(caminho).ok();
                }
            }
        }
        tema::guardar(&s);
        // Nunca chamar Advise daqui: trava a thread de interface do Explorer.
        // `thread::spawn` derrubaria o Explorer se faltasse memoria; assim vira um erro comum.
        std::thread::Builder::new().name("PearGlass".into()).spawn(move || {
            let (s, entrega) = (s, entrega);
            let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                match entrega {
                    Some(e) => painel::rodar(s, e),
                    None => drop(plantao(s, &versao)),
                }
            }));
        }).map_err(|_| Error::from(E_OUTOFMEMORY))?;
        Ok(())
    }
    fn GetSite(&self, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IClassFactory)]
struct Fabrica;

impl IClassFactory_Impl for Fabrica_Impl {
    fn CreateInstance(&self, fora: Ref<'_, IUnknown>, iid: *const GUID, obj: *mut *mut c_void) -> Result<()> {
        if fora.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let t: IUnknown = Tap.into();
        unsafe { t.query(iid, obj).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(clsid: *const GUID, iid: *const GUID, obj: *mut *mut c_void) -> HRESULT {
    unsafe {
        if clsid.is_null() || iid.is_null() || obj.is_null() {
            return E_POINTER;
        }
        *obj = std::ptr::null_mut();
        if *clsid != CLSID_TAP {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let f: IUnknown = Fabrica.into();
        f.query(iid, obj)
    }
}

/// A thread de plantao mora aqui dentro, entao a DLL nunca pode ser descarregada.
#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}
