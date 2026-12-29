//! O que o usuario escolheu. Fica em `config.txt`, uma linha por ajuste.
use crate::{dock::lado::{LADOS, Lado}, linguas::LINGUAS, tap};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ajustes {
    /// Vidro no Windows: barra, volume, Iniciar, paineis, menus e pastas. Desligado, tudo isso fica original e a dock, se houver, continua.
    pub vidro: bool,
    /// 0 = fosco, 1 = cristal.
    pub transparencia: f32,
    /// 0 = borda reta, 1 = entorta muito.
    pub borda: f32,
    pub brilho: f32,
    /// 0 = apagada, 1 = muito viva.
    pub cor: f32,
    /// 0 = so a beirada entorta, 1 = o vidro inteiro.
    pub profundidade: f32,
    /// Cor do vidro: quanto tinge (0 = sem cor), o angulo na roda e a distancia do meio.
    pub tinta: f32,
    pub matiz: f32,
    pub viveza: f32,
    /// Transparencia so do menu Iniciar: 0 = fosco, 1 = cristal.
    pub iniciar: f32,
    pub ilhas: bool,
    /// Mostra no vidro as janelas que passam atras da barra.
    pub janelas: bool,
    /// Vidro no calendario, internet, teclado e icones escondidos.
    pub paineis: bool,
    /// Ilha com a musica que esta tocando.
    pub musica: bool,
    pub ao_vivo: bool,
    /// Dock propria, estilo Mac. De fabrica fica so a barra do Windows.
    pub dock: bool,
    /// O mesmo, nos outros monitores.
    pub dock2: bool,
    /// Lupa da busca na dock.
    pub lupa: bool,
    /// Idioma do teclado na dock. So aparece para quem tem mais de um.
    pub idioma: bool,
    /// Em que beirada da tela a dock fica.
    pub lado: Lado,
    /// Tamanho da dock no controle, de 0 a 1. Veja `fator`.
    pub tamanho: f32,
    /// Com uma janela maximizada a dock encolhe para caber embaixo dela. Desligado, a janela e que para acima da dock.
    pub encolhe: bool,
    /// Vidro fosco nas janelas de pasta. De fabrica nao: muita gente trabalha nelas o dia todo.
    pub pastas: bool,
    /// 0 = mais transparente, 1 = quase fechado. So das pastas.
    pub fosco_pasta: f32,
    /// Vidro fosco na janela de Configuracoes do Windows, com o fosco das pastas. De fabrica nao, pelo mesmo motivo.
    pub configuracoes: bool,
    /// A luz e a lente que seguem o mouse no vidro e nas pastas.
    pub luz: bool,
    /// Efeito genio ao minimizar para a dock e voltar. De fabrica nao.
    pub genio: bool,
    /// 0 = a do Windows; de 1 em diante, a ordem de `linguas::LINGUAS`.
    pub lingua: u8,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self { vidro: true, transparencia: 0.65, borda: 0.5, brilho: 0.5, cor: 0.6, profundidade: 0.7, tinta: 0.0, matiz: 0.6, viveza: 0.8, iniciar: 0.3, ilhas: true, janelas: true, paineis: true, musica: true, ao_vivo: true, dock: false, dock2: false, lupa: true, idioma: true, lado: Lado::Baixo, tamanho: 0.5, encolhe: false, pastas: false, fosco_pasta: 0.6, configuracoes: false, luz: true, genio: false, lingua: 0 }
    }
}

impl Ajustes {
    pub fn ler() -> Self {
        Self::interpretar(&std::fs::read_to_string(tap::pasta().join("config.txt")).unwrap_or_default())
    }

    /// Linha estranha ou valor invalido vira o padrao daquele ajuste.
    fn interpretar(texto: &str) -> Self {
        let mut a = Self::default();
        for (nome, valor) in texto.lines().filter_map(|l| l.split_once('=')) {
            let Ok(v) = valor.trim().parse::<f32>() else { continue };
            if !v.is_finite() {
                continue;
            }
            // Este e a lingua nao vao de 0 a 1.
            if nome.trim() == "posicao" {
                a.lado = LADOS.get(v.max(0.0) as usize).copied().unwrap_or_default();
                continue;
            }
            if nome.trim() == "lingua" {
                a.lingua = if (0.0..=LINGUAS.len() as f32).contains(&v) { v as u8 } else { 0 };
                continue;
            }
            let v = v.clamp(0.0, 1.0);
            match nome.trim() {
                "vidro" => a.vidro = v > 0.5,
                "transparencia" => a.transparencia = v,
                "borda" => a.borda = v,
                "brilho" => a.brilho = v,
                "cor" => a.cor = v,
                "profundidade" => a.profundidade = v,
                "tinta" => a.tinta = v,
                "matiz" => a.matiz = v,
                "viveza" => a.viveza = v,
                "iniciar" => a.iniciar = v,
                "ilhas" => a.ilhas = v > 0.5,
                "janelas" => a.janelas = v > 0.5,
                "paineis" => a.paineis = v > 0.5,
                "musica" => a.musica = v > 0.5,
                "ao_vivo" => a.ao_vivo = v > 0.5,
                "dock" => a.dock = v > 0.5,
                "dock2" => a.dock2 = v > 0.5,
                "lupa" => a.lupa = v > 0.5,
                "idioma" => a.idioma = v > 0.5,
                "tamanho" => a.tamanho = v,
                "encolhe" => a.encolhe = v > 0.5,
                "pastas" => a.pastas = v > 0.5,
                "fosco_pasta" => a.fosco_pasta = v,
                "configuracoes" => a.configuracoes = v > 0.5,
                "luz" => a.luz = v > 0.5,
                "genio" => a.genio = v > 0.5,
                _ => {}
            }
        }
        a
    }

    fn escrever(&self) -> String {
        format!(
            "vidro={}\ntransparencia={:.2}\nborda={:.2}\nbrilho={:.2}\ncor={:.2}\nprofundidade={:.2}\ntinta={:.2}\nmatiz={:.3}\nviveza={:.2}\niniciar={:.2}\nilhas={}\njanelas={}\npaineis={}\nmusica={}\nao_vivo={}\ndock={}\ndock2={}\nlupa={}\nposicao={}\ntamanho={:.2}\nencolhe={}\nidioma={}\npastas={}\nfosco_pasta={:.2}\nconfiguracoes={}\nluz={}\ngenio={}\nlingua={}\n",
            self.vidro as u8, self.transparencia, self.borda, self.brilho, self.cor, self.profundidade, self.tinta, self.matiz, self.viveza, self.iniciar, self.ilhas as u8, self.janelas as u8, self.paineis as u8, self.musica as u8, self.ao_vivo as u8, self.dock as u8, self.dock2 as u8, self.lupa as u8, self.lado as u8, self.tamanho, self.encolhe as u8, self.idioma as u8, self.pastas as u8, self.fosco_pasta, self.configuracoes as u8, self.luz as u8, self.genio as u8, self.lingua
        )
    }

    pub fn gravar(&self) -> std::io::Result<()> {
        tap::gravar(&tap::pasta().join("config.txt"), self.escrever().as_bytes())
    }

    /// Ha dock em algum monitor? `outra` = ha mais de um.
    pub fn alguma_dock(&self, outra: bool) -> bool {
        self.dock || self.dock2 && outra
    }
    /// Quantas vezes o tamanho normal a dock tem.
    pub fn fator(&self) -> f32 {
        crate::dock::MENOR + (crate::dock::MAIOR - crate::dock::MENOR) * self.tamanho
    }

    /// Como o shader recebe. `raio` 0 quer dizer pilula.
    pub fn vetor(&self, raio: f32) -> [f32; 4] {
        [self.transparencia, self.borda, self.brilho, raio]
    }

    /// A cor da roda em vermelho, verde e azul, de 0 a 1.
    pub fn rgb(&self) -> [f32; 3] {
        [0.0, 2.0, 1.0].map(|d: f32| {
            let puro = (((self.matiz + d / 3.0).fract() * 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
            1.0 + (puro - 1.0) * self.viveza
        })
    }

    pub fn tinta(&self) -> [f32; 4] {
        let [r, g, b] = self.rgb();
        [r, g, b, self.tinta]
    }

    pub fn vetor2(&self) -> [f32; 4] {
        [self.cor, self.profundidade, 0.0, 0.0]
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn grava_e_le_igual() {
        let a = Ajustes { vidro: false, transparencia: 0.2, borda: 0.9, brilho: 0.0, cor: 0.1, profundidade: 1.0, tinta: 0.4, matiz: 0.125, viveza: 0.7, iniciar: 0.9, ilhas: false, janelas: false, paineis: false, musica: false, ao_vivo: false, dock: true, dock2: true, lupa: false, idioma: false, lado: Lado::Baixo, tamanho: 0.8, encolhe: true, pastas: true, fosco_pasta: 0.35, configuracoes: true, luz: false, genio: true, lingua: 5 };
        for lado in LADOS {
            let a = Ajustes { lado, ..a };
            assert_eq!(Ajustes::interpretar(&a.escrever()), a);
        }
        assert_eq!(Ajustes::interpretar("posicao=7\n").lado, Lado::Baixo);
    }
    #[test]
    fn config_da_versao_anterior() {
        let a = Ajustes::interpretar("ao_vivo=0\n");
        assert_eq!(a, Ajustes { ao_vivo: false, ..Default::default() });
        // Quem ja usava a dock continua com ela do mesmo tamanho.
        assert!((a.fator() - 1.0).abs() < 1e-6);
    }
    #[test]
    fn roda_de_cores() {
        let cor = |matiz, viveza| Ajustes { matiz, viveza, ..Default::default() }.rgb().map(|v| (v * 255.0).round() as u8);
        assert_eq!(cor(0.0, 1.0), [255, 0, 0]);
        assert_eq!(cor(1.0 / 3.0, 1.0), [0, 255, 0]);
        assert_eq!(cor(2.0 / 3.0, 1.0), [0, 0, 255]);
        assert_eq!(cor(0.4, 0.0), [255; 3]);
    }
    #[test]
    fn lixo_nao_quebra() {
        let a = Ajustes::interpretar("transparencia=9\nborda=NaN\nbrilho=abc\n\nxx\n");
        assert_eq!(a, Ajustes { transparencia: 1.0, ..Default::default() });
    }
}
