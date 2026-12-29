//! Se o Windows cair varias vezes seguidas com o vidro ligado, a culpa pode ser nossa: para em vez de insistir.
use std::time::{Duration, Instant};

pub struct Freio {
    quedas: Vec<Instant>,
    limite: usize,
    janela: Duration,
}
impl Freio {
    pub fn novo(limite: usize, janela: Duration) -> Self {
        Self { quedas: Vec::new(), limite, janela }
    }
    /// Continua a conta de outra copia do programa.
    pub fn com(mut self, quedas: Vec<Instant>) -> Self {
        self.quedas = quedas;
        self
    }
    /// Ha quanto tempo foi cada queda que ainda conta.
    pub fn idades(&self, agora: Instant) -> Vec<Duration> {
        self.quedas.iter().map(|t| agora.saturating_duration_since(*t)).collect()
    }
    /// Anota uma queda. `true` = chega, e hora de parar.
    pub fn caiu(&mut self, agora: Instant) -> bool {
        self.quedas.retain(|t| agora - *t < self.janela);
        self.quedas.push(agora);
        self.quedas.len() >= self.limite
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_para_com_quedas_seguidas() {
        let (t, s) = (Instant::now(), Duration::from_secs);
        let mut f = Freio::novo(3, s(90));
        assert_eq!([0, 40, 80].map(|x| f.caiu(t + s(x))), [false, false, true]);
        // Trocando de copia a cada queda, a conta continua.
        let (mut f, mut parou) = (Freio::novo(3, s(90)), Vec::new());
        for x in [0, 40, 80] {
            parou.push(f.caiu(t + s(x)));
            let idades = f.idades(t + s(x));
            f = Freio::novo(3, s(90)).com(idades.iter().map(|d| t + s(x) - *d).collect());
        }
        assert_eq!(parou, [false, false, true]);
        // Reiniciar o Explorer de vez em quando nao conta.
        let mut f = Freio::novo(3, s(90));
        assert_eq!([0, 60, 120, 180].map(|x| f.caiu(t + s(x))), [false; 4]);
    }
}
