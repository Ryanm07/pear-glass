//! O que esta tocando, pelos controles de midia do Windows. O Lume tem preferencia; sem ele, vale o player que estiver tocando.
//! Tudo que espera resposta de outro programa roda aqui, em outra thread.
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::Imaging::*,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Sessao, GlobalSystemMediaTransportControlsSessionManager as Gerente,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Dados, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Estado,
    },
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::*,
};

/// Lado da capa, em pixels.
pub const LADO: u32 = 96;
/// Pausado ha mais tempo que isso sai da barra (menos o Lume, que fica enquanto estiver aberto).
const PAUSADO: Duration = Duration::from_secs(300);
/// Na troca de faixa alguns players ficam um instante sem titulo.
const SEM_TITULO: Duration = Duration::from_millis(2500);

#[derive(Clone, Default, PartialEq)]
pub struct Tocando {
    pub titulo: String,
    pub artista: String,
    pub toca: bool,
    /// Anterior, tocar/pausar, proxima.
    pub pode: [bool; 3],
    pub capa: Option<Arc<Vec<u8>>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Acao {
    Anterior,
    Alternar,
    Proxima,
}

enum Recado {
    Ligar(bool),
    /// Sessao nasceu ou morreu.
    Sessoes,
    /// Titulo ou capa.
    Dados,
    /// Tocou ou pausou.
    Estado,
    Fazer(Acao),
}

type Comum = Arc<Mutex<(u64, Option<Tocando>)>>;

pub struct Musica {
    tx: Sender<Recado>,
    comum: Comum,
    ligada: bool,
}

impl Musica {
    /// `so`: nos testes, olha apenas a sessao com este nome.
    pub fn nova(avisar: HWND, msg: u32, so: Option<String>) -> Self {
        let (tx, rx) = channel();
        let comum = Comum::default();
        let (c, t, h) = (comum.clone(), tx.clone(), avisar.0 as isize);
        thread::spawn(move || {
            trabalhar(rx, t, so, |x| {
                if let Ok(mut m) = c.lock()
                    && m.1 != x
                {
                    *m = (m.0 + 1, x);
                    unsafe {
                        let _ = PostMessageW(Some(HWND(h as *mut _)), msg, WPARAM(0), LPARAM(0));
                    }
                }
            })
        });
        Self { tx, comum, ligada: false }
    }

    pub fn ligar(&mut self, sim: bool) {
        if self.ligada != sim {
            self.ligada = sim;
            let _ = self.tx.send(Recado::Ligar(sim));
        }
    }

    pub fn fazer(&self, a: Acao) {
        let _ = self.tx.send(Recado::Fazer(a));
    }

    /// O estado, so se mudou desde a versao `vista`.
    pub fn novidade(&self, vista: u64) -> Option<(u64, Option<Tocando>)> {
        let m = self.comum.lock().ok()?;
        (m.0 != vista).then(|| m.clone())
    }
}

struct Ouvida {
    s: Sessao,
    nome: String,
    fichas: [Option<i64>; 2],
}
impl Ouvida {
    fn nova(s: Sessao, tx: &Sender<Recado>) -> Self {
        let (a, b) = (tx.clone(), tx.clone());
        let fichas = [
            s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = a.send(Recado::Dados);
                Ok(())
            })).ok(),
            s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = b.send(Recado::Estado);
                Ok(())
            })).ok(),
        ];
        Self { nome: s.SourceAppUserModelId().unwrap_or_default().to_string_lossy(), s, fichas }
    }
    fn toca(&self) -> bool {
        self.s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|e| e == Estado::Playing)
    }
}
impl Drop for Ouvida {
    fn drop(&mut self) {
        if let Some(f) = self.fichas[0] {
            let _ = self.s.RemoveMediaPropertiesChanged(f);
        }
        if let Some(f) = self.fichas[1] {
            let _ = self.s.RemovePlaybackInfoChanged(f);
        }
    }
}

fn do_lume(nome: &str) -> bool {
    let n = nome.to_lowercase();
    n == "lume.player" || n.rsplit('\\').next() == Some("lume.exe")
}

/// Qual sessao mostrar: quem toca ganha, e entre iguais o Lume; pausado so fica quem ja estava ou o Lume.
fn escolher(lista: &[(String, bool)], atual: Option<&str>) -> Option<usize> {
    lista.iter().enumerate()
        .filter(|(_, (n, toca))| *toca || do_lume(n) || atual == Some(n))
        .max_by_key(|(i, (n, toca))| (*toca, do_lume(n), atual == Some(n), std::cmp::Reverse(*i)))
        .map(|(i, _)| i)
}

fn limpo(h: Result<HSTRING>) -> String {
    h.unwrap_or_default().to_string_lossy().chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_owned()
}

/// Capa quadrada em BGRA: cabe pelo lado menor e corta a sobra.
fn capa(d: &Dados) -> Result<Vec<u8>> {
    let f = d.Thumbnail()?.OpenReadAsync()?.join()?;
    let img = BitmapDecoder::CreateAsync(&f)?.join()?;
    let (w, h) = (img.OrientedPixelWidth()?.max(1), img.OrientedPixelHeight()?.max(1));
    let k = LADO as f64 / w.min(h) as f64;
    let (w, h) = (((w as f64 * k).round() as u32).max(LADO), ((h as f64 * k).round() as u32).max(LADO));
    let t = BitmapTransform::new()?;
    t.SetScaledWidth(w)?;
    t.SetScaledHeight(h)?;
    t.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    t.SetBounds(BitmapBounds { X: (w - LADO) / 2, Y: (h - LADO) / 2, Width: LADO, Height: LADO })?;
    let px = img.GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &t,
        ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)?.join()?.DetachPixelData()?;
    if px.len() == (LADO * LADO * 4) as usize { Ok(px.to_vec()) } else { Err(Error::empty()) }
}

fn ler(s: &Sessao, antes: Option<&Tocando>, nova_capa: bool) -> Result<Tocando> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let d = s.TryGetMediaPropertiesAsync()?.join()?;
    let sim = |b: Result<bool>| b.unwrap_or(false);
    let mut t = Tocando {
        titulo: limpo(d.Title()),
        artista: limpo(d.Artist()),
        toca: i.PlaybackStatus()? == Estado::Playing,
        pode: [
            sim(c.IsPreviousEnabled()),
            sim(c.IsPlayPauseToggleEnabled()) || sim(c.IsPlayEnabled()) || sim(c.IsPauseEnabled()),
            sim(c.IsNextEnabled()),
        ],
        capa: None,
    };
    let velha = antes.filter(|a| a.titulo == t.titulo && a.artista == t.artista).and_then(|a| a.capa.clone());
    t.capa = if nova_capa || velha.is_none() { capa(&d).ok().map(Arc::new).or(velha) } else { velha };
    Ok(t)
}

fn mandar(s: &Sessao, a: Acao) {
    let foi = |r: Result<windows_future::IAsyncOperation<bool>>| r.and_then(|x| x.join()).unwrap_or(false);
    match a {
        Acao::Anterior => {
            foi(s.TrySkipPreviousAsync());
        }
        Acao::Proxima => {
            foi(s.TrySkipNextAsync());
        }
        Acao::Alternar => {
            let toca = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|e| e == Estado::Playing);
            if !foi(s.TryTogglePlayPauseAsync()) {
                foi(if toca { s.TryPauseAsync() } else { s.TryPlayAsync() });
            }
        }
    }
}

fn trabalhar(rx: Receiver<Recado>, tx: Sender<Recado>, so: Option<String>, publicar: impl Fn(Option<Tocando>)) {
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut gerente: Option<(Gerente, i64)> = None;
    let mut ouvidas: Vec<Ouvida> = Vec::new();
    let mut ligada = false;
    let mut atual: Option<String> = None;
    let mut mostrada: Option<Tocando> = None;
    let (mut sem_titulo, mut parada): (Option<Instant>, Option<Instant>) = (None, None);
    let mut tentar = 0;
    let mut espera: Option<Duration> = None;
    loop {
        let r = match espera {
            Some(t) => match rx.recv_timeout(t) {
                Ok(r) => Some(r),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            },
            None => match rx.recv() {
                Ok(r) => Some(r),
                Err(_) => return,
            },
        };
        let (mut sessoes, mut dados) = (false, r.is_none());
        match r {
            Some(Recado::Ligar(l)) => {
                ligada = l;
                sessoes = true;
            }
            Some(Recado::Sessoes) => sessoes = true,
            Some(Recado::Dados) => {
                dados = true;
                tentar = 4;
            }
            Some(Recado::Fazer(a)) => {
                if let Some(o) = ouvidas.iter().find(|o| Some(&o.nome) == atual.as_ref()) {
                    mandar(&o.s, a);
                }
            }
            Some(Recado::Estado) | None => {}
        }
        espera = None;
        if !ligada {
            ouvidas.clear();
            if let Some((g, f)) = gerente.take() {
                let _ = g.RemoveSessionsChanged(f);
            }
            (atual, mostrada) = (None, None);
            publicar(None);
            continue;
        }
        if gerente.is_none() {
            let t = tx.clone();
            gerente = Gerente::RequestAsync().and_then(|x| x.join()).and_then(|g| {
                let f = g.SessionsChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = t.send(Recado::Sessoes);
                    Ok(())
                }))?;
                Ok((g, f))
            }).ok();
            sessoes = true;
        }
        let Some((g, _)) = &gerente else {
            espera = Some(Duration::from_secs(5));
            continue;
        };
        if sessoes {
            ouvidas.clear();
            if let Ok(l) = g.GetSessions() {
                ouvidas = (0..l.Size().unwrap_or(0).min(20)).filter_map(|i| l.GetAt(i).ok()).map(|s| Ouvida::nova(s, &tx))
                    .filter(|o| so.as_ref().is_none_or(|n| *n == o.nome)).collect();
            }
        }
        let lista: Vec<_> = ouvidas.iter().map(|o| (o.nome.clone(), o.toca())).collect();
        let Some(i) = escolher(&lista, atual.as_deref()) else {
            (atual, mostrada, parada, sem_titulo) = (None, None, None, None);
            publicar(None);
            continue;
        };
        let trocou = atual.as_ref() != Some(&lista[i].0);
        if trocou {
            atual = Some(lista[i].0.clone());
            (tentar, sem_titulo, parada) = (4, None, None);
        }
        let antes = if trocou { None } else { mostrada.as_ref() };
        let Ok(t) = ler(&ouvidas[i].s, antes, dados) else {
            // Player fechando: a lista nova chega logo.
            espera = Some(Duration::from_secs(1));
            continue;
        };
        if t.titulo.is_empty() {
            let desde = *sem_titulo.get_or_insert_with(Instant::now);
            if desde.elapsed() < SEM_TITULO {
                espera = Some(Duration::from_millis(300));
            } else {
                mostrada = None;
                publicar(None);
            }
            continue;
        }
        sem_titulo = None;
        // A capa as vezes chega depois do titulo.
        if t.capa.is_none() && tentar > 0 {
            tentar -= 1;
            espera = Some(Duration::from_millis(700));
        }
        if t.toca || do_lume(&lista[i].0) {
            parada = None;
        } else {
            let desde = *parada.get_or_insert_with(Instant::now);
            if desde.elapsed() >= PAUSADO {
                (atual, mostrada, parada) = (None, None, None);
                publicar(None);
                continue;
            }
            espera = espera.or(Some(PAUSADO.saturating_sub(desde.elapsed()) + Duration::from_millis(50)));
        }
        mostrada = Some(t);
        publicar(mostrada.clone());
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn escolhe_quem_toca_e_prefere_o_lume() {
        let l = |v: &[(&str, bool)]| v.iter().map(|(n, t)| (n.to_string(), *t)).collect::<Vec<_>>();
        assert_eq!(escolher(&l(&[("Chrome", true), ("Lume.Player", true)]), None), Some(1));
        assert_eq!(escolher(&l(&[("Chrome", true), ("Lume.Player", false)]), Some("Lume.Player")), Some(0));
        assert_eq!(escolher(&l(&[("Chrome", false), ("C:\\x\\Lume.exe", false)]), None), Some(1));
        // Pausado que nunca tocou nao aparece; o que ja estava na barra continua.
        assert_eq!(escolher(&l(&[("Chrome", false)]), None), None);
        assert_eq!(escolher(&l(&[("Spotify", false), ("Chrome", false)]), Some("Chrome")), Some(1));
        assert_eq!(escolher(&[], Some("Chrome")), None);
    }
}
