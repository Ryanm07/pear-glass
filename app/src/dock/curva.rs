//! A conta dos icones que crescem perto do ponteiro.
//! Tudo sai da dock em repouso: usar os lugares ja aumentados faria a dock tremer.

#[derive(Clone, Copy)]
pub struct Medidas {
    /// Lado do icone em repouso e o vao entre dois.
    pub icone: f32,
    pub vao: f32,
    /// Quantas vezes o icone cresce bem embaixo do ponteiro.
    pub zoom: f32,
    /// Ate onde o ponteiro faz efeito, para cada lado.
    pub alcance: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Lugar {
    pub centro: f32,
    pub lado: f32,
}

/// A fileira inteira num instante, com o zero no meio dela em repouso.
pub struct Fileira {
    pub lugares: Vec<Lugar>,
    /// Comeco e fim, com meio vao de folga em cada ponta.
    pub pontas: (f32, f32),
    /// Onde cada um comeca em repouso, e o fim do ultimo.
    cortes: Vec<f32>,
}

impl Medidas {
    pub fn passo(&self) -> f32 {
        self.icone + self.vao
    }
    /// Quanto o ponto a esta distancia do ponteiro se afasta dele alem do normal: a soma do aumento ate la,
    /// com o aumento em forma de sino (cosseno).
    fn empurra(&self, d: f32, forca: f32) -> f32 {
        let a = d.clamp(-self.alcance, self.alcance);
        let pi = std::f32::consts::PI;
        (self.zoom - 1.0) * forca * 0.5 * (a + self.alcance / pi * (pi * a / self.alcance).sin())
    }
}

/// `pesos`: 1 = icone inteiro, 0 = ainda nao entrou (ou ja saiu). O ponto embaixo do ponteiro nao sai do lugar.
/// `forca` de 0 a 1 = quanto do aumento ja entrou. `cresce(n)`: os outros so andam para o lado, sem mudar de tamanho.
pub fn fileira(pesos: &[f32], cresce: impl Fn(usize) -> bool, m: &Medidas, ponteiro: f32, forca: f32) -> Fileira {
    let meio = pesos.iter().sum::<f32>() * m.passo() / 2.0;
    let mut cortes = vec![-meio];
    for p in pesos {
        cortes.push(cortes[cortes.len() - 1] + p * m.passo());
    }
    let p = ponteiro.clamp(-meio, meio);
    // Soma o aumento pedaco por pedaco, do ponteiro (que nao anda) ate o ponto pedido.
    let vai = |x: f32| {
        let (de, ate) = (x.min(p), x.max(p));
        let soma: f32 = cortes.windows(2).enumerate().filter(|(n, _)| cresce(*n)).map(|(_, c)| {
            let (a, b) = (c[0].max(de), c[1].min(ate));
            if b > a { m.empurra(b - p, forca) - m.empurra(a - p, forca) } else { 0.0 }
        }).sum();
        if x < p { x - soma } else { x + soma }
    };
    let lugares = cortes.windows(2).map(|c| {
        let (a, b) = (vai(c[0]), vai(c[1]));
        // O vao cresce junto, na mesma proporcao.
        Lugar { centro: (a + b) / 2.0, lado: (b - a) * m.icone / m.passo() }
    }).collect();
    Fileira { lugares, pontas: (vai(-meio), vai(meio)), cortes }
}

impl Fileira {
    /// O icone embaixo do ponteiro. Como o ponto dele nao anda, basta olhar a dock em repouso.
    pub fn embaixo(&self, ponteiro: f32) -> Option<usize> {
        self.cortes.windows(2).position(|c| ponteiro >= c[0] && ponteiro < c[1])
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    const M: Medidas = Medidas { icone: 50.0, vao: 8.0, zoom: 1.8, alcance: 150.0 };

    #[test]
    fn em_repouso_fica_reta_e_no_meio() {
        let v = fileira(&[1.0; 3], |_| true, &M, 20.0, 0.0).lugares;
        assert_eq!(v.iter().map(|l| l.centro.round()).collect::<Vec<_>>(), [-58.0, 0.0, 58.0]);
        assert!(v.iter().all(|l| (l.lado - 50.0).abs() < 0.01));
    }
    #[test]
    fn nunca_se_encostam_nem_pulam() {
        let mut antes: Option<Vec<Lugar>> = None;
        for q in -2400..=2400 {
            let v = fileira(&[1.0; 9], |_| true, &M, q as f32 / 8.0, 1.0).lugares;
            for d in v.windows(2) {
                assert!(d[1].centro - d[1].lado / 2.0 > d[0].centro + d[0].lado / 2.0 + M.vao * 0.5);
            }
            assert!(v.iter().all(|l| l.lado >= 49.99 && l.lado <= 90.01));
            if let Some(a) = antes {
                assert!(v.iter().zip(&a).all(|(x, y)| (x.centro - y.centro).abs() < 0.2 && (x.lado - y.lado).abs() < 0.2));
            }
            antes = Some(v);
        }
    }
    #[test]
    fn quem_esta_embaixo_do_ponteiro_continua_embaixo() {
        for q in -260..=260 {
            let p = q as f32;
            let f = fileira(&[1.0; 9], |_| true, &M, p, 1.0);
            let l = f.lugares[f.embaixo(p).unwrap()];
            assert!((p - l.centro).abs() <= l.lado / 2.0 * M.passo() / M.icone + 0.5, "{p}");
        }
        let f = fileira(&[1.0; 9], |_| true, &M, 262.0, 1.0);
        assert_eq!(f.embaixo(262.0), None);
        assert_eq!(fileira(&[], |_| true, &M, 0.0, 1.0).embaixo(0.0), None);
    }
    #[test]
    fn plaquinha_nao_cresce_e_os_vizinhos_continuam() {
        for q in -260..=260 {
            let p = q as f32;
            let f = fileira(&[1.0; 9], |n| n < 6, &M, p, 1.0);
            assert!(f.lugares[6..].iter().all(|l| (l.lado - 50.0).abs() < 0.01), "{p}");
            assert!(f.lugares.windows(2).all(|d| d[1].centro - d[1].lado / 2.0 > d[0].centro + d[0].lado / 2.0 + M.vao * 0.5));
            let l = f.lugares[f.embaixo(p).unwrap()];
            assert!((p - l.centro).abs() <= l.lado / 2.0 * M.passo() / M.icone + 0.5, "{p}");
        }
        assert!(fileira(&[1.0; 9], |n| n < 6, &M, 80.0, 1.0).lugares[5].lado > 70.0);
    }
    #[test]
    fn pontas_acompanham_os_icones() {
        let f = fileira(&[1.0; 5], |_| true, &M, 30.0, 1.0);
        let v = &f.lugares;
        assert!(f.pontas.0 < v[0].centro - v[0].lado / 2.0 && f.pontas.1 > v[4].centro + v[4].lado / 2.0);
        assert!(f.pontas.1 - f.pontas.0 > 5.0 * 58.0);
    }
    #[test]
    fn quem_entra_abre_espaco_aos_poucos() {
        let largura = |x: f32| { let f = fileira(&[1.0, x, 1.0], |_| true, &M, 0.0, 0.0); f.pontas.1 - f.pontas.0 };
        assert!((largura(0.0) - 116.0).abs() < 0.01 && (largura(0.5) - 145.0).abs() < 0.01 && (largura(1.0) - 174.0).abs() < 0.01);
        assert_eq!(fileira(&[1.0, 0.0, 1.0], |_| true, &M, 0.0, 1.0).lugares[1].lado, 0.0);
    }
}
