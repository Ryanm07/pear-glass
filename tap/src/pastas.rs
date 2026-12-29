//! Menus da area de trabalho e das pastas: o Explorer desenha esses com o WinUI 3, que tem a sua propria conexao de diagnostico.
//! O fundo deles e uma grade separada: some por opacidade, e o programa poe o vidro por baixo.
use crate::{CLSID_TAP, Elemento, IVisualTreeServiceCallback, IVisualTreeServiceCallback_Impl, IVisualTreeServiceCallback2, IVisualTreeServiceCallback2_Impl, Relacao, Servicos, explorador, log,
    painel::{self, Pegar, VAGAS_PASTAS, como, metodo, numero, objeto}, pecas::cores_menu, texto};
use std::{collections::HashMap, ffi::c_void, mem::ManuallyDrop, panic::{AssertUnwindSafe, catch_unwind}, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed}}};
use windows::Win32::{Foundation::*, System::{Com::*, LibraryLoader::*, ProcessStatus::K32EnumProcessModules, SystemInformation::GetTickCount64, Threading::*}, UI::{Accessibility::*, WindowsAndMessaging::*}};
use windows_core::*;

const UIELEMENT: GUID = GUID::from_values(3284144160, 12812, 23798, [157, 36, 211, 150, 187, 250, 77, 139]);
const CONTROLE: GUID = GUID::from_values(2239590026, 54362, 23657, [169, 156, 191, 106, 92, 84, 251, 56]);
const BORDA: GUID = GUID::from_values(480328519, 65372, 23228, [164, 17, 161, 119, 223, 148, 130, 169]);
const GRADE: GUID = GUID::from_values(664908824, 22259, 21086, [184, 131, 206, 254, 217, 5, 238, 211]);
const SOLIDO: GUID = GUID::from_values(3011927089, 14280, 21953, [138, 114, 212, 28, 103, 100, 46, 42]);
/// Menu que abre de dentro de outro: o fundo e uma propriedade dele.
const SUBMENU: GUID = GUID::from_values(1044033387, 3273, 23900, [134, 193, 5, 245, 63, 171, 103, 232]);
/// A janelinha que segura o submenu. Ela copia o fundo dele ao abrir: depois disso, tirar so do submenu nao muda mais nada na tela.
const JANELINHA: GUID = GUID::from_values(57895973, 56630, 21316, [154, 141, 63, 78, 142, 97, 108, 186]);
const FRAMEWORK: GUID = GUID::from_values(4261998909, 56426, 21653, [173, 68, 194, 216, 210, 24, 99, 176]);
const DEPENDENCIA: GUID = GUID::from_values(3888033511, 5646, 20727, [135, 137, 214, 52, 99, 249, 121, 250]);
const FILA: GUID = GUID::from_values(4142659834, 48668, 23542, [164, 103, 115, 218, 40, 115, 138, 232]);
const FILA2: GUID = GUID::from_values(217352017, 61868, 22968, [186, 82, 108, 231, 161, 68, 77, 111]);

#[interface("2E0871A9-4E29-5F14-B688-FB96D5F9D5F8")]
unsafe trait IPedido: IUnknown {
    unsafe fn Invoke(&self) -> HRESULT;
}
#[implement(IPedido)]
struct Pedido(Mutex<Option<Box<dyn FnOnce() + Send>>>);
impl IPedido_Impl for Pedido_Impl {
    unsafe fn Invoke(&self) -> HRESULT {
        if let Some(f) = self.0.lock().ok().and_then(|mut f| f.take()) {
            let _ = catch_unwind(AssertUnwindSafe(f));
        }
        S_OK
    }
}
/// A fila de recados da thread que desenha a janela.
#[derive(Clone)]
pub struct Fila(IUnknown);
unsafe impl Send for Fila {}
impl Fila {
    pub unsafe fn de(o: &IUnknown) -> Option<Self> {
        unsafe { como(&objeto(&como(o, &DEPENDENCIA)?, 14)?, &FILA).map(Self) }
    }
    /// `false`: a janela ja fechou.
    fn pedir(&self, f: impl FnOnce() + Send + 'static) -> bool {
        type Por = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut bool) -> HRESULT;
        let p: IPedido = Pedido(Mutex::new(Some(Box::new(f)))).into();
        let mut foi = false;
        unsafe { metodo::<Por>(&self.0, 7)(self.0.as_raw(), p.as_raw(), &mut foi).is_ok() && foi }
    }
    /// Esta e a propria thread que desenha a janela?
    fn aqui(&self) -> bool {
        type Aqui = unsafe extern "system" fn(*mut c_void, *mut bool) -> HRESULT;
        let mut aqui = false;
        unsafe {
            if let Some(f2) = como(&self.0, &FILA2) {
                let _ = metodo::<Aqui>(&f2, 6)(f2.as_raw(), &mut aqui);
            }
        }
        aqui
    }
    /// Na hora, se ja estiver na thread certa; senao, pela fila.
    pub fn logo(&self, f: impl FnOnce() + Send + 'static) {
        if self.aqui() { f() } else { self.pedir(f); }
    }
}

/// O Windows recicla os numeros dos elementos sem avisar que sairam: quem diz se a grade ainda existe e a referencia fraca.
struct Fraca(Weak<IUnknown>);
unsafe impl Send for Fraca {}
#[derive(Clone, Copy, PartialEq)]
enum Tipo { Grade, Submenu, Linha, Contorno }
/// Como o Windows deixou.
/// Objeto do XAML so pode ser solto na thread dele. Se ela ja acabou, fica preso: e pouco, e soltar de fora derrubaria o Explorer.
enum Original { Opacidade(f64), Material(ManuallyDrop<IUnknown>) }
impl Original {
    /// Na thread do elemento.
    fn soltar(self) {
        if let Self::Material(m) = self {
            drop(ManuallyDrop::into_inner(m));
        }
    }
}
/// O fio em volta do menu, e a sombra que o submenu joga em cima do outro. O vidro ja tem os dele, e os dois juntos apareciam dobrados.
#[derive(Default)]
struct Contorno { fio: Option<ManuallyDrop<IUnknown>>, sombra: Option<ManuallyDrop<IUnknown>> }
impl Contorno {
    /// Na thread do elemento.
    fn soltar(self) {
        self.fio.into_iter().chain(self.sombra).for_each(|x| drop(ManuallyDrop::into_inner(x)));
    }
    /// Na thread do elemento. So onde o Windows ainda nao pos outro.
    unsafe fn devolver(self, o: &IUnknown) {
        unsafe {
            for (v, iid, ler) in [(&self.fio, &CONTROLE, FIO), (&self.sombra, &UIELEMENT, SOMBRA)] {
                if let (Some(v), Some(x)) = (v, como(o, iid)) && objeto(&x, ler).is_none() { por(&x, ler + 1, Some(v)) }
            }
        }
        self.soltar();
    }
}
/// Onde ler cada um; escrever e o seguinte.
const FIO: usize = 46;
const SOMBRA: usize = 111;
struct Fundo { contorno: Contorno, n: u32, id: u64, tipo: Tipo, grade: Fraca, fila: Fila, vaga: Option<usize>, original: Option<Original>, tam: (f32, f32) }
unsafe impl Send for Fundo {}
/// Pincel do item sob o mouse, que o Windows divide entre varios itens da mesma thread.
struct Tinta { pincel: ManuallyDrop<IUnknown>, fila: Fila, original: u32, nossa: u32 }
unsafe impl Send for Tinta {}
impl Fundo {
    fn chave(&self) -> usize { self.fila.0.as_raw() as usize }
}
struct Tudo { fundos: Vec<Fundo>, tintas: Vec<Tinta>, pedidas: Vec<usize>, ligado: bool, vez: u32 }
static TUDO: Mutex<Tudo> = Mutex::new(Tudo { fundos: Vec::new(), tintas: Vec::new(), pedidas: Vec::new(), ligado: false, vez: 0 });

/// Na thread do fundo: garante que ele esta escondido e anota o tamanho.
unsafe fn conferir(n: u32) {
    unsafe {
        let Ok(mut t) = TUDO.lock() else { return };
        let Some(cor) = painel::tinta().filter(|_| t.ligado) else { return };
        let Some((o, tipo, fila, tem)) = t.fundos.iter().find(|x| x.n == n).map(|x| (x.grade.0.upgrade(), x.tipo, x.fila.clone(), x.vaga.is_some())) else { return };
        // Sem vaga nao ha vidro: fica o fundo do Windows.
        let cabe = tem || (0..VAGAS_PASTAS).any(|v| t.fundos.iter().all(|x| x.vaga != Some(v)));
        let Some(o) = o else {
            let velhos = esquecer(&mut t, |x| x.n == n);
            drop(t);
            for x in velhos {
                x.contorno.soltar();
                x.original.into_iter().for_each(Original::soltar);
            }
            return;
        };
        drop(t);
        if tipo == Tipo::Linha {
            return destacar(&o, &fila, cor);
        }
        if tipo == Tipo::Contorno {
            // So quando o menu dele tem vidro.
            let k = fila.0.as_raw() as usize;
            if TUDO.lock().is_ok_and(|t| t.fundos.iter().any(|x| x.vaga.is_some() && x.chave() == k)) { descontornar(&o, n) }
            return;
        }
        if !cabe { return }
        let Some(f) = como(&o, &FRAMEWORK) else { return };
        // Anota antes de mexer: sem ter como devolver, nao esconde.
        let anotar = |v: Original| TUDO.lock().ok().and_then(|mut t| t.fundos.iter_mut().find(|x| x.n == n).map(|x| x.original.replace(v))).map(|velho| velho.into_iter().for_each(Original::soltar)).is_some();
        if tipo == Tipo::Submenu {
            let Some(x) = como(&o, &SUBMENU) else { return };
            let segura = janelinha(&f);
            let dela = segura.as_ref().and_then(|j| objeto(j, 6));
            let dele = objeto(&x, 6);
            if let Some(m) = dele.clone().or(dela.clone())
                && anotar(Original::Material(ManuallyDrop::new(m)))
            {
                if dele.is_some() { material(&x, None) }
                if let (Some(j), Some(_)) = (&segura, &dela) { material(j, None) }
                log(|| format!("pastas: fundo {n} submenu={} janelinha={}", dele.is_some(), dela.is_some()));
            }
            descontornar(&o, n);
        } else if let Some(u) = como(&o, &UIELEMENT) {
            let atual = numero(&u, 9);
            if atual != 0.0 && anotar(Original::Opacidade(atual)) {
                opacidade(&u, 0.0);
            }
        }
        let (w, h) = (numero(&f, 13) as f32, numero(&f, 14) as f32);
        let Ok(mut t) = TUDO.lock() else { return };
        let livre = (0..VAGAS_PASTAS).find(|v| t.fundos.iter().all(|x| x.vaga != Some(*v)));
        let Some(x) = t.fundos.iter_mut().find(|x| x.n == n) else { return };
        let nova = x.tam != (w, h) || x.vaga.is_none();
        x.tam = (w, h);
        // Mesmo sem tamanho ainda: e a vaga que faz o programa pedir a medida.
        x.vaga = x.vaga.or(livre);
        let (vaga, id) = (x.vaga, x.id);
        drop(t);
        if nova {
            let fundo = como(&o, &CONTROLE).and_then(|c| objeto(&c, 40)).and_then(|b| como(&b, &SOLIDO)).map(|b| cor_de(&b));
            log(|| format!("pastas: fundo {n} submenu={} {w}x{h} vaga={vaga:?} pincel={fundo:x?}", tipo == Tipo::Submenu));
        }
        if let Some(v) = vaga {
            painel::anotar_pasta(v, id, w, h);
        }
    }
}
/// Na thread do elemento. Anota antes de mexer: sem ter como devolver, nao tira.
unsafe fn descontornar(o: &IUnknown, n: u32) {
    unsafe {
        for (iid, ler) in [(&CONTROLE, FIO), (&UIELEMENT, SOMBRA)] {
            let Some(x) = como(o, iid) else { continue };
            let Some(atual) = objeto(&x, ler) else { continue };
            let Ok(mut t) = TUDO.lock() else { return };
            let Some(f) = t.fundos.iter_mut().find(|x| x.n == n) else { return };
            let velho = if ler == FIO { &mut f.contorno.fio } else { &mut f.contorno.sombra }.replace(ManuallyDrop::new(atual));
            drop(t);
            velho.into_iter().for_each(|x| drop(ManuallyDrop::into_inner(x)));
            por(&x, ler + 1, None);
            log(|| format!("pastas: contorno {n} parte {ler}"));
        }
    }
}
unsafe fn cor_de(pincel: &IUnknown) -> u32 {
    let mut c = 0u32;
    let _ = unsafe { metodo::<Pegar<u32>>(pincel, 6)(pincel.as_raw(), &mut c) };
    c
}
unsafe fn pintar(pincel: &IUnknown, cor: u32) {
    type Por = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
    let _ = unsafe { metodo::<Por>(pincel, 7)(pincel.as_raw(), cor) };
}
unsafe fn janelinha(submenu: &IUnknown) -> Option<IUnknown> {
    unsafe { objeto(submenu, 54).and_then(|p| como(&p, &JANELINHA)) }
}
unsafe fn por(x: &IUnknown, i: usize, m: Option<&IUnknown>) {
    type Por = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
    let _ = unsafe { metodo::<Por>(x, i)(x.as_raw(), m.map_or(std::ptr::null_mut(), |m| m.as_raw())) };
}
unsafe fn material(x: &IUnknown, m: Option<&IUnknown>) {
    unsafe { por(x, 7, m) }
}
/// O item sob o mouse fica mais forte: em cima do vidro, o do Windows quase nao aparece.
unsafe fn destacar(o: &IUnknown, fila: &Fila, [r, g, b, forca, tema]: [f32; 5]) {
    unsafe {
        let Some(pincel) = como(o, &BORDA).map(|x| (x, 10)).or_else(|| como(o, &GRADE).map(|x| (x, 7))).and_then(|(x, i)| objeto(&x, i)).and_then(|p| como(&p, &SOLIDO)) else { return };
        let atual = cor_de(&pincel);
        let Ok(mut t) = TUDO.lock() else { return };
        // Desligou nesse meio tempo: as tintas ja foram devolvidas.
        if !t.ligado || painel::tinta().is_none() { return }
        let i = t.tintas.iter().position(|x| x.pincel.as_raw() == pincel.as_raw());
        let original = i.map(|i| &t.tintas[i]).filter(|x| x.nossa == atual).map_or(atual, |x| x.original);
        // So os brancos (ou pretos) quase invisiveis: cor cheia e outra coisa.
        if original.to_le_bytes()[0] > 40 { return }
        let Some((nossa, _)) = cores_menu(original, [r, g, b, forca], tema > 0.5) else { return };
        if nossa == atual { return }
        match i {
            Some(i) => (t.tintas[i].original, t.tintas[i].nossa) = (original, nossa),
            None if t.tintas.len() < 64 => t.tintas.push(Tinta { pincel: ManuallyDrop::new(pincel.clone()), fila: fila.clone(), original, nossa }),
            None => return,
        }
        drop(t);
        log(|| format!("pastas: destaque {original:08x} -> {nossa:08x}"));
        pintar(&pincel, nossa);
    }
}
unsafe fn opacidade(u: &IUnknown, v: f64) {
    type Por = unsafe extern "system" fn(*mut c_void, f64) -> HRESULT;
    let _ = unsafe { metodo::<Por>(u, 10)(u.as_raw(), v) };
}

/// O programa pediu medidas novas.
pub fn olhar() {
    let Ok(mut t) = TUDO.lock() else { return };
    if !t.ligado { return }
    let mut filas: Vec<Fila> = Vec::new();
    for x in &t.fundos {
        if !t.pedidas.contains(&x.chave()) && !filas.iter().any(|f| f.0.as_raw() as usize == x.chave()) {
            filas.push(x.fila.clone());
        }
    }
    t.pedidas.extend(filas.iter().map(|f| f.0.as_raw() as usize));
    drop(t);
    for f in filas {
        let k = f.0.as_raw() as usize;
        let foi = f.pedir(move || {
            let v: Vec<u32> = TUDO.lock().map(|mut t| {
                t.pedidas.retain(|x| *x != k);
                t.fundos.iter().filter(|x| x.chave() == k).map(|x| x.n).collect()
            }).unwrap_or_default();
            for n in v {
                unsafe { conferir(n) };
            }
        });
        if !foi {
            let velhos = TUDO.lock().map(|mut t| {
                t.pedidas.retain(|x| *x != k);
                t.tintas.retain(|x| x.fila.0.as_raw() as usize != k);
                esquecer(&mut t, |x| x.chave() == k)
            });
            drop(velhos);
        }
    }
}
/// Tira da lista e limpa as vagas. Quem recebe solta fora da trava.
fn esquecer(t: &mut Tudo, quem: impl Fn(&Fundo) -> bool) -> Vec<Fundo> {
    let (saem, ficam): (Vec<_>, Vec<_>) = std::mem::take(&mut t.fundos).into_iter().partition(quem);
    t.fundos = ficam;
    for v in saem.iter().filter_map(|x| x.vaga) {
        unsafe { painel::anotar_pasta(v, 0, 0.0, 0.0) };
    }
    saem
}
/// Mostra de novo os fundos do Windows. `largar`: a conexao vai parar de avisar.
pub fn devolver(largar: bool) {
    let Ok(mut t) = TUDO.lock() else { return };
    let v: Vec<(Fila, u32)> = t.fundos.iter_mut().map(|x| { x.vaga = None; (x.fila.clone(), x.n) }).collect();
    if largar {
        t.ligado = false;
    }
    let tintas = std::mem::take(&mut t.tintas);
    drop(t);
    for x in tintas {
        x.fila.clone().pedir(move || unsafe {
            // A estrutura inteira muda de thread, nao so o pincel.
            let x = x;
            if cor_de(&x.pincel) == x.nossa {
                pintar(&x.pincel, x.original);
            }
            drop(ManuallyDrop::into_inner(x.pincel));
        });
    }
    for (fila, n) in v {
        let foi = fila.pedir(move || unsafe {
            let Ok(mut t) = TUDO.lock() else { return };
            let Some(x) = t.fundos.iter_mut().find(|x| x.n == n) else { return };
            let (o, original, contorno) = (x.grade.0.upgrade(), x.original.take(), std::mem::take(&mut x.contorno));
            let velhos = if largar { esquecer(&mut t, |x| x.n == n) } else { Vec::new() };
            drop(t);
            drop(velhos);
            match &o {
                Some(o) => contorno.devolver(o),
                None => contorno.soltar(),
            }
            match (o, original) {
                (Some(o), Some(Original::Opacidade(v))) => if let Some(u) = como(&o, &UIELEMENT) { opacidade(&u, v) },
                (Some(o), Some(Original::Material(m))) => {
                    if let Some(x) = como(&o, &SUBMENU) && objeto(&x, 6).is_none() { material(&x, Some(&m)) }
                    if let Some(j) = como(&o, &FRAMEWORK).and_then(|f| janelinha(&f)) && objeto(&j, 6).is_none() { material(&j, Some(&m)) }
                    Original::Material(m).soltar();
                }
                (None, Some(x)) => x.soltar(),
                _ => {}
            }
        });
        if !foi {
            drop(TUDO.lock().map(|mut t| esquecer(&mut t, |x| x.n == n)));
        }
    }
}

/// O que interessa de cada peca que a espiada mostrou.
#[derive(Clone, Copy, PartialEq)]
enum Peca { Fundo, Submenu, Contorno, Linha, Raiz, Faixa, FaixaPeloNome, Outra }
impl Peca {
    fn de(tipo: &str, nome: &str) -> Self {
        let faixa = matches!(tipo, "Microsoft.UI.Xaml.Controls.Grid" | "Microsoft.UI.Xaml.Controls.CommandBar");
        match (nome, tipo) {
            ("OverflowPopupSystemBackdropRoot" | "PrimaryItemsSystemBackdropRoot", _) => Self::Fundo,
            (_, "Microsoft.UI.Xaml.Controls.MenuFlyoutPresenter") => Self::Submenu,
            (_, "Microsoft.UI.Xaml.Controls.CommandBarOverflowPresenter" | "Microsoft.UI.Xaml.Controls.Primitives.CommandBarFlyoutCommandBar") => Self::Contorno,
            // A sombra do menu mora na peca de fora.
            ("OuterOverflowContentRootV2" | "OuterOverflowContentRoot", _) => Self::Contorno,
            ("AppBarButtonInnerBorder" | "LayoutRoot", _) => Self::Linha,
            (_, t) if explorador::raiz(t) => Self::Raiz,
            (n, _) if faixa && explorador::faixa_pelo_nome(n) => Self::FaixaPeloNome,
            _ if faixa => Self::Faixa,
            _ => Self::Outra,
        }
    }
}
/// Numero da peca -> (numero de quem a contem, o que ela e). A ordem em que o Windows conta nao e de fora para dentro.
type Nos = HashMap<u64, (u64, Peca)>;
/// A peca mais de fora.
fn topo(nos: &Nos, mut id: u64) -> u64 {
    for _ in 0..256 {
        match nos.get(&id) {
            Some(&(pai, _)) if pai != 0 => id = pai,
            _ => break,
        }
    }
    id
}
/// Faixa vale se, subindo so por faixas, chega numa das raizes.
fn na_raiz(nos: &Nos, id: u64) -> bool {
    let mut pai = nos.get(&id).map_or(0, |x| x.0);
    for _ in 0..64 {
        match nos.get(&pai) {
            Some((_, Peca::Raiz)) => return true,
            Some(&(p, Peca::Faixa | Peca::FaixaPeloNome | Peca::Linha)) => pai = p,
            _ => return false,
        }
    }
    false
}
unsafe fn achou(s: &Servicos, id: u64, tipo: Tipo) {
    unsafe {
        let Ok(o) = s.objeto::<IUnknown>(id) else { return };
        let (Some(fila), Ok(fraca)) = (Fila::de(&o), o.downgrade()) else { return log(|| "pastas: sem fila ou referencia".to_owned()) };
        let Ok(mut t) = TUDO.lock() else { return };
        t.vez += 1;
        let n = t.vez;
        t.fundos.push(Fundo { contorno: Contorno::default(), n, id, tipo, grade: Fraca(fraca), fila: fila.clone(), vaga: None, original: None, tam: (0.0, 0.0) });
        drop(t);
        fila.logo(move || conferir(repetida(n).unwrap_or(n)));
    }
}
/// Na thread do fundo. Cada espiada conta tudo de novo: se este ja estava anotado, fica so o antigo.
unsafe fn repetida(n: u32) -> Option<u32> {
    let Ok(mut t) = TUDO.lock() else { return None };
    let eu = t.fundos.iter().find(|x| x.n == n)?;
    let (id, chave, o) = (eu.id, eu.chave(), eu.grade.0.upgrade()?);
    let velho = t.fundos.iter().find(|x| x.n != n && x.id == id && x.chave() == chave && x.grade.0.upgrade().is_some_and(|v| v == o))?.n;
    let sai = esquecer(&mut t, |x| x.n == n);
    drop(t);
    drop(sai);
    Some(velho)
}
/// Olha tudo o que existe agora e solta a ligacao.
unsafe fn espiar(s: Servicos) {
    unsafe {
        let nos = Arc::new(Mutex::new(Nos::new()));
        let vigia: IVisualTreeServiceCallback = Espia(nos.clone()).into();
        let r = s.arvore.AdviseVisualTreeChange(vigia.as_raw());
        let u = s.arvore.UnadviseVisualTreeChange(vigia.as_raw());
        drop(vigia);
        let nos = nos.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default();
        let menus: Vec<u64> = nos.iter().filter(|(_, x)| matches!(x.1, Peca::Fundo | Peca::Submenu)).map(|(id, _)| *id).collect();
        let topos: Vec<u64> = menus.iter().map(|id| topo(&nos, *id)).collect();
        for id in &menus {
            achou(&s, *id, if nos[id].1 == Peca::Submenu { Tipo::Submenu } else { Tipo::Grade });
        }
        // Os botoes das pastas usam as mesmas pecas: so valem as linhas que estao na janela de um menu.
        for (id, x) in nos.iter().filter(|(id, x)| matches!(x.1, Peca::Linha | Peca::Contorno) && !topos.is_empty() && topos.contains(&topo(&nos, **id))) {
            achou(&s, *id, if x.1 == Peca::Linha { Tipo::Linha } else { Tipo::Contorno });
        }
        let mut faixas = 0;
        if explorador::ligado() {
            for (id, _) in nos.iter().filter(|(id, x)| x.1 == Peca::FaixaPeloNome || matches!(x.1, Peca::Faixa | Peca::Linha) && na_raiz(&nos, **id)) {
                faixas += 1;
                explorador::achou(&s, *id);
            }
        }
        log(|| format!("pastas: espiada {r:?} {u:?}, {} pecas, {} menus, {faixas} faixas", nos.len(), menus.len()));
        if SOBRAS.swap(false, Relaxed) {
            log(|| "pastas: ha sobras de versao antiga, esta ligacao fica".to_owned());
            std::mem::forget(s);
        }
    }
}

/// As versoes que nao largavam a ligacao deixam para tras tudo o que fechou enquanto elas rodavam. Quem solta a ultima ligacao
/// destroi essas sobras na propria thread, e o Explorer cai. Com uma presa para sempre, a nossa nunca e a ultima.
static SOBRAS: AtomicBool = AtomicBool::new(false);
/// So existe nas versoes que largam a ligacao.
#[unsafe(no_mangle)]
extern "system" fn PearGlassLarga() {}
unsafe fn ha_versao_antiga() -> bool {
    unsafe {
        let mut v = vec![HMODULE::default(); 2048];
        let mut n = 0;
        if !K32EnumProcessModules(GetCurrentProcess(), v.as_mut_ptr(), size_of_val(&v[..]) as u32, &mut n).as_bool() { return true }
        // Na duvida, ha.
        if n as usize > size_of_val(&v[..]) { return true }
        v[..n as usize / size_of::<HMODULE>()].iter().any(|m| {
            let mut c = [0u16; 1024];
            let k = GetModuleFileNameW(Some(*m), &mut c) as usize;
            e_nossa(&String::from_utf16_lossy(&c[..k])) && GetProcAddress(*m, s!("PearGlassLarga")).is_none()
        })
    }
}
fn e_nossa(caminho: &str) -> bool {
    let nome = caminho.rsplit(['\\', '/']).next().unwrap_or_default().to_ascii_lowercase();
    nome.starts_with("tap-") && nome.ends_with(".dll")
}

/// O que vai no lugar da versao quando a conexao e a do WinUI 3.
pub const MARCA: &str = "pastas";
type Iniciar = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, GUID, PCWSTR) -> HRESULT;
static CONEXAO: Mutex<Option<Servicos>> = Mutex::new(None);

pub fn chegou(s: Servicos) {
    if let Ok(mut c) = CONEXAO.lock() {
        *c = Some(s);
    }
    acordar();
}

unsafe fn este_arquivo() -> Option<HSTRING> {
    unsafe {
        let mut m = HMODULE::default();
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(este_arquivo as *const () as *const u16), &mut m).ok()?;
        let mut v = [0u16; 1024];
        let n = GetModuleFileNameW(Some(m), &mut v) as usize;
        (n > 0 && n < v.len()).then(|| HSTRING::from_wide(&v[..n]))
    }
}
/// So com o que o Explorer ja carregou. `None`: ainda nao apareceu nada em WinUI 3.
unsafe fn conectar() -> Option<HRESULT> {
    unsafe {
        let m = GetModuleHandleW(w!("Microsoft.Internal.FrameworkUdk.dll")).ok()?;
        let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, Iniciar>(GetProcAddress(m, s!("InitializeXamlDiagnosticsEx"))?);
        let dll = este_arquivo()?;
        let mut r = E_FAIL;
        for n in 1..=64 {
            let ponto = HSTRING::from(format!("WinUIVisualDiagConnection{n}"));
            r = f(PCWSTR(ponto.as_ptr()), GetCurrentProcessId(), w!(""), PCWSTR(dll.as_ptr()), CLSID_TAP, w!("pastas"));
            if r != ERROR_NOT_FOUND.to_hresult() {
                log(|| format!("pastas: conexao {n} -> {r:?}"));
                break;
            }
        }
        Some(r)
    }
}

#[implement(IVisualTreeServiceCallback2, IVisualTreeServiceCallback)]
struct Espia(Arc<Mutex<Nos>>);
impl IVisualTreeServiceCallback_Impl for Espia_Impl {
    unsafe fn OnVisualTreeChange(&self, rel: Relacao, el: Elemento, mudanca: i32) -> HRESULT {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            if mudanca == 0 && let Ok(mut n) = self.0.lock() {
                n.insert(el.id, (rel.pai, Peca::de(&texto(el.tipo), &texto(el.nome))));
            }
        }));
        S_OK
    }
}
impl IVisualTreeServiceCallback2_Impl for Espia_Impl {
    unsafe fn OnElementStateChanged(&self, _: u64, _: i32, _: *const u16) -> HRESULT { S_OK }
}

/// Com a ligacao de diagnostico aberta, o Windows nao solta mais o que nasce nem o que fecha: cada pasta deixava 20 MB para tras,
/// e cada aba 15. Por isso ela so dura o tempo de uma espiada, depois que o menu ou a pasta ja nasceu.
static ESPIADAS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static OUVINTE: AtomicU32 = AtomicU32::new(0);
/// Quando espiar as pastas (0 = nao precisa), e ate quando esperar elas terminarem de nascer.
static PASTA: AtomicU64 = AtomicU64::new(0);
static QUIETO: AtomicU64 = AtomicU64::new(0);
/// O mesmo, para a parte que o primeiro menu de uma aba pronta cria. Quando a janela do menu aparece, ela ja nasceu.
static QUIETO_MENU: AtomicU64 = AtomicU64::new(0);
fn quieto_ate() -> u64 { QUIETO.load(Relaxed).max(QUIETO_MENU.load(Relaxed)) }
/// Medido: com 300 ainda sobram 3 MB por janela; com 600, nada.
const CALMA: u64 = 600;
/// Numa aba aberta ha mais que isto, uma peca nova e so um menu ou um painel, e basta esperar um pouco.
const MADURA: u64 = 1500;
const CALMA_CURTA: u64 = 200;
thread_local! {
    /// As janelas e abas que nasceram, e quando. So a thread que espia usa.
    static NASCIDAS: std::cell::RefCell<Vec<(isize, u64)>> = const { std::cell::RefCell::new(Vec::new()) };
}
fn anotar_nascida(h: HWND) {
    let agora = unsafe { GetTickCount64() };
    NASCIDAS.with_borrow_mut(|v| {
        v.retain(|x| x.0 != h.0 as isize && unsafe { IsWindow(Some(HWND(x.0 as *mut c_void))) }.as_bool());
        v.push((h.0 as isize, agora));
    });
}
/// Esta peca nasceu dentro de uma aba pronta? Sem saber quando a aba nasceu, vale que nao.
fn em_aba_madura(h: HWND) -> bool {
    let mut p = h;
    for _ in 0..4 {
        p = unsafe { GetAncestor(p, GA_PARENT) };
        if p.is_invalid() { return false }
        if nome_da_classe(p) == "ShellTabWindowClass" {
            let agora = unsafe { GetTickCount64() };
            return NASCIDAS.with_borrow(|v| v.iter().any(|x| x.0 == p.0 as isize && agora - x.1 >= MADURA));
        }
    }
    false
}
fn nome_da_classe(h: HWND) -> String {
    let mut c = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut c) } as usize;
    String::from_utf16_lossy(&c[..n])
}

/// Uma parte de alguma pasta esta nascendo. Espiar agora prenderia o que nasce.
pub fn calma() {
    QUIETO.store(unsafe { GetTickCount64() } + CALMA, Relaxed);
}
pub fn marcar_pasta() {
    PASTA.store(unsafe { GetTickCount64() }, Relaxed);
    acordar();
}

fn acordar() {
    let t = OUVINTE.load(Relaxed);
    if t != 0 {
        let _ = unsafe { PostThreadMessageW(t, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}
/// Marca espiadas para daqui a tantos milesimos.
pub fn marcar(daqui: &[u64]) {
    let agora = unsafe { GetTickCount64() };
    if let Ok(mut v) = ESPIADAS.lock() {
        for d in daqui {
            // Uma pouco depois ja serve para as duas. A de agora nao espera por outra: seria o menu original parado na tela.
            let folga = if *d == 0 { 5 } else { 40 };
            if !v.iter().any(|q| (agora + d..agora + d + folga).contains(q)) {
                v.push(agora + d);
            }
        }
    }
    acordar();
}
/// Na thread que espia.
unsafe extern "system" fn janela_nova(_: HWINEVENTHOOK, e: u32, h: HWND, objeto: i32, _: i32, _: u32, _: u32) {
    if objeto != OBJID_WINDOW.0 || e == EVENT_OBJECT_DESTROY { return }
    match nome_da_classe(h).as_str() {
        "Microsoft.UI.Content.PopupWindowSiteBridge" if e == EVENT_OBJECT_SHOW && painel::tinta().is_some() => {
            QUIETO_MENU.store(0, Relaxed);
            marcar(&[0, 80]);
        }
        // Veste antes de a janela aparecer.
        "Microsoft.UI.Content.DesktopChildSiteBridge" if e == EVENT_OBJECT_CREATE => {
            if em_aba_madura(h) {
                QUIETO_MENU.store(unsafe { GetTickCount64() } + CALMA_CURTA, Relaxed);
            } else {
                calma();
            }
            explorador::nasceu(unsafe { GetAncestor(h, GA_ROOT) });
        }
        "CabinetWClass" if e == EVENT_OBJECT_SHOW => {
            calma();
            explorador::nasceu(h);
        }
        "ShellTabWindowClass" | "CabinetWClass" if e == EVENT_OBJECT_CREATE => {
            anotar_nascida(h);
            calma();
        }
        "SHELLDLL_DefView" if e == EVENT_OBJECT_CREATE => calma(),
        _ => {}
    }
}

/// Uma thread por ligada do programa; termina junto com ele.
pub fn vigiar() {
    let _ = std::thread::Builder::new().name("PearGlassPastas".into()).spawn(|| {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(vivo) = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\LiquidWindows.Vivo")) else { return };
            OUVINTE.store(GetCurrentThreadId(), Relaxed);
            if let Ok(mut t) = TUDO.lock() {
                t.ligado = true;
            }
            let gancho = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, None, Some(janela_nova), GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
            SOBRAS.store(ha_versao_antiga(), Relaxed);
            // Pode haver menu ou pasta aberta desde antes, ou nascendo agora.
            calma();
            for j in explorador::abertas() {
                let mut aba = None;
                while let Ok(a) = FindWindowExW(Some(j), aba, w!("ShellTabWindowClass"), None) {
                    anotar_nascida(a);
                    aba = Some(a);
                }
            }
            marcar(&[0]);
            marcar_pasta();
            let mut falhas = 0;
            loop {
                let agora = GetTickCount64();
                let da_pasta = || Some(PASTA.load(Relaxed)).filter(|q| *q != 0);
                // Nem a do menu passa na frente: percorrer uma pasta que ainda esta nascendo pode derrubar o Explorer.
                let proxima = ESPIADAS.lock().ok().and_then(|v| v.iter().min().copied()).into_iter().chain(da_pasta()).min().map(|q| q.max(quieto_ate()));
                let espera = proxima.map_or(INFINITE, |q| q.saturating_sub(agora) as u32);
                let r = MsgWaitForMultipleObjects(Some(&[vivo]), false, espera, QS_ALLINPUT);
                if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED_0 || r == WAIT_FAILED {
                    break;
                }
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                let agora = GetTickCount64();
                let quieto = quieto_ate() <= agora;
                let venceu = quieto && ESPIADAS.lock().is_ok_and(|mut v| {
                    let antes = v.len();
                    v.retain(|q| *q > agora);
                    v.len() < antes
                });
                if venceu || quieto && da_pasta().is_some_and(|q| q <= agora) {
                    PASTA.store(0, Relaxed);
                    // Logo que o Windows liga, a biblioteca aparece antes de aceitar conexao: insiste, com calma.
                    match conectar() {
                        Some(r) if r.is_ok() => falhas = 0,
                        Some(_) if falhas < 40 => {
                            falhas += 1;
                            marcar(&[if falhas < 10 { 100 } else { 3000 }]);
                        }
                        _ => {}
                    }
                }
                let chegou = CONEXAO.lock().ok().and_then(|mut c| c.take());
                if let Some(s) = chegou {
                    espiar(s);
                }
            }
            OUVINTE.store(0, Relaxed);
            let _ = UnhookWinEvent(gancho);
            let _ = ReleaseMutex(vivo);
            let _ = CloseHandle(vivo);
            devolver(true);
            log(|| "pastas: fim".to_owned());
        }));
    });
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn reconhece_as_nossas_versoes() {
        assert!(e_nossa(r"C:\Users\x\.liquid-windows\tap-8b4a84e8401162a9.dll"));
        assert!(e_nossa("TAP-1.DLL"));
        assert!(!e_nossa(r"C:\Windows\System32\tapi32.dll"));
        assert!(!e_nossa(r"C:\tap-x\outra.dll"));
    }
    #[test]
    fn separa_menu_de_botao_da_pasta_e_sobe_so_por_faixas() {
        let nos: Nos = [
            (1, (0, Peca::Outra)), (2, (1, Peca::Raiz)), (3, (2, Peca::Faixa)), (4, (3, Peca::Faixa)), (5, (1, Peca::Faixa)), (6, (4, Peca::Outra)), (7, (6, Peca::Faixa)), (8, (6, Peca::Linha)),
            (20, (0, Peca::Outra)), (21, (20, Peca::Fundo)), (22, (20, Peca::Linha)),
        ].into();
        assert_eq!([3, 4, 5, 7].map(|i| na_raiz(&nos, i)), [true, true, false, false]);
        assert_eq!((topo(&nos, 8), topo(&nos, 22), topo(&nos, 21)), (1, 20, 20));
        assert!(Peca::de("Microsoft.UI.Xaml.Controls.Grid", "PART_Root") == Peca::FaixaPeloNome);
        assert!(Peca::de("FileExplorerExtensions.CommandBarControl", "") == Peca::Raiz);
        assert!(Peca::de("Microsoft.UI.Xaml.Controls.TextBlock", "PART_Root") == Peca::Outra);
        assert!(Peca::de("Microsoft.UI.Xaml.Controls.Grid", "OuterOverflowContentRootV2") == Peca::Contorno);
    }
}
