//! Dock propria, opcional e desligada de fabrica.
//! `Doca` guarda os apps e as molas; `Palco` e a parte que depende da placa de video e pode ser refeita a qualquer hora.
pub mod apps;
pub mod cardapio;
pub mod curva;
pub mod entrada;
mod estado;
pub mod fixos;
pub mod genio;
pub mod lado;
mod piso;
pub mod sozinha;
pub mod teclado;
pub mod tipos;

use crate::{
    ajustes::Ajustes,
    atras::Atras,
    gpu::{Constantes, Desenho, Gpu, Peca, Prateleira, Superficie, Textura, Tipo},
    janela::{self, Texto},
    linguas::fala,
    toque::Toque,
    volume::Mola,
};
use apps::Apps;
use cardapio::{Cardapio, Opcao};
use curva::{Fileira, Medidas};
use entrada::{Entrada, Gesto};
use estado::Estado;
use lado::Lado;
use piso::Piso;
use sozinha::Sozinha;
use std::{collections::HashMap, time::{Duration, Instant}};
use tipos::{App, Novidade, Pedido};
use windows::{
    Win32::{Foundation::*, Graphics::Gdi::*, UI::{Input::KeyboardAndMouse::ReleaseCapture, WindowsAndMessaging::*}},
    core::*,
};

// Medidas em pontos (pixels em 100%).
/// Icones que cabem na primeira prateleira. Cada lugar custa memoria na placa e outro tanto na RAM, mesmo vazio.
const PRATELEIRA: u32 = 16;
const ICONE: f32 = 50.0;
/// Ate onde o controle de tamanho vai, em vezes o tamanho normal.
pub const MENOR: f32 = 0.7;
pub const MAIOR: f32 = 1.3;
const VAO: f32 = 9.0;
const ZOOM: f32 = 1.6;
const ALCANCE: f32 = 150.0;
/// Do icone ate a beira do vidro: em cima, embaixo (onde mora a bolinha) e nas pontas.
const CIMA: f32 = 8.0;
const BAIXO: f32 = 11.0;
const PONTA: f32 = 7.0;
/// Entre o vidro e o resto da tela.
const FOLGA: f32 = 6.0;
/// Da beira da tela ate onde ela alcanca parada.
const ALTA: f32 = CIMA + ICONE + BAIXO + 2.0 * FOLGA;
/// Espaco acima do vidro para o icone crescido e o nome, com a dock no maior tamanho.
const ACIMA: f32 = 100.0;
const CANTO: f32 = 21.0;
const NOME: (f32, f32) = (360.0, 28.0);
/// Nas laterais o nome vai ao lado do icone, entao o vidro precisa de mais espaco para dentro da tela.
const NOME_EM_PE: f32 = 300.0;
const ACIMA_EM_PE: f32 = 62.0 + NOME_EM_PE;
/// Recolhida, ela anda isto a mais que a propria altura: a sombra tambem sai da tela.
const SOBRA: f32 = 14.0;
/// Quanto o ponteiro espera na beirada para chamar a dock recolhida, e quanto ela espera para voltar.
const CHAMA: Duration = Duration::from_millis(180);
const DESISTE: Duration = Duration::from_millis(450);
/// Quanto do espaco de um icone o risco entre fixados e abertos ocupa.
const RISCO: f32 = 0.3;
/// Quantos lugares da fileira o relogio toma, para o vidro dele ter dois icones de comprimento.
const DOIS: f32 = (2.0 * ICONE + VAO) / (ICONE + VAO);
const PULO: f32 = 0.62;
const ESPERA_ABRIR: f32 = 8.0;
/// Daqui para cima, as opcoes do menu sao teclados.
const TECLADOS: usize = 100;

struct Item {
    app: App,
    /// 0 = fora, 1 = no lugar.
    peso: Mola,
    saindo: bool,
    /// Onde o desenho esta na placa de video. A placa de dois lugares usa duas fatias; as outras, a mesma nas duas.
    fatia: Option<(u32, u32)>,
    /// Pulando: ha quanto tempo, e ate quando.
    pulo: Option<(f32, f32)>,
    aperto: f32,
}

/// O que as docks de todos os monitores dividem: uma lista de apps, um arquivo de fixados, um desenho de cada icone.
pub struct Comum {
    apps: Apps,
    /// O que veio da lista de apps, sem a logo e a lupa.
    vieram: Vec<App>,
    /// A primeira lista ja veio.
    pronta: bool,
    lupa: bool,
    idioma: bool,
    estado: Option<Estado>,
    olhou: Option<Instant>,
    lado: u32,
    icones: HashMap<String, Vec<u8>>,
}
/// A barra do Windows de um monitor, e se e a do principal.
pub type Alvo = (HWND, bool);

pub struct Doca {
    pub comum: Comum,
    pub telas: Vec<Tela>,
    beira: Lado,
    fator: f32,
}

/// A dock de um monitor.
pub struct Tela {
    /// A barra do Windows que ela substitui.
    pub nativa: HWND,
    pub principal: bool,
    /// Quedas seguidas, e a hora da ultima.
    pub quedas: u8,
    pub caiu_em: Option<Instant>,
    sozinha: Sozinha,
    lugar: RECT,
    /// Menu pedido: de quem e onde. Abre no quadro seguinte, com o nome do icone ja fora da tela.
    abrir: Option<(String, POINT)>,
    /// Ultima vez que o menu estava aberto.
    com_menu: Option<Instant>,
    /// O ponteiro ja estava nela no quadro anterior.
    estava: bool,
    /// Tamanho de agora: vai ate o escolhido, ou menos quando uma janela maximizada encosta nela.
    tamanho: Mola,
    /// O escolhido nos ajustes.
    fator: f32,
    /// Em que beirada da tela ela mora.
    beira: Lado,
    /// 0 = no lugar, 1 = fora da tela. So em cima e nas laterais, onde uma janela maximizada nao deixa faixa livre.
    recuo: Mola,
    /// Chamada pelo ponteiro, por cima da janela maximizada, e desde quando ele esta na beirada (ou longe).
    chamada: bool,
    espera: Option<Instant>,
    entrada: Entrada,
    itens: Vec<Item>,
    forca: Mola,
    ponteiro: f32,
    preso: Option<String>,
    /// De quem e o nome no balao, e o nome.
    nome: Option<(String, String)>,
    nome_alfa: f32,
}

pub struct Palco {
    vidro: HWND,
    pub area: RECT,
    /// O pedaco de `area` guardado em `fundo`: a janela vai de ponta a ponta da tela, e a dock so ocupa o meio.
    pub papel: RECT,
    /// A faixa da dock inteira. As janelas maximizadas param acima dela por conta do `piso`: reservar o espaco no Windows
    /// (AppBar) faria o Explorer jogar os icones da area de trabalho para o outro monitor.
    chao: RECT,
    /// Metade da largura da dock inteira, e o tamanho que ela deve ter agora.
    metade: f32,
    alvo: f32,
    fator: f32,
    beira: Lado,
    /// Uma janela maximizada tomou o lugar da dock, ou um painel do Windows abriu em cima dele.
    tomada: bool,
    coberta: bool,
    /// Foto do que esta atras, para a dock chamada por cima de uma janela.
    foto: Option<Textura>,
    /// Botao do mouse apertado agora.
    pub apertado: bool,
    pub nativa: HWND,
    pub principal: bool,
    esc: f32,
    sup: Superficie,
    pub fundo: Textura,
    texto: Textura,
    prateleira: Prateleira,
    escrito: Option<(String, f32)>,
    menu: Option<Cardapio>,
    atras: Atras,
    piso: Piso,
    toque: Toque,
    pub vazio: bool,
    pub oculta: bool,
    pub suja: bool,
    /// Ja apareceu inteira ao menos uma vez.
    pub mostrou: bool,
    /// Onde cada icone estava no ultimo desenho, na tela: meio e lado.
    lugares: Vec<(String, (f32, f32), f32)>,
}

/// Junta a lista nova com o que ja estava na tela: quem chegou nasce pequeno, quem saiu encolhe antes de sumir.
fn juntar(itens: &mut Vec<Item>, nova: Vec<App>) {
    let primeira = itens.is_empty();
    let mut velhos: Vec<Option<Item>> = std::mem::take(itens).into_iter().map(Some).collect();
    let ordem: Vec<String> = velhos.iter().flatten().map(|i| i.app.id.clone()).collect();
    for app in nova {
        let achado = velhos.iter_mut().find(|v| v.as_ref().is_some_and(|i| i.app.id == app.id)).and_then(Option::take);
        itens.push(match achado {
            Some(mut i) => {
                if app.chama && !i.app.chama {
                    i.pulo = Some((0.0, PULO * 3.0));
                }
                if app.janelas.len() > i.app.janelas.len()
                    && let Some(p) = &mut i.pulo
                {
                    p.1 = p.0;
                }
                (i.app, i.saindo) = (app, false);
                i
            }
            None => Item { app, peso: Mola { x: primeira as u8 as f32, v: 0.0 }, saindo: false, fatia: None, pulo: None, aperto: 0.0 },
        });
    }
    // Quem sai fica logo depois do vizinho da esquerda que ainda existe.
    for (n, v) in velhos.into_iter().enumerate() {
        let Some(mut i) = v else { continue };
        i.saindo = true;
        let onde = n.checked_sub(1).and_then(|a| itens.iter().position(|x| x.app.id == ordem[a])).map_or(0, |a| a + 1);
        itens.insert(onde, i);
    }
}

/// Quantos lugares da fileira este icone toma.
fn lugares(id: &str) -> f32 {
    if id == fixos::RELOGIO { DOIS } else { 1.0 }
}

/// Altura do pulo, de 0 a 1.
fn salto(t: f32) -> f32 {
    let f = (t / PULO).fract();
    4.0 * f * (1.0 - f)
}

impl Doca {
    pub fn nova(alvos: &[Alvo], controle: HWND, msg_apps: u32, lupa: bool, idioma: bool, beira: Lado, fator: f32) -> Result<Self> {
        let lado = lado_dos(alvos);
        let mut d = Self {
            comum: Comum {
                apps: Apps::novo(crate::tap::pasta().join("dock.txt"), lado, controle.0 as isize, msg_apps),
                vieram: Vec::new(), pronta: false, lupa, idioma, estado: None, olhou: None, lado, icones: HashMap::new(),
            },
            telas: Vec::new(), beira, fator,
        };
        d.usar_telas(alvos)?;
        Ok(d)
    }
    /// Outra escala de tela pede icones de outro tamanho, e so uma dock nova traz.
    pub fn serve(&self, alvos: &[Alvo]) -> bool {
        lado_dos(alvos) == self.comum.lado
    }
    /// Uma dock para cada uma destas barras. Quem ja tinha fica como esta.
    pub fn usar_telas(&mut self, alvos: &[Alvo]) -> Result<()> {
        let mut velhas = std::mem::take(&mut self.telas);
        for &(nativa, principal) in alvos {
            let t = match velhas.iter().position(|t| t.nativa == nativa) {
                Some(i) => velhas.remove(i),
                None => Tela::nova(nativa, principal, self.beira, self.fator)?,
            };
            self.telas.push(t);
        }
        self.arrumar();
        Ok(())
    }
    /// O Explorer reiniciou: a barra nova nasceu a mostra.
    pub fn esquecer_barra(&mut self) {
        self.telas.iter_mut().for_each(|t| t.sozinha.devolver());
    }
    pub fn esconder(&mut self) {
        self.telas.iter_mut().for_each(|t| t.esconder());
    }
    pub fn usar_fator(&mut self, fator: f32) {
        self.fator = fator;
        self.telas.iter_mut().for_each(|t| t.fator = fator);
    }
    pub fn usar_lupa(&mut self, sim: bool) -> bool {
        let mudou = sim != self.comum.lupa;
        if mudou {
            self.comum.lupa = sim;
            self.arrumar();
        }
        mudou
    }
    pub fn usar_idioma(&mut self, sim: bool) -> bool {
        let mudou = sim != self.comum.idioma;
        if mudou {
            self.comum.idioma = sim;
            self.arrumar();
        }
        mudou
    }
    /// Mudou de beirada: o vidro precisa ser refeito, e ela entra deslizando no lugar novo.
    pub fn usar_beira(&mut self, beira: Lado) -> bool {
        let mudou = beira != self.beira;
        if mudou {
            self.beira = beira;
            // Em pe o relogio tem outro desenho.
            self.redesenhar(fixos::RELOGIO);
            for t in &mut self.telas {
                t.esconder();
                t.beira = beira;
                t.recuo = Mola { x: 1.0, v: 0.0 };
                t.tamanho = Mola { x: t.fator, v: 0.0 };
                (t.chamada, t.espera, t.abrir) = (false, None, None);
            }
            self.arrumar();
        }
        mudou
    }
    /// O desenho deste icone nao vale mais.
    fn redesenhar(&mut self, id: &str) {
        self.comum.icones.remove(id);
        self.sem_fatia(id);
    }
    fn sem_fatia(&mut self, id: &str) {
        self.telas.iter_mut().flat_map(|t| &mut t.itens).filter(|i| i.app.id == id).for_each(|i| i.fatia = None);
    }
    /// Hora, internet e som, uma vez por segundo ou quando `ja`. Devolve se algo mudou.
    pub fn olhar(&mut self, som: impl FnOnce() -> Option<(f32, bool)>, claro: bool, ja: bool, agora: Instant) -> bool {
        if !ja && self.comum.olhou.is_some_and(|t| agora - t < Duration::from_secs(1)) {
            return false;
        }
        self.comum.olhou = Some(agora);
        let novo = Some(Estado::agora(som(), claro));
        let mudou = novo != self.comum.estado;
        if mudou {
            self.comum.estado = novo;
            for id in [fixos::IDIOMA, fixos::SISTEMA, fixos::RELOGIO] {
                self.redesenhar(id);
            }
            self.arrumar();
        }
        mudou
    }
    /// A logo e a lupa na frente, depois os apps, e o relogio no fim.
    pub fn arrumar(&mut self) {
        let c = &mut self.comum;
        // Antes da primeira lista de apps nao ha o que arrumar.
        if !c.pronta {
            return;
        }
        let mut l = fixos::lista(c.lupa);
        l.extend(c.vieram.iter().cloned());
        if let Some(s) = &c.estado {
            if let Some(t) = s.teclado.as_ref().filter(|_| c.idioma) {
                l.push(fixos::app(fixos::IDIOMA, &t.nome, false));
            }
            l.push(fixos::app(fixos::SISTEMA, &s.nome_do_sistema(), false));
            l.push(fixos::app(fixos::RELOGIO, &s.data, false));
        }
        // A thread dos apps esquece os mesmos: se o app voltar, ela manda o icone de novo.
        c.icones.retain(|id, _| l.iter().any(|a| a.id == *id));
        for a in l.iter().filter(|a| fixos::nosso(&a.id)) {
            c.icones.entry(a.id.clone()).or_insert_with(|| match (&c.estado, a.id.as_str()) {
                (Some(s), fixos::IDIOMA) => s.idioma(c.lado),
                (Some(s), fixos::SISTEMA) => s.sistema(c.lado),
                (Some(s), fixos::RELOGIO) => s.relogio(c.lado, self.beira.em_pe()),
                _ => fixos::icone(&a.id, c.lado),
            });
        }
        for t in &mut self.telas {
            juntar(&mut t.itens, l.clone());
        }
    }
    /// Lista e icones que chegaram. Devolve se algo mudou.
    pub fn ouvir(&mut self) -> bool {
        let v = self.comum.apps.novidades();
        let mudou = !v.is_empty();
        for n in v {
            match n {
                Novidade::Lista(l) => {
                    (self.comum.vieram, self.comum.pronta) = (l, true);
                    self.arrumar();
                }
                Novidade::Icone(mut i) if i.lado == self.comum.lado => {
                    arredondar(&mut i.px, i.lado as usize);
                    self.sem_fatia(&i.id);
                    self.comum.icones.insert(i.id, i.px);
                }
                Novidade::Icone(_) => {}
            }
        }
        mudou
    }
}

impl Tela {
    fn nova(nativa: HWND, principal: bool, beira: Lado, fator: f32) -> Result<Self> {
        Ok(Self {
            nativa, principal, quedas: 0, caiu_em: None,
            sozinha: Sozinha::default(),
            lugar: RECT::default(),
            abrir: None,
            com_menu: None,
            estava: false,
            tamanho: Mola { x: fator, v: 0.0 },
            fator,
            beira, recuo: Mola::default(), chamada: false, espera: None,
            entrada: Entrada::nova()?,
            itens: Vec::new(),
            forca: Mola::default(), ponteiro: 0.0, preso: None, nome: None, nome_alfa: 0.0,
        })
    }
    /// O ajuste que liga e desliga esta dock.
    pub fn chave<'a>(&self, aj: &'a mut Ajustes) -> &'a mut bool {
        if self.principal { &mut aj.dock } else { &mut aj.dock2 }
    }
    pub fn viva(&self) -> bool {
        unsafe { IsWindow(Some(self.nativa)) }.as_bool()
    }
    /// `true` = a terceira queda seguida: melhor desistir.
    pub fn caiu(&mut self, agora: Instant) -> bool {
        self.quedas = if self.caiu_em.is_some_and(|t| agora - t < Duration::from_secs(60)) { self.quedas + 1 } else { 1 };
        self.caiu_em = Some(agora);
        self.esconder();
        self.quedas >= 3
    }
    /// Esconde a barra do Windows quando a dock esta pronta e devolve quando ela falta. `false` = nao deu para esconder.
    pub fn cuidar_barra(&mut self, palco: Option<&Palco>, agora: Instant) -> bool {
        self.sozinha.cuidar(Some(self.nativa).filter(|_| self.viva()), palco.is_some_and(|p| p.pronto()), agora)
    }
    /// A faixa da dock, encostada na beirada dela. Devolve onde ela esta e se acabou de mudar.
    pub fn lugar(&mut self) -> (RECT, bool) {
        let nativa = self.nativa;
        let mon = janela::monitor(unsafe { MonitorFromWindow(nativa, MONITOR_DEFAULTTONEAREST) });
        let e = janela::escala(nativa);
        let alto = (ALTA * e).round() as i32;
        let r = self.beira.faixa(&mon, alto);
        let mudou = r != self.lugar;
        self.lugar = r;
        (r, mudou)
    }
    pub fn palco(&mut self, comum: &Comum, gpu: &Gpu, chao: RECT) -> Result<Palco> {
        let nativa = self.nativa;
        let e = janela::escala(nativa);
        let mon = janela::monitor(unsafe { MonitorFromWindow(nativa, MONITOR_DEFAULTTONEAREST) });
        let (acima, nome) = if self.beira.em_pe() { (ACIMA_EM_PE, NOME_EM_PE) } else { (ACIMA, NOME.0) };
        let (_, grossa) = self.beira.deitar((chao.right - chao.left, chao.bottom - chao.top));
        let area = self.beira.faixa(&mon, grossa + (acima * e) as i32);
        if area.right <= area.left || area.bottom <= area.top {
            return Err(E_FAIL.into());
        }
        let (w, h) = ((area.right - area.left) as u32, (area.bottom - area.top) as u32);
        let papel = miolo(self.beira, &area, comprimento(16.0, self.fator) * e);
        let fundo = gpu.textura((papel.right - papel.left) as u32, (papel.bottom - papel.top) as u32)?;
        let texto = gpu.textura_lisa((nome * e) as u32, (NOME.1 * e) as u32)?;
        let prateleira = gpu.prateleira(comum.lado, PRATELEIRA)?;
        let vidro = janela::vidro(area)?;
        let sup = match gpu.superficie(vidro, w, h) {
            Ok(s) => s,
            Err(e) => {
                unsafe {
                    let _ = DestroyWindow(vidro);
                }
                return Err(e);
            }
        };
        self.itens.iter_mut().for_each(|i| i.fatia = None);
        Ok(Palco { vidro, area, papel, chao: chao_de(self.beira, &mon, self.fator, e), metade: 0.0, alvo: self.fator, fator: self.fator, beira: self.beira, tomada: false, coberta: false, foto: None, apertado: false, nativa, principal: self.principal, esc: e, sup, fundo, texto, prateleira, escrito: None, menu: None, atras: Atras::default(), piso: Piso::default(), toque: Toque::default(), vazio: true, oculta: true, suja: true, mostrou: false, lugares: Vec::new() })
    }
    /// O icone de quem e esta janela, para o efeito genio.
    pub fn destino(&self, c: &Palco, h: isize) -> Option<genio::Destino> {
        let id = &self.itens.iter().find(|i| i.app.janelas.contains(&h))?.app.id;
        let (_, centro, lado) = c.lugares.iter().find(|l| l.0 == *id)?;
        let monitor = janela::monitor(unsafe { MonitorFromWindow(self.nativa, MONITOR_DEFAULTTONEAREST) });
        Some(genio::Destino { lado: c.beira, vidro: c.vidro, monitor, centro: *centro, largura: lado * 0.8 })
    }
    /// Sem vidro na tela, nada de segurar o mouse nem de engolir clique.
    pub fn esconder(&mut self) {
        if self.preso.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.entrada.cobrir(None);
    }

    /// Da uma fatia da textura a cada icone que ainda nao tem.
    fn guardar_icones(&mut self, comum: &Comum, gpu: &Gpu, c: &mut Palco) -> Result<()> {
        while let Some(n) = self.itens.iter().position(|i| i.fatia.is_none() && comum.icones.contains_key(&i.app.id)) {
            let px = &comum.icones[&self.itens[n].app.id];
            let uma = (comum.lado * comum.lado * 4) as usize;
            let mut livres = (0..c.prateleira.fatias).filter(|f| !self.itens.iter().any(|i| i.fatia.is_some_and(|x| x.0 == *f || x.1 == *f)));
            let a = livres.next();
            let par = if px.len() > uma { a.zip(livres.next()) } else { a.zip(a) };
            let Some((a, b)) = par else {
                c.prateleira = gpu.prateleira(comum.lado, c.prateleira.fatias + PRATELEIRA / 2)?;
                self.itens.iter_mut().for_each(|i| i.fatia = None);
                gpu.liberar();
                continue;
            };
            gpu.guardar(&c.prateleira, a, &px[..uma]);
            if b != a {
                gpu.guardar(&c.prateleira, b, &px[uma..]);
            }
            self.itens[n].fatia = Some((a, b));
        }
        Ok(())
    }

    /// Abre, desenha e fecha o menu. Se ele falhar a dock continua.
    #[allow(clippy::too_many_arguments)]
    fn cuidar_menu(&mut self, comum: &mut Comum, gpu: &Gpu, c: &mut Palco, dt: f32, claro: bool, aj: &Ajustes, p: POINT, clicou: bool) -> bool {
        if let Some((id, onde)) = self.abrir.take() {
            c.menu = None;
            let ops = self.opcoes(comum, &id);
            let mon = janela::monitor(unsafe { MonitorFromWindow(c.nativa, MONITOR_DEFAULTTONEAREST) });
            if !ops.is_empty() {
                c.menu = Cardapio::novo(gpu, id, &ops, onde, c.beira, mon, c.esc).inspect_err(|e| crate::registrar(&format!("menu da dock: {e}"))).ok();
            }
            // Sem o tempo que levou para abrir: ele entra desde o comeco.
            return true;
        }
        let Some(m) = &mut c.menu else { return false };
        if let Some(n) = m.ouvir(p, clicou) {
            let id = m.dono.clone();
            self.fazer(comum, &id, n);
        }
        let r = m.quadro(gpu, dt, claro, aj, &c.prateleira);
        if m.acabou() || r.is_err() {
            c.menu = None;
            gpu.liberar();
            return true;
        }
        r.unwrap_or(false)
    }

    /// O que o clique direito oferece neste icone.
    fn opcoes(&self, comum: &Comum, id: &str) -> Vec<Opcao> {
        let op = |n: usize, t: &str| Some((n, t.to_owned()));
        let lupa = op(12, if comum.lupa { fala("Tirar a lupa", "Remove search") } else { fala("Mostrar a lupa", "Show search") });
        match id {
            // Com a barra escondida o icone perto do relogio some junto: a saida tem que estar aqui.
            fixos::INICIAR => [
                op(11, fala("Ajustes do Pear Glass", "Pear Glass settings")),
                lupa,
                op(17, if comum.idioma { fala("Tirar o idioma do teclado", "Remove keyboard language") } else { fala("Mostrar o idioma do teclado", "Show keyboard language") }),
                op(13, fala("Voltar para a barra do Windows", "Go back to the Windows taskbar")),
                None,
                op(14, fala("Menu do Windows", "Windows menu")),
                op(16, fala("Ícones escondidos", "Hidden icons")),
                None,
                op(15, fala("Desfazer e sair", "Undo and quit")),
            // Com um teclado so nao ha idioma para mostrar.
            ].into_iter().filter(|o| teclado::varios() || o.as_ref().is_none_or(|x| x.0 != 17)).collect(),
            fixos::LUPA => vec![lupa],
            fixos::SISTEMA => vec![op(16, fala("Ícones escondidos", "Hidden icons"))],
            fixos::RELOGIO => vec![],
            fixos::IDIOMA => {
                let vale = comum.estado.as_ref().and_then(|s| s.teclado.as_ref());
                teclado::lista().into_iter().enumerate().map(|(n, t)| {
                    let marca = if vale.is_some_and(|v| v.mesmo(&t)) { "   \u{2713}" } else { "" };
                    Some((TECLADOS + n, format!("{}{marca}", t.nome)))
                }).chain([None, op(17, fala("Tirar da dock", "Remove from dock"))]).collect()
            }
            _ => {
                let Some(a) = self.itens.iter().find(|i| i.app.id == id).map(|i| &i.app) else { return vec![] };
                let mut v = vec![
                    if a.janelas.is_empty() { op(1, fala("Abrir", "Open")) } else { op(2, fala("Nova janela", "New window")) },
                    if a.fixado { op(4, fala("Tirar da dock", "Remove from dock")) } else { op(3, fala("Manter na dock", "Keep in dock")) },
                ];
                if !a.janelas.is_empty() {
                    v.extend([None, op(5, if a.janelas.len() > 1 { fala("Fechar todas as janelas", "Close all windows") } else { fala("Fechar", "Close") })]);
                }
                v
            }
        }
    }
    fn fazer(&self, comum: &mut Comum, id: &str, n: usize) {
        let id = id.to_owned();
        crate::R.with(|r| match n {
            1 => comum.apps.pedir(Pedido::Clicar(id)),
            2 => comum.apps.pedir(Pedido::NovaJanela(id)),
            3 | 4 => comum.apps.pedir(Pedido::Fixar(id, n == 3)),
            5 => comum.apps.pedir(Pedido::Fechar(id)),
            11 => r.painel.set(true),
            12 => r.trocar_lupa.set(true),
            17 => r.trocar_idioma.set(true),
            // So a deste monitor.
            13 => r.tirar_dock.set(r.tirar_dock.get() | if self.principal { 1 } else { 2 }),
            14 => fixos::menu_do_windows(),
            15 => r.sair.set(true),
            16 => fixos::escondidos(),
            n if n >= TECLADOS => {
                if let Some(t) = teclado::lista().get(n - TECLADOS) {
                    t.usar();
                }
            }
            _ => {}
        });
        if n >= TECLADOS {
            comum.olhou = None;
        }
    }

    /// Avanca e desenha um quadro. Devolve se ainda ha movimento.
    #[allow(clippy::too_many_arguments)]
    pub fn quadro(&mut self, comum: &mut Comum, gpu: &Gpu, c: &mut Palco, dt: f32, claro: bool, aj: &Ajustes, p: POINT, clicou_fora: bool) -> Result<bool> {
        if c.oculta || c.vazio {
            self.esconder();
            self.entrada.gestos();
            (self.abrir, c.menu) = (None, None);
            return Ok(false);
        }
        let e = c.esc;
        let menu_aberto = |c: &Palco| c.menu.as_ref().is_some_and(|m| m.aberto());
        let tinha_menu = menu_aberto(c);
        let mut vivo = self.cuidar_menu(comum, gpu, c, dt, claro, aj, p, clicou_fora);
        if tinha_menu {
            self.com_menu = Some(Instant::now());
        }
        for i in &mut self.itens {
            vivo |= i.peso.passo(if i.saindo { 0.0 } else { 1.0 }, 210.0, 26.0, dt);
        }
        self.itens.retain(|i| !i.saindo || i.peso.x > 0.01);
        self.guardar_icones(comum, gpu, c)?;

        // Fixados, risco, e os outros abertos.
        let mut ordem: Vec<Option<usize>> = (0..self.itens.len()).map(Some).collect();
        let fixados = self.itens.iter().take_while(|i| i.app.fixado).count();
        let fim = self.itens.iter().position(|i| fixos::plaquinha(&i.app.id)).unwrap_or(self.itens.len()).max(fixados);
        let soltos: f32 = self.itens[fixados..fim].iter().map(|i| i.peso.x).fold(0.0, f32::max);
        // De tras para a frente, para o primeiro risco nao mudar o lugar do segundo.
        if fim < self.itens.len() {
            ordem.insert(fim, None);
        }
        if fixados > 0 && fixados < fim {
            ordem.insert(fixados, None);
        }
        // O risco antes do relogio esta sempre la; o outro so com app aberto que nao e fixado.
        let do_risco = |n: usize| if n == fixados && fixados < fim { soltos } else { 1.0 };
        let pesos: Vec<f32> = ordem.iter().enumerate().map(|(n, o)| o.map_or_else(|| RISCO * do_risco(n), |i| self.itens[i].peso.x * lugares(&self.itens[i].app.id)).max(0.0)).collect();
        // A altura de quem esta neste lugar: so a placa comprida tem lado diferente dela.
        let alturas: Vec<f32> = ordem.iter().map(|o| 1.0 / o.map_or(1.0, |i| lugares(&self.itens[i].app.id))).collect();
        let beira = c.beira;
        // Daqui para baixo `w` e o comprimento e `h` a fundura, como se ela estivesse embaixo.
        let janela_dela = (c.sup.tam.0 as f32, c.sup.tam.1 as f32);
        let (w, h) = beira.deitar(janela_dela);
        let canto = (c.area.left, c.area.top);
        let ler = |p: POINT| beira.ler(h, ((p.x - canto.0) as f32, (p.y - canto.1) as f32));
        // Muitos apps: encolhe para caber, contando o quanto a fileira estica com o ponteiro.
        let cabe = (w - (ALCANCE * (ZOOM - 1.0) * c.fator.max(1.0) + 60.0) * e) / (pesos.iter().sum::<f32>().max(1.0) * (ICONE + VAO) * e);
        let cabe = cabe.max(0.1);
        vivo |= self.tamanho.passo(c.alvo, 300.0, 32.0, dt);
        // Daqui para baixo `g` e a escala do vidro e dos icones, e `e` a das letras.
        let g = e * self.tamanho.x;
        let k = g.min(cabe * e);
        c.metade = (pesos.iter().sum::<f32>() * (ICONE + VAO) * cabe.min(c.fator) / 2.0 + PONTA * c.fator) * e;
        // Cresceu alem do fundo guardado: pega um pedaco maior. Ate ele chegar fica na tela o desenho de antes.
        let papel = miolo(beira, &c.area, comprimento(pesos.iter().sum(), cabe.min(c.fator)) * e);
        if papel.right - papel.left > c.papel.right - c.papel.left || papel.bottom - papel.top > c.papel.bottom - c.papel.top {
            c.fundo = gpu.textura((papel.right - papel.left) as u32, (papel.bottom - papel.top) as u32)?;
            (c.papel, c.foto, c.vazio, c.suja) = (papel, None, true, true);
            c.atras.refazer();
            gpu.liberar();
            return Ok(true);
        }
        let m = Medidas { icone: ICONE * k, vao: VAO * k, zoom: aumento(k / e, c.fator.min(cabe)), alcance: ALCANCE * k };

        // Pergunta ao Windows quem esta embaixo do ponteiro: um menu por cima da dock nao pode mexer nela.
        let dentro = self.entrada.contem(p) && unsafe { WindowFromPoint(p) } == self.entrada.h;
        // Uma janela "sempre por cima" pode ter ficado na frente: o icone crescido sairia por tras dela.
        if dentro && !self.estava {
            for h in [c.vidro, self.entrada.h] {
                let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            }
        }
        self.estava = dentro;
        let meio = w / 2.0;
        // Com o menu aberto a dock fica parada do jeito que estava, com o dono dele crescido.
        let com_menu = self.abrir.is_some() || menu_aberto(c);
        // O clique que fechou o menu nao vale para a dock, mesmo que o aviso dele chegue um pouco depois.
        let so_fecha = com_menu || self.com_menu.is_some_and(|t| t.elapsed() < Duration::from_millis(150));
        let dentro_ou_menu = dentro || com_menu;
        if dentro && !com_menu {
            let x = ler(p).0 - meio;
            vivo |= x != self.ponteiro;
            self.ponteiro = x;
        }
        vivo |= self.forca.passo(dentro_ou_menu as u8 as f32, 340.0, 34.0, dt);
        let cresce: Vec<bool> = ordem.iter().map(|o| o.is_none_or(|i| !fixos::plaquinha(&self.itens[i].app.id))).collect();
        let fila: Fileira = curva::fileira(&pesos, |n| cresce[n], &m, self.ponteiro, self.forca.x.max(0.0));
        let sobre = Some(self.ponteiro).filter(|_| dentro_ou_menu).and_then(|x| fila.embaixo(x)).and_then(|n| ordem[n]).filter(|&i| !self.itens[i].saindo);

        // Em cima e nas laterais ela sai da frente da janela maximizada, e volta quando o ponteiro encosta na beirada.
        let segura = com_menu || self.preso.is_some();
        let quer_sair = c.tomada || c.coberta;
        if !quer_sair || c.coberta && !segura {
            (self.chamada, self.espera) = (false, None);
        } else if self.chamada {
            let longe = !dentro && !segura && !na_beirada(c, p, ler(p), (meio, h));
            self.espera = longe.then(|| self.espera.unwrap_or_else(Instant::now));
            self.chamada = self.espera.is_none_or(|t| t.elapsed() < DESISTE);
            self.espera = self.espera.filter(|_| self.chamada);
        } else if dentro && self.recuo.x < 0.5 {
            self.chamada = true;
        } else {
            let aqui = !c.apertado && na_beirada(c, p, ler(p), (meio, h));
            self.espera = aqui.then(|| self.espera.unwrap_or_else(Instant::now));
            if self.espera.is_some_and(|t| t.elapsed() >= CHAMA) {
                (self.chamada, self.espera) = (true, None);
                // Ainda fora da tela: a foto sai sem ela.
                if self.recuo.x > 0.98 {
                    c.fotografar(gpu);
                }
            }
        }
        let recolhe = quer_sair && !self.chamada && !segura;
        // Contando o tempo: sem isto o programa dormiria com o ponteiro parado.
        vivo |= self.espera.is_some();
        vivo |= self.recuo.passo(recolhe as u8 as f32, 260.0, 30.0, dt);
        if c.foto.is_some() && (!quer_sair || recolhe && self.recuo.x > 0.98) {
            c.foto = None;
            gpu.liberar();
        }
        let fora = self.recuo.x > 0.98;

        let baixo = h - FOLGA * g + self.recuo.x * (ALTA * c.fator.max(1.0) + SOBRA) * e;
        let topo = baixo - (CIMA + ICONE + BAIXO) * g;
        let base = baixo - BAIXO * g;
        let mut clicou = false;
        for (g, q) in self.entrada.gestos() {
            // Pelo ponto do gesto, e nao pelo ponteiro de agora.
            let fila = curva::fileira(&pesos, |n| cresce[n], &m, ler(q).0 - meio, self.forca.x.max(0.0));
            let n = Some(ler(q).0 - meio).filter(|_| self.entrada.contem(q)).and_then(|x| fila.embaixo(x));
            let id = n.and_then(|n| ordem[n]).filter(|&i| !self.itens[i].saindo).map(|i| self.itens[i].app.id.clone());
            // No idioma o clique normal ja abre a lista.
            let g = match g {
                Gesto::Soltou if id.as_deref() == Some(fixos::IDIOMA) && self.preso == id => {
                    self.preso = None;
                    Gesto::Direito
                }
                g => g,
            };
            match g {
                // Com o menu aberto o clique so fecha ele.
                Gesto::Apertou if so_fecha => {}
                Gesto::Apertou => (self.preso, clicou) = (id, true),
                Gesto::Soltou => {
                    if let Some(id) = self.preso.take().filter(|a| Some(a) == id.as_ref()) {
                        if fixos::nosso(&id) {
                            fixos::clicar(&id, Some(self.nativa).filter(|_| !self.principal));
                            continue;
                        }
                        if let Some(i) = self.itens.iter_mut().find(|i| i.app.id == id && i.app.janelas.is_empty()) {
                            i.pulo = Some((0.0, ESPERA_ABRIR));
                        }
                        comum.apps.pedir(Pedido::Clicar(id));
                    }
                }
                Gesto::Direito => {
                    if let (Some(id), Some(n)) = (id, n) {
                        // Logo acima do icone, no lugar do nome.
                        let l = fila.lugares[n];
                        self.nome_alfa = 0.0;
                        self.ponteiro = ler(q).0 - meio;
                        let [x, y, ..] = beira.por(h, [meio + l.centro, topo.min(base - l.lado * alturas[n]) - 6.0 * e, 0.0, 0.0]);
                        self.abrir = Some((id, POINT { x: canto.0 + x as i32, y: canto.1 + y as i32 }));
                    }
                }
                Gesto::Cancelou => self.preso = None,
            }
            vivo = true;
        }
        for i in &mut self.itens {
            let alvo = (self.preso.as_ref() == Some(&i.app.id)) as u8 as f32;
            if (alvo - i.aperto).abs() > 0.004 {
                i.aperto += (alvo - i.aperto) * (1.0 - (-dt * 24.0).exp());
                vivo = true;
            } else {
                i.aperto = alvo;
            }
            if let Some((t, fim)) = &mut i.pulo {
                let antes = *t;
                *t += dt;
                // So para no chao.
                if *t >= *fim && (antes / PULO).floor() != (*t / PULO).floor() {
                    i.pulo = None;
                }
                vivo = true;
            }
        }
        let quieto = sobre.is_some_and(|i| self.itens[i].pulo.is_none());
        let alvo = (quieto && self.forca.x > 0.5 && self.preso.is_none() && !com_menu && self.abrir.is_none()) as u8 as f32;
        if let Some(i) = sobre {
            let a = &self.itens[i].app;
            if self.nome.as_ref().is_none_or(|n| n.0 != a.id || n.1 != a.nome) {
                self.nome = Some((a.id.clone(), a.nome.clone()));
                vivo = true;
            }
        }
        if (alvo - self.nome_alfa).abs() > 0.004 {
            self.nome_alfa += (alvo - self.nome_alfa) * (1.0 - (-dt * 18.0).exp());
            vivo = true;
        } else {
            self.nome_alfa = alvo;
        }

        let ponta = PONTA * g;
        let (esq, dir) = (meio + fila.pontas.0 - ponta, meio + fila.pontas.1 + ponta);
        // Onde o mouse vale: o vidro e, com o ponteiro nele, tambem o icone crescido.
        let alto = sobre.and_then(|i| ordem.iter().position(|o| *o == Some(i))).map_or(topo, |n| topo.min(base - fila.lugares[n].lado * alturas[n]));
        if self.itens.is_empty() || fora {
            self.entrada.cobrir(None);
        } else {
            let [x, y, l, a] = beira.por(h, [esq, alto, dir - esq, baixo - alto]);
            // Saindo da tela, nada de pegar clique do outro monitor.
            let t = &c.area;
            self.entrada.cobrir(Some(RECT { left: (canto.0 + x as i32).max(t.left), right: (canto.0 + (x + l) as i32).min(t.right), top: (canto.1 + y as i32).max(t.top), bottom: (canto.1 + (y + a) as i32).min(t.bottom) }));
        }
        let ponto = ((p.x - c.area.left) as f32, (p.y - c.area.top) as f32);
        vivo |= c.toque.passo(dt, dentro, ponto, clicou);
        if !vivo && !c.suja {
            return Ok(false);
        }

        let mut pecas = Vec::with_capacity(self.itens.len() * 2 + 3);
        c.lugares.clear();
        let parada = self.forca.x == 0.0;
        let certo = |v: f32| if parada { v.round() } else { v };
        for (n, (o, l)) in ordem.iter().zip(&fila.lugares).enumerate() {
            let x = meio + l.centro;
            let Some(i) = o.map(|i| &self.itens[i]) else {
                let alto = 34.0 * g;
                pecas.push(Peca { onde: beira.por(h, [certo(x - 0.75 * e), (topo + baixo - alto) / 2.0, 1.5 * e, alto]), tipo: Tipo::Risco, alfa: do_risco(n).clamp(0.0, 1.0) });
                continue;
            };
            let entrou = i.peso.x.clamp(0.0, 1.0);
            if !i.app.janelas.is_empty() {
                let d = 4.5 * g;
                pecas.push(Peca { onde: beira.por(h, [x - d / 2.0, baixo - 7.5 * g, d, d]), tipo: Tipo::Ponto, alfa: entrou * if i.app.ativo { 1.0 } else { 0.5 } });
            }
            if let Some(f) = i.fatia {
                let sobe = i.pulo.map_or(0.0, |(t, _)| salto(t) * 24.0 * g);
                let alto = l.lado * alturas[n];
                let (longo, tipo) = if f.0 == f.1 { (alto, Tipo::Icone(f.0, i.aperto)) } else { (alto * 2.0, Tipo::Placa(f.0, f.1, i.aperto)) };
                let onde = beira.por(h, [certo(x - longo / 2.0), certo(base - alto - sobe), longo, alto]);
                if !i.app.janelas.is_empty() {
                    c.lugares.push((i.app.id.clone(), (canto.0 as f32 + onde[0] + onde[2] / 2.0, canto.1 as f32 + onde[1] + onde[3] / 2.0), alto));
                }
                pecas.push(Peca { onde, tipo, alfa: entrou });
            }
        }
        if self.nome_alfa > 0.01
            && let Some((dono, n)) = self.nome.clone()
        {
            let (tw, th) = (c.texto.tam.0 as f32, c.texto.tam.1 as f32);
            if c.escrito.as_ref().is_none_or(|x| x.0 != n) {
                let (fonte, altura) = (w!("Segoe UI Variable Text"), (13.0 * e).round() as i32);
                let larga = (janela::medir(&n, fonte, altura, 500) as f32).min(tw - 24.0 * e);
                let caixa = RECT { left: (12.0 * e) as i32, top: 0, right: (tw - 12.0 * e) as i32, bottom: th as i32 };
                if let Some(px) = janela::escrever(tw as i32, th as i32, &[Texto { texto: n.clone(), fonte, altura, peso: 500, lado: DT_CENTER | DT_END_ELLIPSIS, tom: 255, caixa }]) {
                    gpu.enviar(&c.texto, &px);
                }
                c.escrito = Some((n, larga));
            }
            let larga = c.escrito.as_ref().map_or(0.0, |x| x.1) + 24.0 * e;
            // Segue o dono do nome, e nao o ponteiro: em cima do risco ele cairia sobre a dock.
            let n = ordem.iter().position(|o| o.is_some_and(|i| self.itens[i].app.id == dono)).map(|n| (fila.lugares[n], alturas[n]));
            if let Some((l, altura)) = n {
                // As letras nunca viram: nas laterais o balao fica deitado, ao lado do icone.
                let (longo, alto) = beira.deitar((larga, th));
                let margem = (longo / 2.0 + 4.0 * e).min(meio);
                let x = (meio + l.centro).clamp(margem, w - margem);
                let y = (base - l.lado * altura - 10.0 * e - alto).max(0.0);
                let [x, y, ..] = beira.por(h, [x - longo / 2.0, y, longo, alto]);
                pecas.push(Peca { onde: [x, y, larga, th], tipo: Tipo::Balao, alfa: self.nome_alfa });
                pecas.push(Peca { onde: [(x + (larga - tw) / 2.0).round(), y.round(), tw, th], tipo: Tipo::Texto, alfa: self.nome_alfa });
            }
        }

        let [cor, fundura, ..] = aj.vetor2();
        let (rato, onda) = c.toque.vetores(60.0 * e);
        let mut ilhas = [[0.0f32; 4]; 4];
        let [vx, vy, vl, va] = beira.por(h, [esq, topo, dir - esq, baixo - topo]);
        ilhas[0] = [vx + vl / 2.0, vl / 2.0, va / 2.0, vy + va / 2.0];
        let tam = [janela_dela.0, janela_dela.1];
        let menor = ilhas[0][1].min(ilhas[0][2]);
        let k = Constantes {
            tam,
            tex_tam: [(c.papel.right - c.papel.left) as f32, (c.papel.bottom - c.papel.top) as f32],
            tex_org: [(c.area.left - c.papel.left) as f32, (c.area.top - c.papel.top) as f32],
            esc: e,
            claro: claro as u8 as f32,
            rato, onda,
            forma: [tam[0] / 2.0, tam[1] / 2.0, menor, menor],
            // A esquerda e onde moram os icones da area de trabalho: mais fosco, senao eles viram riscos coloridos no vidro.
            vol: [0.0, 1.0, if beira == Lado::Esquerda { 0.8 } else { 0.0 }, 0.0],
            ajuste: aj.vetor(CANTO * g),
            ajuste2: [cor, fundura, 0.0, 0.6],
            tinta: aj.tinta(),
            ilhas,
            ..Default::default()
        };
        let fundo = match &c.foto {
            Some(f) => f,
            None => c.atras.compor(gpu, &c.fundo, &c.papel).unwrap_or(&c.fundo),
        };
        // So o pedaco do vidro: a janela e bem maior que ele.
        let folga = 3.0 * e;
        let onde = (!self.itens.is_empty() && !fora).then_some([vx - folga, vy - folga, vl + 2.0 * folga, va + 2.0 * folga]);
        gpu.apagar(&c.sup);
        if let Some(o) = onde {
            gpu.pintar(&c.sup, Desenho::Soltos, &k, fundo, None, None, Some(o))?;
        }
        gpu.pecas(&c.sup, &pecas, &c.prateleira, &c.texto, claro as u8 as f32, e)?;
        gpu.mostrar(&c.sup)?;
        c.suja = false;
        c.mostrou |= !self.itens.is_empty();
        Ok(vivo)
    }
}

/// O ponteiro esta parado na beirada da tela, na altura da dock? `d` = ele visto pela dock deitada.
fn na_beirada(c: &Palco, p: POINT, d: (f32, f32), (meio, h): (f32, f32)) -> bool {
    // Com outro monitor do lado o ponteiro nao para na beirada: a zona e mais larga.
    let zona = if c.vizinho() { 12.0 * c.esc } else { 2.0 };
    let a = &c.area;
    p.x >= a.left && p.x < a.right && p.y >= a.top && p.y < a.bottom && d.1 >= h - zona && (d.0 - meio).abs() <= c.metade
}

/// Icone quadrado de ponta a ponta ganha os cantos redondos que os outros ja tem.
fn arredondar(px: &mut [u8], n: usize) {
    let alfa = |x: usize, y: usize| px[(y * n + x) * 4 + 3];
    if [(0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1)].iter().any(|&(x, y)| alfa(x, y) < 200) {
        return;
    }
    let (meio, r) = (n as f32 / 2.0, n as f32 * 0.225);
    for y in 0..n {
        for x in 0..n {
            let q = |v: usize| ((v as f32 + 0.5 - meio).abs() - meio + r).max(0.0);
            let cobre = (r + 0.5 - q(x).hypot(q(y))).clamp(0.0, 1.0);
            if cobre < 1.0 {
                px[(y * n + x) * 4..][..4].iter_mut().for_each(|c| *c = (*c as f32 * cobre).round() as u8);
            }
        }
    }
}

/// O tamanho que cabe na faixa que a barra do Windows ocupava. Se ela se esconde sozinha nao ha faixa: fica pequena.
fn encolhida(faixa: f32, fator: f32) -> f32 {
    if faixa < ALTA * 0.4 { 0.6 } else { faixa / ALTA }.min(fator)
}

/// Quantas vezes o icone cresce. Encolhida, so um pouco mais: o bastante para a ponta passar por cima da janela.
/// Crescer ate o tamanho de sempre daria quase tres vezes o icone, e assusta.
fn aumento(agora: f32, inteira: f32) -> f32 {
    ZOOM * (inteira / agora.max(0.05)).clamp(1.0, 1.2)
}

/// Quanto do comprimento da tela a dock pode alcancar, em 100%: ela, o que estica com o ponteiro e o balao na ponta.
fn comprimento(icones: f32, fator: f32) -> f32 {
    (icones * (ICONE + VAO) + 2.0 * PONTA + 2.0 * ALCANCE * (ZOOM - 1.0)) * fator + NOME.0
}

/// O meio de `area`, com este comprimento arredondado para cima: crescer aos poucos refaria o fundo a cada icone.
fn miolo(beira: Lado, area: &RECT, comprimento: f32) -> RECT {
    let (a, b) = if beira.em_pe() { (area.top, area.bottom) } else { (area.left, area.right) };
    let falta = ((b - a - (comprimento / 256.0).ceil() as i32 * 256) / 2).max(0);
    if beira.em_pe() { RECT { top: a + falta, bottom: b - falta, ..*area } } else { RECT { left: a + falta, right: b - falta, ..*area } }
}

/// A faixa que a dock deste tamanho ocupa na beirada.
fn chao_de(beira: Lado, mon: &RECT, fator: f32, escala: f32) -> RECT {
    beira.faixa(mon, (ALTA * fator * escala).round() as i32)
}

/// Os icones sao um desenho so para todos os monitores, no tamanho que o de maior escala pede.
fn lado_dos(alvos: &[Alvo]) -> u32 {
    alvos.iter().map(|a| lado_de(janela::escala(a.0))).max().unwrap_or(1)
}
fn lado_de(escala: f32) -> u32 {
    (ICONE * ZOOM * MAIOR * escala).ceil() as u32
}

impl Palco {
    /// Da para usar a dock agora? Em tela cheia ela some de proposito, e a barra tambem estaria tapada.
    fn pronto(&self) -> bool {
        self.mostrou && (self.oculta || !self.vazio && unsafe { IsWindowVisible(self.vidro) }.as_bool())
    }
    /// Ha outro monitor logo depois da beirada da dock?
    fn vizinho(&self) -> bool {
        let r = &self.chao;
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let p = match self.beira {
            Lado::Baixo => POINT { x, y: r.bottom + 4 },
            Lado::Cima => POINT { x, y: r.top - 5 },
            Lado::Esquerda => POINT { x: r.left - 5, y },
            Lado::Direita => POINT { x: r.right + 4, y },
        };
        !unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONULL) }.is_invalid()
    }
    /// Por cima de uma janela maximizada o fundo e uma foto: acompanhar a janela prenderia memoria da placa.
    fn fotografar(&mut self, gpu: &Gpu) {
        let (w, h) = (self.papel.right - self.papel.left, self.papel.bottom - self.papel.top);
        self.foto = janela::fotografar(self.papel.left, self.papel.top, w, h).and_then(|px| {
            let t = gpu.textura(w as u32, h as u32).ok()?;
            gpu.enviar(&t, &px);
            Some(t)
        });
    }
    /// Confere tela cheia. `false` = o vidro sumiu e precisa ser refeito.
    pub fn conferir(&mut self) -> bool {
        unsafe {
            if !IsWindow(Some(self.vidro)).as_bool() {
                return false;
            }
            let esconder = janela::tela_cheia_em(self.nativa);
            if esconder != self.oculta {
                self.oculta = esconder;
                // Escondida ela nao recebe o papel de parede: na volta pega a imagem de agora.
                (self.suja, self.vazio) = (true, true);
                let _ = ShowWindow(self.vidro, if esconder { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
        }
        true
    }
    /// `atras` = mostrar as janelas atras do vidro.
    #[allow(clippy::too_many_arguments)]
    pub fn acompanhar(&mut self, gpu: &Gpu, casas: &crate::flutuante::Casas, abertas: &[(isize, RECT)], atras: bool, movendo: bool, avisar: HWND, msg: u32, dt: f32, fator: f32, encolhe: bool) {
        if fator != self.fator {
            let mon = janela::monitor(unsafe { MonitorFromWindow(self.nativa, MONITOR_DEFAULTTONEAREST) });
            (self.fator, self.chao, self.suja) = (fator, chao_de(self.beira, &mon, fator, self.esc), true);
        }
        if self.oculta {
            self.atras.seguir(gpu, &self.chao, None, movendo, avisar, msg, dt);
            return;
        }
        // Maximizada, ou encaixada na metade da tela: vai ate onde a area livre vai.
        let livre = janela::util(unsafe { MonitorFromWindow(self.nativa, MONITOR_DEFAULTTONEAREST) });
        let (a, b) = self.beira.vao(&self.chao);
        let (de, ate) = ((a + b) as f32 / 2.0 - self.metade, (a + b) as f32 / 2.0 + self.metade);
        let encosta = |r: &RECT| {
            let (x, y) = self.beira.vao(r);
            self.beira.encosta(r, &livre, &self.chao) && (x as f32) < ate && y as f32 > de
        };
        let embaixo = self.beira == Lado::Baixo;
        // Com a barra se escondendo sozinha, maximizada e do tamanho do monitor: nao da para separar de tela cheia.
        let certas = if embaixo && !encolhe && livre.bottom < self.chao.bottom {
            let fundo = self.chao.bottom - ((ALTA * MAIOR + piso::MOLDURA) * self.esc).ceil() as i32;
            self.piso.cuidar(abertas, self.nativa, &livre, self.chao.top, fundo, self.esc, self.apertado, Instant::now())
        } else {
            // Quem tinha sido encurtada volta ao fim normal.
            self.piso = Piso::default();
            Vec::new()
        };
        // Quem ja parou, ou vai parar, acima da dock nao esta atras dela nem encosta nela.
        let (longe, perto): (Vec<(isize, RECT)>, Vec<_>) = abertas.iter().filter(|a| !certas.contains(&a.0)).partition(|a| !encosta(&a.1));
        // Encostada na mesma beirada, mas longe da dock: nao aparece no vidro, e guardar a imagem dela seria a toa.
        let longe: Vec<_> = longe.into_iter().filter(|a| embaixo || !self.beira.encosta(&a.1, &livre, &self.chao)).collect();
        let faixa = (self.chao.bottom - livre.bottom) as f32 / self.esc;
        // Embaixo sobra a faixa da barra, e ela encolhe para caber se a janela nao aceitar ser encurtada. Nos outros lados nao sobra nada, e ela se recolhe.
        let dela = if self.beira.em_pe() { RECT { top: de as i32, bottom: ate as i32, ..self.chao } } else { RECT { left: de as i32, right: ate as i32, ..self.chao } };
        let (tomada, coberta) = (!embaixo && !perto.is_empty(), !embaixo && self.metade > 0.0 && casas.cobre(&dela));
        self.suja |= (tomada, coberta) != (self.tomada, self.coberta);
        (self.tomada, self.coberta) = (tomada, coberta);
        let alvo = match (perto.is_empty(), casas.iniciar_em(self.nativa)) {
            _ if !embaixo => fator,
            (false, _) => encolhida(faixa, fator),
            // Entre eles e a area livre o Windows deixa 12 pontos.
            (true, true) => encolhida(faixa + 8.0, fator),
            _ => fator,
        };
        self.suja |= alvo != self.alvo;
        self.alvo = alvo;
        // A dock ja vai sair de cima delas: guardar a imagem prenderia memoria da placa a toa.
        self.suja |= self.atras.seguir(gpu, &self.chao, atras.then_some(&longe[..]), movendo, avisar, msg, dt);
    }
    pub fn receber_janelas(&mut self) {
        self.suja |= self.atras.conferir();
    }
    pub fn papel_novo(&mut self) {
        (self.suja, self.vazio) = (true, false);
        self.atras.papel_novo();
    }
    /// A gota do volume caiu neste x da tela.
    pub fn pingar(&mut self, x: i32) {
        if self.beira != Lado::Baixo {
            return;
        }
        self.toque.pingar((x - self.area.left) as f32, self.teto() as f32 - self.area.top as f32);
    }
    pub fn embaixo(&self) -> bool {
        self.beira == Lado::Baixo
    }
    /// De onde o volume nasce: a beirada de cima do vidro, no tamanho para o qual ela esta indo, ou o fim da tela.
    pub fn teto(&self) -> i32 {
        if self.beira != Lado::Baixo {
            return janela::monitor(unsafe { MonitorFromWindow(self.nativa, MONITOR_DEFAULTTONEAREST) }).bottom;
        }
        self.chao.bottom - ((ALTA - FOLGA) * self.esc * self.alvo).round() as i32
    }
}
impl Drop for Palco {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.vidro);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    fn app(id: &str, janelas: usize) -> App {
        App { id: id.into(), nome: id.into(), fixado: false, janelas: (1..=janelas as isize).collect(), ativo: false, chama: false }
    }
    fn ids(v: &[Item]) -> String {
        v.iter().map(|i| format!("{}{}", i.app.id, if i.saindo { "-" } else { "" })).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn miolo_fica_no_meio_e_nunca_sai_da_tela() {
        let a = RECT { left: 0, top: 1259, right: 2560, bottom: 1440 };
        assert_eq!(miolo(Lado::Baixo, &a, comprimento(16.0, 1.0)), RECT { left: 512, right: 2048, ..a });
        assert_eq!(miolo(Lado::Baixo, &a, comprimento(60.0, 1.3)), a);
        let v = RECT { left: 0, top: 0, right: 400, bottom: 1440 };
        assert_eq!(miolo(Lado::Esquerda, &v, 700.0), RECT { top: 336, bottom: 1104, ..v });
    }
    #[test]
    fn quem_chega_cresce_e_quem_sai_encolhe_no_lugar() {
        let mut v = Vec::new();
        juntar(&mut v, vec![app("a", 1), app("b", 1), app("c", 1)]);
        assert!(v.iter().all(|i| i.peso.x == 1.0));
        juntar(&mut v, vec![app("a", 1), app("c", 1), app("d", 1)]);
        assert_eq!(ids(&v), "a b- c d");
        assert_eq!((v[1].peso.x, v[3].peso.x), (1.0, 0.0));
        // Voltou antes de terminar de sair.
        juntar(&mut v, vec![app("a", 1), app("b", 1), app("c", 1), app("d", 1)]);
        assert_eq!(ids(&v), "a b c d");
        // O primeiro tambem sai do lugar dele.
        juntar(&mut v, vec![app("b", 1), app("c", 1), app("d", 1)]);
        assert_eq!(ids(&v), "a- b c d");
    }
    #[test]
    fn encolhe_para_caber_na_faixa_da_barra() {
        for f in [MENOR, 1.0, MAIOR] {
            assert!((encolhida(48.0, f) * ALTA - 48.0).abs() < 0.01);
            assert_eq!((encolhida(0.0, f), encolhida(200.0, f)), (0.6, f));
        }
        assert_eq!(encolhida(70.0, MENOR), MENOR);
    }
    #[test]
    fn encolhida_cresce_so_um_pouco_mais() {
        for f in [MENOR, 1.0, MAIOR] {
            let p = encolhida(48.0, f);
            assert_eq!(aumento(f, f), ZOOM);
            assert!(aumento(p, f) < 2.0 && aumento(p, f) * p <= ZOOM * f + 0.001);
        }
        // A ponta passa da faixa de 48 que sobra embaixo da janela maximizada.
        let p = encolhida(48.0, 1.0);
        assert!((BAIXO + ICONE * aumento(p, 1.0)) * p > 48.0);
        assert_eq!(aumento(1.0, 0.5), ZOOM);
    }
    #[test]
    fn a_maior_cabe_na_janela_dela() {
        // Do fim da tela para cima: folga, bolinha, icone crescido, e entao o nome ou o pulo.
        let icone = (FOLGA + BAIXO + ICONE * ZOOM) * MAIOR;
        assert!(icone + 10.0 + NOME.1 <= ALTA + ACIMA);
        assert!(icone + 24.0 * MAIOR <= ALTA + ACIMA);
        assert!(icone + 10.0 + NOME_EM_PE <= ALTA + ACIMA_EM_PE);
    }
    #[test]
    fn so_arredonda_quem_vai_ate_a_ponta() {
        let mut px = vec![255u8; 80 * 80 * 4];
        arredondar(&mut px, 80);
        let a = |px: &[u8], x: usize, y: usize| px[(y * 80 + x) * 4 + 3];
        assert_eq!((a(&px, 0, 0), a(&px, 79, 79), a(&px, 40, 0), a(&px, 0, 40), a(&px, 40, 40)), (0, 0, 255, 255, 255));
        let mut px = vec![255u8; 80 * 80 * 4];
        px[3] = 0;
        let antes = px.clone();
        arredondar(&mut px, 80);
        assert_eq!(px, antes);
    }
    #[test]
    fn para_de_pular_quando_a_janela_abre() {
        let mut v = Vec::new();
        juntar(&mut v, vec![app("a", 0)]);
        v[0].pulo = Some((1.0, ESPERA_ABRIR));
        juntar(&mut v, vec![app("a", 1)]);
        assert_eq!(v[0].pulo, Some((1.0, 1.0)));
        let mut quer = app("a", 1);
        quer.chama = true;
        v[0].pulo = None;
        juntar(&mut v, vec![quer]);
        assert!(v[0].pulo.is_some());
        assert!(salto(0.0) == 0.0 && (salto(PULO / 2.0) - 1.0).abs() < 0.001);
    }
}
