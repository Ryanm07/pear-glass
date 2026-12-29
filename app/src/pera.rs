/// Icone: pera de vidro `n`x`n`, em BGRA de cima para baixo. Medidas em unidades de 32.
pub fn pera(n: usize) -> Vec<u8> {
    let e = n as f32 / 32.0;
    let corpo = |x: f32, y: f32| {
        let (a, b) = ((x - 15.8).hypot(y - 21.2) - 8.3, (x - 16.8).hypot(y - 10.6) - 3.7);
        // Uniao macia: a cintura da pera.
        let h = (5.5 - (a - b).abs()).max(0.0) / 5.5;
        a.min(b) - h * h * 5.5 * 0.25
    };
    let mut px = Vec::with_capacity(n * n * 4);
    for i in 0..n * n {
        let (x, y) = (((i % n) as f32 + 0.5) / e, ((i / n) as f32 + 0.5) / e);
        let (mut cor, mut alfa) = ([0.0f32; 3], 0.0f32);
        let mut por = |c: [f32; 3], a: f32| {
            for (d, s) in cor.iter_mut().zip(c) {
                *d = *d * (1.0 - a) + s.clamp(0.0, 1.0) * a;
            }
            alfa += (1.0 - alfa) * a;
        };
        let cobre = |d: f32| (0.5 - d * e).clamp(0.0, 1.0);

        let d = corpo(x, y);
        let (gx, gy) = (corpo(x + 0.05, y) - corpo(x - 0.05, y), corpo(x, y + 0.05) - corpo(x, y - 0.05));
        let g = gx.hypot(gy).max(1e-4);
        let (nx, ny) = (gx / g, gy / g);
        let beira = (1.0 + d / 6.5).clamp(0.0, 1.0).powi(2);
        let cima = (-0.55 * nx - 0.84 * ny).clamp(0.0, 1.0);
        let fio = (1.0 - (-d - 0.6).abs() / 0.6).max(0.0) * (0.25 + 0.65 * cima);
        let brilho = 0.75 * (-((x - 12.4) / 1.5).powi(2) - ((y - 16.2) / 3.4).powi(2)).exp();
        let volta = 0.35 * beira * (0.5 * nx + 0.86 * ny).max(0.0);
        let luz = fio + brilho;
        por([0.44 + 0.16 * beira + volta + luz, 0.74 + 0.10 * beira + volta + luz, 0.16 + 0.10 * beira + volta * 0.4 + luz], cobre(d));

        let (cx, cy) = (x - 16.7, y - 7.4);
        let t = ((cx * 1.3 - cy * 4.4) / (1.3 * 1.3 + 4.4 * 4.4)).clamp(0.0, 1.0);
        por([0.45, 0.29, 0.16], cobre((cx - 1.3 * t).hypot(cy + 4.4 * t) - 0.75));

        // Folha: onde dois circulos se cruzam.
        let (fx, fy) = (x - 21.6, y - 4.9);
        let (fx, fy) = (fx * 0.90 - fy * 0.44, fx * 0.44 + fy * 0.90);
        let nervura = 0.2 * (1.0 - fy.abs() * 4.0).max(0.0);
        por([0.36 + nervura, 0.72 + 0.08 * fy + nervura, 0.20 + nervura], cobre(fx.hypot(fy - 3.2).max(fx.hypot(fy + 3.2)) - 5.1));
        // Windows espera a cor cheia, sem multiplicar pela cobertura.
        let k = if alfa > 0.0 { 255.0 / alfa } else { 0.0 };
        px.extend([cor[2] * k, cor[1] * k, cor[0] * k, alfa * 255.0].map(|v| v as u8));
    }
    px
}
