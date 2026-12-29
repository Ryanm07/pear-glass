//! Paineis que moram em outro processo (internet e som, calendario). Aqui nao ha nome combinado:
//! o calendario roda isolado e nao enxerga os nossos. O programa entrega os handles prontos nos dados de inicio.
use crate::{SEM_OBJETO, IVisualTreeServiceCallback, IVisualTreeServiceCallback2, IVisualTreeServiceCallback2_Impl,
    IVisualTreeServiceCallback_Impl, Elemento, Relacao, Servicos, log, texto};
use std::{ffi::c_void, panic::{AssertUnwindSafe, catch_unwind}, sync::{Mutex, MutexGuard, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows::{
    UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler},
    Win32::{Foundation::*, System::{Com::*, Memory::*, Threading::*, WinRT::RoActivateInstance}},
};
use windows_core::*;
use crate::{configuracoes, pecas::{self, Dono, Molde, Peca, Tinta}, tema};

pub const PANEL: GUID = GUID::from_u128(0xa50a4bbd_8361_469c_90da_e9a40c7474df);
pub const BORDER: GUID = GUID::from_u128(0x797c4539_45bd_4633_a044_bfb02ef5170f);
pub const GRID2: GUID = GUID::from_u128(0xf76efa41_380e_45db_be87_9e1326ba4b57);
pub const FRAMEWORK: GUID = GUID::from_u128(0xa391d09b_4a99_4b7c_9d8d_6fa5d01f6fbf);
pub const SOLIDO: GUID = GUID::from_u128(0x9d850850_66f3_48df_9a8f_824bd5e070af);
pub const PINCEL: GUID = GUID::from_u128(0x8806a321_1e06_422c_a1cc_01696559e021);
pub const APRESENTA: GUID = GUID::from_u128(0x997b1b17_3bf8_432b_8fd9_68c7bab21f9d);
pub const CONTROLE: GUID = GUID::from_u128(0xa8912263_2951_4f58_a9c5_5a134eaa7f07);
pub const FORMA: GUID = GUID::from_u128(0x786f2b75_9aa0_454d_ae06_a2466e37c832);
pub const UIELEMENT: GUID = GUID::from_u128(0x676d0be9_b65c_41c6_ba40_58cf87f201c1);

/// Metodo pela posicao na interface: evita trazer todas as definicoes do XAML.
pub unsafe fn metodo<F>(o: &IUnknown, i: usize) -> F {
    unsafe { std::mem::transmute_copy(&*(*(o.as_raw() as *const *const *const c_void)).add(i)) }
}
pub unsafe fn como(o: &IUnknown, iid: &GUID) -> Option<IUnknown> {
    unsafe {
        let mut p = std::ptr::null_mut();
        o.query(iid, &mut p).is_ok().then(|| IUnknown::from_raw(p))
    }
}
pub type Pegar<T> = unsafe extern "system" fn(*mut c_void, *mut T) -> HRESULT;
pub unsafe fn numero(o: &IUnknown, i: usize) -> f64 {
    unsafe {
        let mut v = 0f64;
        let _ = metodo::<Pegar<f64>>(o, i)(o.as_raw(), &mut v);
        v
    }
}
pub unsafe fn objeto(o: &IUnknown, i: usize) -> Option<IUnknown> {
    unsafe {
        let mut p = std::ptr::null_mut();
        let _ = metodo::<Pegar<*mut c_void>>(o, i)(o.as_raw(), &mut p);
        (!p.is_null()).then(|| IUnknown::from_raw(p))
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Ret { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

/// Onde o elemento esta dentro da janela dele.
pub unsafe fn lugar(o: &IUnknown) -> Option<Ret> {
    unsafe {
        let (u, f) = (como(o, &UIELEMENT)?, como(o, &FRAMEWORK)?);
        let mut t = std::ptr::null_mut();
        type Para = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
        metodo::<Para>(&u, 98)(u.as_raw(), std::ptr::null_mut(), &mut t).ok().ok()?;
        let t = IUnknown::from_raw(t);
        let r = Ret { w: numero(&f, 13) as f32, h: numero(&f, 14) as f32, ..Default::default() };
        let mut s = Ret::default();
        type Limites = unsafe extern "system" fn(*mut c_void, Ret, *mut Ret) -> HRESULT;
        metodo::<Limites>(&t, 9)(t.as_raw(), r, &mut s).ok().ok()?;
        Some(s)
    }
}

pub struct Entrega { pub programa: HANDLE, pub fim: HANDLE, pub olhar: HANDLE, pub mapa: HANDLE }
unsafe impl Send for Entrega {}

/// Um painel na memoria dividida com o programa. O igual a este fica em app/src/tap.rs.
#[repr(C)]
#[derive(Clone, Copy)]
struct Vaga { id: u64, thread: u32, vez: u32, lugar: Ret, tipo: u32, resto: u32 }
const VAGAS: usize = 16;
/// Vaga de quem saiu da tela.
const FORA: usize = usize::MAX;
/// Tipos de vaga: cada um mora em outra classe de janela.
const PAINEL: u32 = 0;
const MINIATURA: u32 = 1;
const DICA: u32 = 2;
const INICIO: u32 = 3;
const BUSCA: u32 = 4;
const MENU: u32 = 5;
/// Menu dos botoes de programa na barra (sites recentes, fechar janela...).
const LISTA: u32 = 6;
/// Id da grade que ja tem vidro por baixo (so no SearchHost).
const VIDRO_BUSCA: usize = 4056;
/// Cor do vidro escolhida pelo programa (vermelho, verde, azul, forca) e se o tema e claro.
pub const COR: usize = 4064;
/// Fim da memoria dividida: 1 enquanto o programa quer vidro nos paineis do Explorer.
const LIGADO: usize = 4092;
/// Recado para o programa, no mesmo lugar: esta conexao nao acha nada.
const SURDA: u32 = 2;
/// Conectou antes de existir qualquer coisa na tela: o que nascer depois nao e avisado a esta conexao.
const VAZIA: u32 = 3;
/// Ja chegou algum elemento nesta conexao?
static CHEGOU: AtomicBool = AtomicBool::new(false);

/// Fundo e linha de contorno: (interface, ler, escrever).
const PINCEIS: [(GUID, usize, usize); 6] = [(PANEL, 7, 8), (GRID2, 6, 7), (BORDER, 10, 11), (BORDER, 6, 7), (APRESENTA, 22, 23), (APRESENTA, 14, 15)];
/// Na mesma ordem de cima, como o servico de diagnostico conhece cada propriedade.
pub const NOMES_PINCEIS: [PCWSTR; 6] = [
    w!("Windows.UI.Xaml.Controls.Panel.Background"), w!("Windows.UI.Xaml.Controls.Grid.BorderBrush"),
    tema::FUNDO, tema::CONTORNO,
    w!("Windows.UI.Xaml.Controls.ContentPresenter.Background"), w!("Windows.UI.Xaml.Controls.ContentPresenter.BorderBrush"),
];
const NOMES: [&str; 5] = ["ControlCenterRegion", "MediaTransportControlsRegion", "NotificationCenterGrid", "CalendarCenterGrid", "OverflowFlyoutBackgroundBorder"];

/// Objetos do XAML: so tocar na thread do elemento.
#[derive(Clone, Default)]
struct Pinceis { nosso: Option<IUnknown>, originais: [Option<IUnknown>; 6], sombra: Option<IUnknown>, opacidade: Option<f64>, dono: Option<IUnknown> }
unsafe impl Send for Pinceis {}
struct Alvo { id: u64, pai: u64, tipo: u32, vaga: usize, fila: CoreDispatcher, pinceis: Pinceis }

#[derive(Default)]
pub struct Estado {
    alvos: Vec<Alvo>, rastro: Vec<u64>, pub mapa: usize,
    pub pecas: Vec<Peca>,
    /// Pai e filho podem chegar em qualquer ordem: (filho, pai) esperando o pai, e pais ja conhecidos.
    pub espera: Vec<(u64, u64)>, pub donos: Vec<(u64, Dono)>,
    pub tintas: Vec<Tinta>,
    /// Menu Iniciar: (elemento, e a pasta aberta, ja e a grade de dentro). Nos outros paineis: (elemento, _, e a moldura do calendario).
    pub ramos: Vec<(u64, bool, bool)>,
    /// Linhas de menu do botao direito: o fundo delas mora no filho.
    itens: Vec<u64>,
    /// Fundos que chegaram antes da linha deles: (fundo, linha). Acontece com menu que ja existia.
    soltos: Vec<(u64, u64)>,
}
impl Estado {
    /// Uma linha de menu apareceu: devolve o fundo dela, se ele ja tinha passado.
    fn linha(&mut self, id: u64) -> Option<u64> {
        if !self.itens.contains(&id) {
            self.itens.push(id);
        }
        let i = self.soltos.iter().position(|x| x.1 == id)?;
        Some(self.soltos.remove(i).0)
    }
    /// Um fundo apareceu: diz se e de uma linha conhecida. Se nao for, espera por ela.
    fn fundo_de_linha(&mut self, id: u64, pai: u64) -> bool {
        if self.itens.contains(&pai) {
            return true;
        }
        self.soltos.retain(|x| x.0 != id);
        if self.soltos.len() >= 400 {
            self.soltos.remove(0);
        }
        self.soltos.push((id, pai));
        false
    }
}
pub static ESTADO: Mutex<Estado> = Mutex::new(Estado { alvos: Vec::new(), rastro: Vec::new(), mapa: 0, pecas: Vec::new(), espera: Vec::new(), donos: Vec::new(), tintas: Vec::new(), ramos: Vec::new(), itens: Vec::new(), soltos: Vec::new() });
/// Este processo e o Explorer: la as dicas ganham vidro de verdade por baixo.
pub static EXPLORER: AtomicBool = AtomicBool::new(false);
/// A lista de cada programa da barra mora numa thread so dela.
static THREAD_LISTA: AtomicU32 = AtomicU32::new(0);
/// Este processo e o do menu Iniciar.
pub static INICIAR: AtomicBool = AtomicBool::new(false);
static PESQUISA: AtomicBool = AtomicBool::new(false);
/// Com o Iniciar aberto a janela da busca fica viva, mas a pagina dela some por opacidade.
static PAGINA: Mutex<Pagina> = Mutex::new(Pagina { escondida: false, motivo: None, olhada: None });
/// Tempo que o vidro tem para chegar depois que a pagina aparece. Passou disso, o fundo do Windows volta.
const FOLEGO: Duration = Duration::from_millis(200);
#[derive(Clone, Copy, Default)]
struct Pagina { escondida: bool, motivo: Option<Instant>, olhada: Option<Instant> }
impl Pagina {
    fn olhar(&mut self, escondida: bool, vidro: bool, agora: Instant) {
        // Fechada, ninguem olha: a primeira olhada depois de um tempo e a pagina abrindo.
        let abrindo = self.olhada.is_none_or(|t| agora.duration_since(t) > FOLEGO / 2);
        if escondida || vidro || abrindo {
            self.motivo = Some(agora);
        }
        (self.escondida, self.olhada) = (escondida, Some(agora));
    }
    /// Sem o fundo do Windows: escondida, com vidro por baixo ou ainda a espera dele.
    fn nua(&self, agora: Instant) -> bool {
        self.motivo.is_some_and(|t| agora.duration_since(t) < FOLEGO)
    }
}
/// Uma conexao de cada vez: a anterior termina de devolver os fundos antes de a nova comecar.
static TURNO: Mutex<()> = Mutex::new(());
static VEZ: AtomicU32 = AtomicU32::new(1);
/// Muda a cada desligamento: o que ficou na fila de antes nao vale mais.
static GERACAO: AtomicU32 = AtomicU32::new(0);
/// Conferencias ja pedidas e ainda nao feitas: (fila, geracao). Uma varre tudo, entao basta uma por fila.
static PEDIDAS: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());
struct Pedida(usize, u32, AtomicBool);
impl Pedida {
    /// So na primeira vez: depois disso, o que esta na lista ja e de outro pedido.
    fn soltar(&self) {
        if !self.2.swap(true, Relaxed) && let Ok(mut v) = PEDIDAS.lock() {
            v.retain(|x| *x != (self.0, self.1));
        }
    }
}
impl Drop for Pedida {
    // A fila pode morrer sem rodar o pedido.
    fn drop(&mut self) {
        self.soltar();
    }
}

pub unsafe fn solido(cor: u32) -> Option<IUnknown> {
    unsafe {
        let b: IUnknown = RoActivateInstance(&HSTRING::from("Windows.UI.Xaml.Media.SolidColorBrush")).ok()?.into();
        let c = como(&b, &SOLIDO)?;
        type Pintar = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
        metodo::<Pintar>(&c, 7)(c.as_raw(), cor).ok().ok()?;
        como(&b, &PINCEL)
    }
}
pub type Por = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;

/// A sombra do painel cai em volta dele, em cima do nosso vidro, e desenhava onde o painel antigo acabava. O vidro tem a dele.
const SOMBRA: GUID = GUID::from_values(3576809001, 44332, 24427, [173, 207, 251, 135, 40, 125, 24, 215]);
pub unsafe fn tirar_sombra(o: &IUnknown, guardada: &mut Option<IUnknown>) {
    unsafe {
        if let Some(x) = como(o, &SOMBRA) && let Some(s) = objeto(&x, 11)
            && metodo::<Por>(&x, 12)(x.as_raw(), std::ptr::null_mut()).is_ok()
        {
            *guardada = Some(s);
        }
    }
}
/// So se o Windows ainda nao pos outra.
pub unsafe fn por_sombra(o: &IUnknown, guardada: &Option<IUnknown>) {
    unsafe {
        if let (Some(s), Some(x)) = (guardada, como(o, &SOMBRA)) && objeto(&x, 11).is_none() {
            let _ = metodo::<Por>(&x, 12)(x.as_raw(), s.as_raw());
        }
    }
}

/// Troca os pinceis do painel por um transparente. Repetir nao custa: so mexe no que o Windows pos de volta.
unsafe fn despir(o: &IUnknown, p: &mut Pinceis) {
    unsafe {
        tirar_sombra(o, &mut p.sombra);
        if p.nosso.is_none() {
            p.nosso = solido(0);
        }
        let Some(nosso) = p.nosso.clone() else { return };
        for ((iid, ler, por), guardado) in PINCEIS.iter().zip(&mut p.originais) {
            let Some(x) = como(o, iid) else { continue };
            let Some(atual) = objeto(&x, *ler) else { continue };
            // Comparar identidade COM: sempre pelo IUnknown.
            if atual.cast::<IUnknown>().ok() == nosso.cast::<IUnknown>().ok() {
                continue;
            }
            if metodo::<Por>(&x, *por)(x.as_raw(), nosso.as_raw()).is_ok() {
                *guardado = Some(atual);
            }
        }
    }
}
/// Balao que ja veio sem fundo (um programa que morreu no meio, por exemplo): vale o fundo que o proprio balao pede.
unsafe fn curar(s: &Servicos, balao: u64, p: &mut Pinceis) {
    unsafe {
        for (guardado, ler) in p.originais[4..].iter_mut().zip([36, 40]) {
            let mut cor = 1u32;
            if let Some(x) = guardado.as_ref().and_then(|g| como(g, &SOLIDO)) {
                let _ = metodo::<Pegar<u32>>(&x, 6)(x.as_raw(), &mut cor);
            }
            if cor == 0
                && let Some(b) = s.objeto::<IUnknown>(balao).ok().and_then(|b| como(&b, &CONTROLE)).and_then(|c| objeto(&c, ler))
            {
                *guardado = Some(b);
            }
        }
    }
}

/// O fundo da miniatura e um controle inteiro do Windows: some por opacidade.
unsafe fn apagar(o: &IUnknown, p: &mut Pinceis) {
    unsafe {
        let Some(u) = como(o, &UIELEMENT) else { return };
        let atual = numero(&u, 9);
        if atual != 0.0 {
            p.opacidade = Some(atual);
            opacidade(&u, 0.0);
        }
    }
}
pub unsafe fn opacidade(u: &IUnknown, v: f64) {
    type Por = unsafe extern "system" fn(*mut c_void, f64) -> HRESULT;
    unsafe {
        let _ = metodo::<Por>(u, 10)(u.as_raw(), v);
    }
}
unsafe fn vestir(o: &IUnknown, p: Pinceis) {
    unsafe {
        // So devolve o que ainda e nosso: se o Windows ja trocou, vale o dele.
        if let (Some(v), Some(u)) = (p.opacidade, como(o, &UIELEMENT))
            && numero(&u, 9) == 0.0
        {
            opacidade(&u, v);
        }
        por_sombra(o, &p.sombra);
        let nosso = p.nosso.as_ref().and_then(|n| n.cast::<IUnknown>().ok());
        for (i, ((iid, ler, por), guardado)) in PINCEIS.iter().zip(&p.originais).enumerate() {
            if let (Some(x), Some(g)) = (como(o, iid), guardado)
                && objeto(&x, *ler).and_then(|a| a.cast::<IUnknown>().ok()) == nosso
            {
                let _ = metodo::<Por>(&x, *por)(x.as_raw(), g.as_raw());
                tema::religar(o, NOMES_PINCEIS[i], g);
            }
        }
    }
}

/// Na thread do elemento: garante o fundo transparente e anota onde ele esta.
unsafe fn conferir(s: &Servicos, id: u64) {
    unsafe {
        let Ok(o) = s.objeto::<IUnknown>(id) else { return };
        // Sem segurar a trava ao mexer no XAML, que pode chamar de volta o vigia.
        let Some((vaga, tipo, pai, mut p)) = ESTADO.lock().ok().filter(|e| e.mapa != 0).and_then(|e| e.alvos.iter().find(|a| a.id == id && a.vaga != FORA).map(|a| (a.vaga, a.tipo, a.pai, a.pinceis.clone()))) else { return };
        // A grade da busca so da a medida. Os pinceis ficam nas bordas filhas.
        if tipo != BUSCA {
            p.dono = Some(o.clone());
            if tipo == MINIATURA {
                apagar(&o, &mut p);
            } else {
                despir(&o, &mut p);
            }
            if tipo == DICA {
                curar(s, pai, &mut p);
            }
        }
        let l = lugar(&o).unwrap_or_default();
        if matches!(tipo, MENU | LISTA) {
            log(|| format!("menu {id:x} tipo={tipo} {l:?}"));
        }
        let Ok(mut e) = ESTADO.lock() else { return };
        let mapa = e.mapa;
        let Some(a) = e.alvos.iter_mut().find(|a| a.id == id).filter(|_| mapa != 0) else {
            // Desligaram no meio da troca: desfaz agora mesmo.
            drop(e);
            return vestir(&o, p);
        };
        std::mem::swap(&mut a.pinceis, &mut p);
        if mapa != 0 && a.vaga == vaga {
            let id = if tipo == BUSCA && (escondida() || !e.pecas.iter().any(|p| !p.fora && p.pai == id)) { 0 } else { id };
            let v = Vaga { id, thread: GetCurrentThreadId(), vez: VEZ.fetch_add(1, Relaxed), lugar: l, tipo, resto: 0 };
            std::ptr::write_volatile((mapa as *mut Vaga).add(vaga), v);
        }
    }
}

/// Sob a trava, antes de soltar a vista da memoria dividida.
unsafe fn busca_pronta(e: &Estado) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering::Acquire};
    if e.mapa == 0 { return 0 }
    unsafe { AtomicU64::from_ptr((e.mapa + VIDRO_BUSCA) as *mut u64).load(Acquire) }
}

fn escondida() -> bool {
    PAGINA.lock().is_ok_and(|p| p.escondida)
}
pub fn busca_nua() -> bool {
    PAGINA.lock().is_ok_and(|p| p.nua(Instant::now()))
}
unsafe fn olhar_pagina(s: &Servicos, raizes: &[u64], vidro: bool) {
    let some = raizes.iter().any(|id| unsafe {
        s.objeto::<IUnknown>(*id).ok().and_then(|o| como(&o, &UIELEMENT)).is_some_and(|u| numero(&u, 9) < 0.5)
    });
    if let Ok(mut p) = PAGINA.lock() {
        p.olhar(some, vidro, Instant::now());
    }
}

fn fundo_busca(tipo: &str, nome: &str) -> bool {
    tipo == "Windows.UI.Xaml.Controls.Border" && matches!(nome,
        "AppBorder" | "AccentAppBorder" | "LayerBorder" | "AccentLayerBorder" | "dropshadow")
}
/// Na thread de `fila`: confere todos os paineis e pecas dela de uma vez.
fn agendar(s: &Servicos, fila: &CoreDispatcher) {
    let s = s.clone();
    let esta = fila.as_raw() as usize;
    let geracao = GERACAO.load(Relaxed);
    let Ok(mut v) = PEDIDAS.lock() else { return };
    if v.contains(&(esta, geracao)) {
        return;
    }
    v.push((esta, geracao));
    drop(v);
    let pedida = Pedida(esta, geracao, AtomicBool::new(false));
    let _ = fila.RunAsync(CoreDispatcherPriority::High, &DispatchedHandler::new(move || {
        let s = &s;
        // Solta antes de olhar: o que chegar daqui em diante pede outra.
        pedida.soltar();
        if GERACAO.load(Relaxed) != geracao {
            return Ok(());
        }
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            let (paineis, pecas, cor, busca): (Vec<_>, Vec<_>, [f32; 5], u64) = ESTADO.lock().map(|e| {
                let cor = if e.mapa != 0 { std::ptr::read_volatile((e.mapa + COR) as *const [f32; 5]) } else { [0.0; 5] };
                (
                e.alvos.iter().filter(|a| a.vaga != FORA && a.fila.as_raw() as usize == esta).map(|a| a.id).collect(),
                e.pecas.iter().filter(|a| !a.fora && a.fila.as_raw() as usize == esta && !a.pronta(cor)).map(|a| (a.id, a.olheiro())).collect(),
                cor, if PESQUISA.load(Relaxed) { busca_pronta(&e) } else { 0 },
            )}).unwrap_or_default();
            if PESQUISA.load(Relaxed) {
                let raizes = ESTADO.lock().map(|e| e.rastro.clone()).unwrap_or_default();
                olhar_pagina(s, &raizes, busca != 0);
            }
            for id in paineis {
                conferir(s, id);
            }
            for (id, olheiro) in pecas {
                if olheiro.is_some_and(|(o, pincel, tom)| pecas::igual(&o, pincel, tom, cor)) {
                    continue;
                }
                pecas::conferir(s, id);
            }
        }));
        Ok(())
    }));
}
fn todos(s: &Servicos) {
    let mut filas: Vec<CoreDispatcher> = Vec::new();
    if let Ok(e) = ESTADO.lock() {
        for f in e.alvos.iter().map(|a| &a.fila).chain(e.pecas.iter().map(|a| &a.fila)) {
            if !filas.iter().any(|x| x.as_raw() == f.as_raw()) {
                filas.push(f.clone());
            }
        }
    }
    for f in &filas {
        agendar(s, f);
    }
}

/// Um elemento entrou ou saiu da tela.
pub unsafe fn mudou(s: &Servicos, rel: &Relacao, el: &Elemento, mudanca: i32) {
    unsafe {
        // La nada e nosso alem do fundo da pagina: os nomes de peca dos outros paineis nao podem valer.
        if configuracoes::AQUI.load(Relaxed) {
            return configuracoes::mudou(s, el, mudanca);
        }
        let Ok(mut e) = ESTADO.lock() else { return };
        if mudanca != 0 {
            e.rastro.retain(|x| *x != el.id);
            e.donos.retain(|x| x.0 != el.id);
            e.ramos.retain(|x| x.0 != el.id);
            e.itens.retain(|x| *x != el.id);
            e.soltos.retain(|x| x.0 != el.id);
            e.espera.retain(|x| x.0 != el.id);
            // O Windows guarda e reusa o que fecha: o original fica anotado ate o programa sair.
            let mapa = e.mapa;
            if let Some(a) = e.alvos.iter_mut().find(|a| a.id == el.id && a.vaga != FORA) {
                let vaga = std::mem::replace(&mut a.vaga, FORA);
                if mapa != 0 {
                    std::ptr::write_bytes((mapa as *mut Vaga).add(vaga), 0, 1);
                }
            }
            if let Some(x) = e.pecas.iter_mut().find(|x| x.id == el.id) {
                x.fora = true;
            }
            let peca = pecas::enxugar(&mut e);
            let velhos: Vec<_> = if e.alvos.iter().filter(|a| a.vaga == FORA).count() > 40 {
                let i = e.alvos.iter().position(|a| a.vaga == FORA);
                i.map(|i| e.alvos.remove(i)).into_iter().collect()
            } else {
                Vec::new()
            };
            drop(e);
            if let Some(p) = peca {
                pecas::devolver(p);
            }
            velhos.into_iter().for_each(devolver);
            return;
        }
        let (tipo, nome) = (texto(el.tipo), texto(el.nome));
        // Na busca nem o foco dos botoes nem a caixa da barra mudam.
        if PESQUISA.load(Relaxed) {
            if tipo == "Windows.UI.Xaml.Controls.Grid" && nome == "BorderGrid" {
                por_alvo(s, e, el.id, rel.pai, BUSCA);
            } else if tipo == "Windows.UI.Xaml.Controls.Grid" && nome == "RootGrid" {
                if !e.rastro.contains(&el.id) { e.rastro.push(el.id) }
            } else if fundo_busca(&tipo, &nome) {
                por_peca(s, e, el.id, rel.pai, Molde::Busca);
            }
            return;
        }
        // O painel do teclado nao tem nome: e a primeira grade dentro do InputSwitcher.
        let no_teclado = e.rastro.contains(&rel.pai);
        let grade = tipo == "Windows.UI.Xaml.Controls.Grid";
        if tipo.ends_with(".InputSwitcher") || (no_teclado && !grade) {
            e.rastro.push(el.id);
        }
        // A barra em si nao: so quem mora em painel, dica ou menu.
        if let Some(molde) = pecas::focavel(&tipo).filter(|_| !tipo.starts_with("Taskbar.") && !tipo.starts_with("SystemTray.")) {
            por_peca(s, e, el.id, rel.pai, molde);
            let Ok(volta) = ESTADO.lock() else { return };
            e = volta;
        }
        // Menu do botao direito: o fundo e a borda sem nome logo em volta da lista rolavel.
        if nome == "MenuFlyoutPresenterScrollViewer" && EXPLORER.load(Relaxed) {
            return por_alvo(s, e, rel.pai, 0, MENU);
        }
        // A sombra dele mora na peca de fora, e caia em cima do vidro.
        if tipo == "Windows.UI.Xaml.Controls.MenuFlyoutPresenter" && EXPLORER.load(Relaxed) {
            return por_peca(s, e, el.id, rel.pai, Molde::Nu);
        }
        if tipo.ends_with("MenuFlyoutItem") || tipo.ends_with(".MenuFlyoutSubItem") {
            if let Some(fundo) = e.linha(el.id) {
                por_peca(s, e, fundo, el.id, Molde::Item);
            }
            return;
        }
        let nesta = windows::Win32::System::Threading::GetCurrentThreadId();
        match nome.as_str() {
            "LayoutRoot" if grade && e.fundo_de_linha(el.id, rel.pai) => return por_peca(s, e, el.id, rel.pai, Molde::Item),
            "BackgroundBorder" if THREAD_LISTA.load(Relaxed) == nesta => return por_peca(s, e, el.id, rel.pai, Molde::Item),
            "JumpListGrid" => THREAD_LISTA.store(nesta, Relaxed),
            "JumpListRestyledAcrylic" => return por_alvo(s, e, el.id, rel.pai, LISTA),
            // As duas metades da lista tem fundo proprio por cima do geral.
            "JumpListAcrylic" | "SystemItemsAcrylic" => return por_peca(s, e, el.id, rel.pai, Molde::Nu),
            _ => {}
        }
        if INICIAR.load(Relaxed) {
            if let Some(molde) = pecas::do_iniciar(&mut e, rel.pai, el.id, &tipo, &nome) {
                return por_peca(s, e, el.id, rel.pai, molde);
            }
            if nome == "AcrylicBorder" {
                return por_alvo(s, e, el.id, rel.pai, INICIO);
            }
        }
        if !INICIAR.load(Relaxed) && !EXPLORER.load(Relaxed) && let Some(molde) = pecas::do_painel(&mut e, rel.pai, el.id, &tipo, &nome) {
            return por_peca(s, e, el.id, rel.pai, molde);
        }
        if let Some((id, pai, molde)) = pecas::reconhecer(&mut e, rel.pai, el.id, &tipo, &nome) {
            // Na dica do Explorer entra vidro por baixo; o resto so muda de roupa.
            if molde == Molde::Dica && EXPLORER.load(Relaxed) {
                por_alvo(s, e, id, pai, DICA);
            } else {
                por_peca(s, e, id, pai, molde);
            }
            return;
        }
        let miniatura = nome == "HoverFlyoutBackground";
        if !(NOMES.contains(&nome.as_str()) || (no_teclado && grade) || miniatura) {
            return;
        }
        log(|| format!("painel {tipo} #{nome}"));
        por_alvo(s, e, el.id, rel.pai, if miniatura { MINIATURA } else { PAINEL });
    }
}
unsafe fn por_peca(s: &Servicos, mut e: MutexGuard<Estado>, id: u64, pai: u64, molde: Molde) {
    unsafe {
        if let Some(x) = e.pecas.iter_mut().find(|x| x.id == id) {
            x.fora = false;
            x.pai = pai;
            let fila = x.fila.clone();
            drop(e);
            agendar(s, &fila);
            return;
        }
        let geracao = GERACAO.load(Relaxed);
        drop(e);
        let Some(fila) = s.dispatcher(id) else { return };
        let Ok(mut e) = ESTADO.lock() else { return };
        if GERACAO.load(Relaxed) != geracao || e.pecas.iter().any(|x| x.id == id) {
            return;
        }
        e.pecas.push(Peca::nova(id, pai, molde, fila.clone()));
        drop(e);
        agendar(s, &fila);
    }
}
unsafe fn por_alvo(s: &Servicos, mut e: MutexGuard<Estado>, id: u64, pai: u64, tipo: u32) {
    unsafe {
        let livre = |e: &Estado| (0..VAGAS).find(|v| e.alvos.iter().all(|a| a.vaga != *v));
        if let Some(i) = e.alvos.iter().position(|a| a.id == id) {
            if e.alvos[i].vaga != FORA { return }
            let Some(vaga) = livre(&e) else { return };
            e.alvos[i].vaga = vaga;
            let fila = e.alvos[i].fila.clone();
            drop(e);
            return agendar(s, &fila);
        }
        let geracao = GERACAO.load(Relaxed);
        drop(e);
        let Some(fila) = s.dispatcher(id) else { return };
        let Ok(mut e) = ESTADO.lock() else { return };
        if GERACAO.load(Relaxed) != geracao || e.alvos.iter().any(|a| a.id == id) { return }
        let Some(vaga) = livre(&e) else { return };
        e.alvos.push(Alvo { id, pai, tipo, vaga, fila: fila.clone(), pinceis: Pinceis::default() });
        drop(e);
        agendar(s, &fila);
    }
}

/// Devolve os fundos do Windows. `esquecer`: tambem larga os elementos, porque a conexao vai parar de avisar.
pub unsafe fn desligar(esquecer: bool) {
    let mut vista = 0;
    let v: Vec<_> = ESTADO.lock().map(|mut e| {
        vista = std::mem::take(&mut e.mapa);
        GERACAO.fetch_add(1, Relaxed);
        if esquecer {
            e.rastro.clear();
            e.espera.clear();
            e.donos.clear();
            e.ramos.clear();
            e.itens.clear();
            e.soltos.clear();
        }
        let todos = std::mem::take(&mut e.alvos);
        if !esquecer {
            // Continuam conhecidos, sem nada trocado, para quando ligar de novo.
            e.alvos = todos.iter().filter(|a| a.vaga != FORA).map(|a| Alvo { fila: a.fila.clone(), pinceis: Pinceis::default(), ..*a }).collect();
        }
        todos
    }).unwrap_or_default();
    if vista != 0 {
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: vista as _ });
        }
    }
    pecas::desligar(esquecer);
    log(|| format!("fim, {} paineis", v.len()));
    v.into_iter().for_each(devolver);
}
/// Veste de novo na thread do elemento. A troca que ja estava na fila termina antes.
fn devolver(a: Alvo) {
    let fila = a.fila.clone();
    pecas::rodar(&fila, a, |a| unsafe {
        if let Some(o) = &a.pinceis.dono {
            vestir(o, a.pinceis.clone());
        }
    });
}

/// Vagas dos menus das pastas, depois das nossas. Sob a trava: a memoria pode ser solta a qualquer hora.
pub const VAGAS_PASTAS: usize = 16;
const PASTA: u32 = 7;
pub unsafe fn anotar_pasta(i: usize, id: u64, w: f32, h: f32) {
    let Ok(e) = ESTADO.lock() else { return };
    if e.mapa == 0 || i >= VAGAS_PASTAS {
        return;
    }
    unsafe {
        let v = Vaga { id, thread: GetCurrentThreadId(), vez: VEZ.fetch_add(1, Relaxed), lugar: Ret { x: 0.0, y: 0.0, w, h }, tipo: PASTA, resto: 0 };
        std::ptr::write_volatile((e.mapa as *mut Vaga).add(VAGAS + i), v);
    }
}
/// Cor do vidro e tema, ou nada se o programa desligou os paineis.
pub fn tinta() -> Option<[f32; 5]> {
    let e = ESTADO.lock().ok()?;
    (e.mapa != 0).then(|| unsafe { std::ptr::read_volatile((e.mapa + COR) as *const [f32; 5]) })
}

/// No Explorer: o programa pediu posicoes novas, ou ligou ou desligou o vidro dos paineis.
pub unsafe fn no_explorer(s: &Servicos) {
    unsafe {
        let mut mapa = ESTADO.lock().map(|e| e.mapa).unwrap_or_default();
        if mapa == 0 {
            let Ok(h) = OpenFileMappingW(FILE_MAP_WRITE.0, false, w!("Local\\LiquidWindows.Paineis")) else { return };
            mapa = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0).Value as usize;
            let _ = CloseHandle(h);
            if mapa == 0 {
                return;
            }
            if let Ok(mut e) = ESTADO.lock() {
                e.mapa = mapa;
            }
        }
        if std::ptr::read_volatile((mapa + LIGADO) as *const u32) == 1 {
            todos(s);
            crate::pastas::olhar();
        } else {
            desligar(false);
            crate::pastas::devolver(false);
        }
    }
}

#[implement(IVisualTreeServiceCallback2, IVisualTreeServiceCallback)]
struct Vigia(Servicos);
impl IVisualTreeServiceCallback_Impl for Vigia_Impl {
    unsafe fn OnVisualTreeChange(&self, rel: Relacao, el: Elemento, mudanca: i32) -> HRESULT {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            if mudanca == 0 && !CHEGOU.swap(true, Relaxed) {
                recado(VAZIA, 0);
            }
            log(|| format!("{} {:x} pai={:x} {} #{} t={}", if mudanca == 0 { '+' } else { '-' }, el.id, rel.pai, texto(el.tipo), texto(el.nome), GetCurrentThreadId()));
            mudou(&self.0, &rel, &el, mudanca)
        }));
        S_OK
    }
}
impl IVisualTreeServiceCallback2_Impl for Vigia_Impl {
    unsafe fn OnElementStateChanged(&self, _: u64, _: i32, _: *const u16) -> HRESULT { S_OK }
}

/// Troca o recado para o programa, se ele ainda for `de`.
unsafe fn recado(de: u32, para: u32) {
    // Com a trava ate o fim: `desligar` desfaz o mapa.
    let Ok(e) = ESTADO.lock() else { return };
    if e.mapa != 0 {
        let _ = unsafe { AtomicU32::from_ptr((e.mapa + LIGADO) as *mut u32) }.compare_exchange(de, para, Relaxed, Relaxed);
    }
}

pub unsafe fn rodar(s: Servicos, e: Entrega) {
    let _turno = TURNO.lock();
    let exe = std::env::current_exe().unwrap_or_default();
    let nome = exe.file_name().unwrap_or_default().to_string_lossy();
    INICIAR.store(nome.eq_ignore_ascii_case("StartMenuExperienceHost.exe"), Relaxed);
    PESQUISA.store(nome.eq_ignore_ascii_case("SearchHost.exe"), Relaxed);
    let configuracoes = nome.eq_ignore_ascii_case("SystemSettings.exe");
    configuracoes::AQUI.store(configuracoes, Relaxed);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let vista = MapViewOfFile(e.mapa, FILE_MAP_WRITE, 0, 0, 0);
        if let Ok(mut x) = ESTADO.lock() {
            x.mapa = vista.Value as usize;
        }
        CHEGOU.store(false, Relaxed);
        recado(0, VAZIA);
        let vigia: IVisualTreeServiceCallback = Vigia(s.clone()).into();
        let r = s.arvore.AdviseVisualTreeChange(vigia.as_raw());
        log(|| format!("aplicar -> {r:?}"));
        // Ao voltar para uma versao que ja passou por aqui, o Windows lista tudo e nao acha nada. So uma conexao nova resolve: o programa pede.
        if SEM_OBJETO.swap(0, Relaxed) > 0 && ESTADO.lock().is_ok_and(|e| e.alvos.is_empty() && e.pecas.is_empty()) && !configuracoes::achou() {
            log(|| "conexao surda".to_owned());
            if !vista.Value.is_null() {
                std::ptr::write_volatile(vista.Value.byte_add(LIGADO) as *mut u32, SURDA);
            }
        }
        loop {
            let revendo = configuracoes && configuracoes::REVER.load(Relaxed) > 0;
            let r = WaitForMultipleObjects(&[e.fim, e.programa, e.olhar], false, if revendo { 250 } else { INFINITE });
            if r == WAIT_TIMEOUT {
                configuracoes::REVER.fetch_sub(1, Relaxed);
            } else if r.0 != 2 {
                break;
            }
            if configuracoes { configuracoes::olhar(&s) } else { todos(&s) }
        }
        let _ = s.arvore.UnadviseVisualTreeChange(vigia.as_raw());
        configuracoes::desligar(&s);
        desligar(true);
        for h in [e.fim, e.programa, e.olhar, e.mapa] {
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn linha_do_menu_vale_nas_duas_ordens() {
        let mut e = Estado::default();
        // Menu novo: a linha vem antes do fundo.
        assert_eq!(e.linha(1), None);
        assert!(e.fundo_de_linha(10, 1));
        // Menu que ja existia: o fundo vem antes.
        assert!(!e.fundo_de_linha(20, 2));
        assert!(!e.fundo_de_linha(20, 2));
        assert_eq!(e.linha(2), Some(20));
        assert_eq!(e.linha(2), None);
        assert!(e.soltos.is_empty());
    }

    #[test]
    fn busca_so_tira_as_bordas_do_painel() {
        let borda = "Windows.UI.Xaml.Controls.Border";
        for nome in ["AppBorder", "AccentAppBorder", "LayerBorder", "AccentLayerBorder", "dropshadow"] {
            assert!(fundo_busca(borda, nome));
            assert!(!fundo_busca("Windows.UI.Xaml.Controls.Button", nome));
        }
        for nome in ["TaskbarMargin", "TaskbarSearchBackground", "SearchBoxControl", "HCBorder", "BackgroundBorder", "WebViewGrid"] {
            assert!(!fundo_busca(borda, nome));
        }
    }

    #[test]
    fn pagina_escondida_fica_nua_e_da_folego_ao_vidro() {
        let ms = Duration::from_millis;
        let t = Instant::now();
        let mut p = Pagina::default();
        assert!(!p.nua(t));
        p.olhar(true, false, t);
        assert!(p.escondida && p.nua(t));
        // Horas depois ela aparece: conta a folga de novo.
        let t = t + ms(3_600_000);
        p.olhar(false, false, t);
        assert!(!p.escondida && p.nua(t));
        // O vidro nao veio: o fundo volta.
        for i in 1..=25 { p.olhar(false, false, t + ms(i * 10)) }
        assert!(!p.nua(t + ms(250)));
        p.olhar(false, true, t + ms(260));
        assert!(p.nua(t + ms(260)));
    }

    #[test]
    fn busca_espera_o_vidro_e_volta_ao_fechar() {
        use std::sync::atomic::{AtomicU64, Ordering::Release};
        let memoria = [const { AtomicU64::new(0) }; 512];
        let e = Estado { mapa: memoria.as_ptr() as usize, ..Default::default() };
        assert_eq!(size_of::<Vaga>(), 40);
        assert_eq!(VIDRO_BUSCA + size_of::<u64>(), COR);
        unsafe {
            assert_eq!(busca_pronta(&e), 0);
            memoria[VIDRO_BUSCA / 8].store(0x1234_5678_9abc, Release);
            assert_eq!(busca_pronta(&e), 0x1234_5678_9abc);
            memoria[VIDRO_BUSCA / 8].store(0, Release);
            assert_eq!(busca_pronta(&e), 0);
            assert_eq!(busca_pronta(&Estado::default()), 0);
        }
    }
}
