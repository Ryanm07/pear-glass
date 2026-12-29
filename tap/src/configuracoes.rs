//! Janela de Configuracoes do Windows em vidro fosco. O Windows pinta um fundo so, por tras da pagina inteira, e os cartoes
//! ja sao quase transparentes: troca-se esse fundo pelo desfoque do proprio Windows com a nossa cor por cima, sem tocar neles.
//! Os outros paineis tem o vidro desenhado pelo programa; aqui nao, e nada fica rodando com a janela parada.
use crate::{Elemento, Servicos, log, painel::*, texto};
use std::{ffi::c_void, panic::{AssertUnwindSafe, catch_unwind}, sync::{Mutex, atomic::{AtomicBool, AtomicU8, Ordering::Relaxed}}};
use windows::UI::{Composition::{CompositionBrush, Compositor, ICompositionSupportsSystemBackdrop}, Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler}};
use windows_core::*;

/// Este processo e o das Configuracoes.
pub static AQUI: AtomicBool = AtomicBool::new(false);
/// Onde o programa deixa a cor pronta (0 = nao mexer). O igual a este fica em app/src/tap.rs.
const PEDIDO: usize = 4084;
/// Logo que a pagina nasce o Windows ainda esta arrumando o fundo dela: confere mais algumas vezes.
pub static REVER: AtomicU8 = AtomicU8::new(0);

const JANELA: GUID = GUID::from_values(2469561353, 20129, 19194, [131, 220, 12, 78, 115, 232, 139, 177]);
const JANELA3: GUID = GUID::from_values(3071007901, 7221, 17962, [155, 151, 128, 141, 90, 249, 242, 142]);
const MATERIAL: GUID = GUID::from_values(1887381237, 1069, 23462, [161, 200, 203, 198, 98, 70, 247, 161]);
const CONTROLES: GUID = GUID::from_values(1195061339, 34685, 19509, [143, 202, 70, 160, 95, 150, 96, 122]);
const PROPRIEDADES: GUID = GUID::from_values(1548904037, 62990, 18706, [175, 89, 95, 224, 104, 15, 8, 157]);

struct Vestida {
    janela: ICompositionSupportsSystemBackdrop,
    desfoque: CompositionBrush,
    tinta: IUnknown,
    cor: u32,
    /// O fundo que a pagina tinha.
    fundo: Option<IUnknown>,
    /// O material do Windows estava ligado.
    material: bool,
}
/// Objetos do XAML: so tocar na thread da pagina.
struct Pagina { id: u64, fila: CoreDispatcher, vestida: Option<Vestida> }
unsafe impl Send for Pagina {}
static PAGINA: Mutex<Option<Pagina>> = Mutex::new(None);

unsafe fn fabrica(nome: &str, iid: GUID) -> Option<IUnknown> {
    link!("combase.dll" "system" fn RoGetActivationFactory(nome: *mut c_void, iid: *const GUID, o: *mut *mut c_void) -> HRESULT);
    unsafe {
        let (nome, mut p) = (HSTRING::from(nome), std::ptr::null_mut());
        RoGetActivationFactory(std::mem::transmute_copy(&nome), &iid, &mut p).ok().ok()?;
        (!p.is_null()).then(|| IUnknown::from_raw(p))
    }
}
/// O material que o Windows poe atras da pagina. `por`: liga ou desliga.
unsafe fn material(controle: &IUnknown, por: Option<bool>) -> Option<bool> {
    type Ler = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut bool) -> HRESULT;
    type Escrever = unsafe extern "system" fn(*mut c_void, *mut c_void, bool) -> HRESULT;
    unsafe {
        let f = fabrica("Microsoft.UI.Xaml.Controls.BackdropMaterial", MATERIAL)?;
        if let Some(v) = por {
            return metodo::<Escrever>(&f, 7)(f.as_raw(), controle.as_raw(), v).is_ok().then_some(v);
        }
        let mut v = false;
        metodo::<Ler>(&f, 8)(f.as_raw(), controle.as_raw(), &mut v).is_ok().then_some(v)
    }
}
fn mesmo(a: &Option<IUnknown>, b: &IUnknown) -> bool {
    a.as_ref().and_then(|a| a.cast::<IUnknown>().ok()) == b.cast::<IUnknown>().ok()
}
fn pedido() -> u32 {
    ESTADO.lock().ok().filter(|e| e.mapa != 0).map_or(0, |e| unsafe { std::ptr::read_volatile((e.mapa + PEDIDO) as *const u32) })
}

/// Na thread da pagina. Repetir nao custa: so mexe no que nao esta como deveria.
unsafe fn conferir(s: &Servicos, id: u64) -> Option<()> {
    unsafe {
        let cor = pedido();
        // Tirada da lista enquanto se mexe: o XAML pode chamar o vigia de volta.
        let mut antes = PAGINA.lock().ok()?.as_mut().filter(|p| p.id == id)?.vestida.take();
        let o = s.objeto::<IUnknown>(id).ok()?;
        if cor == 0 {
            if let Some(v) = antes { devolver(&o, v); }
            return Some(());
        }
        let controle = como(&o, &CONTROLE)?;
        if antes.is_none() {
            let w = objeto(&fabrica("Windows.UI.Xaml.Window", JANELA)?, 6)?;
            let c: Compositor = objeto(&como(&w, &JANELA3)?, 6)?.cast().ok()?;
            antes = Some(Vestida { janela: w.cast().ok()?, desfoque: c.CreateHostBackdropBrush().ok()?.cast().ok()?, tinta: solido(cor)?, cor, fundo: None, material: false });
        }
        let mut v = antes?;
        if v.cor != cor && let Some(nova) = solido(cor) {
            let velha = std::mem::replace(&mut v.tinta, nova);
            v.cor = cor;
            if mesmo(&objeto(&controle, 36), &velha) {
                let _ = metodo::<Por>(&controle, 37)(controle.as_raw(), v.tinta.as_raw());
            }
        }
        // Ligado, ele trocaria o nosso fundo a cada vez que a janela ganha ou perde o foco.
        if material(&controle, None) == Some(true) && material(&controle, Some(false)).is_some() {
            v.material = true;
        }
        let atual = objeto(&controle, 36);
        if !mesmo(&atual, &v.tinta) {
            v.fundo = atual;
            let r = metodo::<Por>(&controle, 37)(controle.as_raw(), v.tinta.as_raw());
            log(|| format!("configuracoes: cor {cor:08x} -> {r:?}"));
        }
        if v.janela.SystemBackdrop().ok().as_ref() != Some(&v.desfoque) {
            let r = v.janela.SetSystemBackdrop(&v.desfoque);
            log(|| format!("configuracoes: vidro -> {r:?}"));
        }
        let mut p = PAGINA.lock().ok()?;
        match p.as_mut().filter(|p| p.id == id) {
            Some(p) => p.vestida = Some(v),
            // Desligaram no meio: desfaz agora mesmo.
            None => {
                drop(p);
                devolver(&o, v);
            }
        }
        Some(())
    }
}
unsafe fn devolver(o: &IUnknown, v: Vestida) {
    unsafe {
        if let Some(c) = como(o, &CONTROLE) && mesmo(&objeto(&c, 36), &v.tinta) {
            // Primeiro o fundo que ela mesma pede. Se nao for o de antes, vale o guardado.
            if let (Some(d), Some(f)) = (como(o, &PROPRIEDADES), fabrica("Windows.UI.Xaml.Controls.Control", CONTROLES).and_then(|f| objeto(&f, 21))) {
                let _ = metodo::<Por>(&d, 8)(d.as_raw(), f.as_raw());
            }
            if let Some(g) = &v.fundo && !mesmo(&objeto(&c, 36), g) {
                let _ = metodo::<Por>(&c, 37)(c.as_raw(), g.as_raw());
            }
        }
        if v.janela.SystemBackdrop().ok().as_ref() == Some(&v.desfoque) {
            let _ = v.janela.SetSystemBackdrop(None);
        }
        let r = if v.material { como(o, &CONTROLE).and_then(|c| material(&c, Some(true))) } else { None };
        log(|| format!("configuracoes: devolvida, material {r:?}"));
    }
}

/// Um elemento entrou ou saiu. So a pagina inteira interessa.
pub unsafe fn mudou(s: &Servicos, el: &Elemento, mudanca: i32) {
    if mudanca != 0 {
        if let Ok(mut p) = PAGINA.lock() && p.as_ref().is_some_and(|p| p.id == el.id) {
            let velha = p.take();
            drop(p);
            drop(velha);
        }
        return;
    }
    if unsafe { texto(el.tipo) } != "SystemSettings.View.RootPage" { return }
    let Some(fila) = (unsafe { s.dispatcher(el.id) }) else { return };
    if let Ok(mut p) = PAGINA.lock() {
        let velha = p.replace(Pagina { id: el.id, fila, vestida: None });
        drop(p);
        drop(velha);
    }
    REVER.store(12, Relaxed);
    olhar(s);
}
pub fn achou() -> bool { PAGINA.lock().is_ok_and(|p| p.is_some()) }
pub fn olhar(s: &Servicos) {
    let Some((id, fila)) = PAGINA.lock().ok().and_then(|p| p.as_ref().map(|p| (p.id, p.fila.clone()))) else { return };
    let s = s.clone();
    let _ = fila.RunAsync(CoreDispatcherPriority::Normal, &DispatchedHandler::new(move || {
        let s = &s;
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { conferir(s, id) }));
        Ok(())
    }));
}
pub fn desligar(s: &Servicos) {
    let Some(Pagina { id, fila, vestida: Some(v) }) = PAGINA.lock().ok().and_then(|mut p| p.take()) else { return };
    let (s, v) = (s.clone(), Mutex::new(Some(Solta(v))));
    let _ = fila.RunAsync(CoreDispatcherPriority::High, &DispatchedHandler::new(move || {
        let (s, v) = (&s, &v);
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            if let (Ok(o), Some(v)) = (s.objeto::<IUnknown>(id), v.lock().ok().and_then(|mut v| v.take())) { devolver(&o, v.0); }
        }));
        Ok(())
    }));
}
struct Solta(Vestida);
unsafe impl Send for Solta {}
