// =============================================================================
// EH3D-PHOENIX-CNC - src/partprobe.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Finding the centre and the size of a part with the probe: a boss (a block or a round stud, touched from outside) or a bore (a pocket or
//! a hole, touched from inside), rectangular or round. **It only runs against the simulated part of this module** (`--part-probe`): no
//! line of it is ever sent to a controller, it is off unless the motion file says `part_probe = on`, and the cycle does not start without
//! the confirmation. It does not set any zero.
//!
//! Every move is relative and one axis at a time. The moves that position the head are `G38.3`, which stop on a contact: a contact where
//! none was expected ends the cycle. The touches are `G38.2`. A size that differs from the nominal one by more than the clearance is not
//! believed. It needs nothing but the standard library.

/// What is probed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Boss,
    Bore,
    RoundBoss,
    RoundBore,
}

impl Shape {
    pub const ALL: [Shape; 4] = [Shape::Boss, Shape::Bore, Shape::RoundBoss, Shape::RoundBore];

    pub fn key(self) -> &'static str {
        match self {
            Shape::Boss => "boss",
            Shape::Bore => "bore",
            Shape::RoundBoss => "round_boss",
            Shape::RoundBore => "round_bore",
        }
    }

    pub fn from_key(key: &str) -> Option<Shape> {
        Shape::ALL
            .into_iter()
            .find(|s| key.trim().eq_ignore_ascii_case(s.key()))
    }

    fn inside(self) -> bool {
        matches!(self, Shape::Bore | Shape::RoundBore)
    }

    fn round(self) -> bool {
        matches!(self, Shape::RoundBoss | Shape::RoundBore)
    }
}

/// The `part_probe*` keys of the motion file. The `sim_*` ones place and size the simulated part against the nominal one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartProbeCfg {
    pub enabled: bool,
    pub shape: Shape,
    /// The nominal size in X (the diameter of a round part).
    pub width_mm: f64,
    /// The nominal size in Y (not used for a round part).
    pub height_mm: f64,
    /// The diameter of the tip of the probe.
    pub tip_mm: f64,
    /// The room left around the nominal part, and above a boss where the cycle starts.
    pub clearance_mm: f64,
    /// How far below the top of a boss it is touched.
    pub depth_mm: f64,
    pub feed_mm_min: f64,
    pub sim_offset_x_mm: f64,
    pub sim_offset_y_mm: f64,
    /// What the simulated part measures over the nominal one, in both directions.
    pub sim_oversize_mm: f64,
}

impl Default for PartProbeCfg {
    fn default() -> Self {
        PartProbeCfg {
            enabled: false,
            shape: Shape::Boss,
            width_mm: 40.0,
            height_mm: 30.0,
            tip_mm: 2.0,
            clearance_mm: 5.0,
            depth_mm: 4.0,
            feed_mm_min: 50.0,
            sim_offset_x_mm: 1.2,
            sim_offset_y_mm: -0.8,
            sim_oversize_mm: 0.0,
        }
    }
}

/// Why there is no result.
#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// `part_probe` is not on.
    Off,
    /// The operator has not confirmed that the head is where the cycle starts.
    NotConfirmed,
    /// The numbers cannot be used.
    Numbers,
    /// A contact where the head was only being positioned.
    Unexpected,
    /// A touch found nothing.
    NoContact,
    /// The measured size is too far from the nominal one.
    Size(f64),
    /// The controller refused a line.
    Line(String),
}

impl Fail {
    /// The sentence for the failure in the language (English for a language outside the eight).
    pub fn text(&self, lang: &str) -> String {
        let t: [&str; 8] = match self {
            Fail::Off => [
                "the part probe is off: set part_probe = on in the motion file",
                "el sondeo de pieza está apagado: ponga part_probe = on en el archivo de movimiento",
                "das Antasten des Werkstücks ist aus: part_probe = on in der Bewegungsdatei setzen",
                "le palpage de pièce est désactivé : mettez part_probe = on dans le fichier de mouvement",
                "la tastatura del pezzo è disattivata: impostare part_probe = on nel file di movimento",
                "ワークのプローブはオフです。モーションファイルで part_probe = on にしてください",
                "工件探测已关闭：请在运动文件中设置 part_probe = on",
                "a sondagem de peça está desligada: defina part_probe = on no ficheiro de movimento",
            ],
            Fail::NotConfirmed => [
                "the start of the cycle was not confirmed",
                "no se confirmó el inicio del ciclo",
                "der Start des Zyklus wurde nicht bestätigt",
                "le départ du cycle n'a pas été confirmé",
                "l'avvio del ciclo non è stato confermato",
                "サイクルの開始が確認されていません",
                "尚未确认循环的起始位置",
                "o início do ciclo não foi confirmado",
            ],
            Fail::Numbers => [
                "the sizes of the part probe cannot be used (the tip must fit and every number must be above zero)",
                "las medidas del sondeo de pieza no sirven (la punta debe caber y todos los números ser mayores que cero)",
                "die Maße für das Antasten sind unbrauchbar (die Tastkugel muss passen und jede Zahl über null sein)",
                "les cotes du palpage sont inutilisables (la pointe doit passer et chaque nombre être supérieur à zéro)",
                "le misure della tastatura non sono utilizzabili (la punta deve entrare e ogni numero essere maggiore di zero)",
                "ワークのプローブの寸法が使えません（先端が入り、すべての数値が 0 より大きい必要があります）",
                "工件探测的尺寸无法使用（测头必须放得下，所有数值都要大于零）",
                "as medidas da sondagem de peça não servem (a ponta tem de caber e todos os números ser maiores que zero)",
            ],
            Fail::Unexpected => [
                "the probe touched something while the head was only being positioned: the cycle stopped",
                "la sonda tocó algo cuando el cabezal solo se estaba colocando: el ciclo se detuvo",
                "der Taster berührte etwas, während der Kopf nur positioniert wurde: der Zyklus wurde angehalten",
                "la sonde a touché quelque chose pendant un simple positionnement : le cycle est arrêté",
                "la sonda ha toccato qualcosa mentre la testa si stava solo posizionando: il ciclo si è fermato",
                "位置決め中にプローブが何かに触れたため、サイクルを停止しました",
                "刀头仅在定位时测头碰到了东西：循环已停止",
                "a sonda tocou em algo quando a cabeça estava apenas a posicionar-se: o ciclo parou",
            ],
            Fail::NoContact => [
                "a touch found nothing within the travel",
                "un palpado no encontró nada dentro del recorrido",
                "eine Antastung fand innerhalb des Weges nichts",
                "un palpage n'a rien trouvé dans la course",
                "una tastata non ha trovato nulla entro la corsa",
                "移動範囲内で接触がありませんでした",
                "在行程内没有碰到任何东西",
                "um toque não encontrou nada dentro do curso",
            ],
            Fail::Size(_) => [
                "the measured size {0} mm is too far from the nominal one",
                "la medida obtenida de {0} mm está demasiado lejos de la nominal",
                "das gemessene Maß {0} mm weicht zu weit vom Nennmaß ab",
                "la cote mesurée {0} mm est trop éloignée de la cote nominale",
                "la misura rilevata di {0} mm è troppo lontana da quella nominale",
                "測定寸法 {0} mm は公称寸法から離れすぎています",
                "测得的尺寸 {0} mm 与标称值相差太大",
                "a medida obtida de {0} mm está demasiado longe da nominal",
            ],
            Fail::Line(why) => return why.clone(),
        };
        let s = t[lang_index(lang)];
        match self {
            Fail::Size(v) => s.replace("{0}", &num(*v)),
            _ => s.to_string(),
        }
    }
}

fn lang_index(lang: &str) -> usize {
    ["en", "es", "de", "fr", "it", "ja", "zh", "pt"]
        .iter()
        .position(|l| *l == lang)
        .unwrap_or(0)
}

/// A number with up to three decimals and no trailing zeros.
pub fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// What the cycle needs from the machine.
pub trait PartIo {
    /// Sends a line and waits for it to be taken.
    fn send(&mut self, line: &str) -> Result<(), String>;
    /// Where the head is, mm.
    fn position(&mut self) -> Result<[f64; 3], String>;
}

/// What was found, in mm, against the place where the cycle started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    pub centre_x: f64,
    pub centre_y: f64,
    pub width: f64,
    /// Equal to `width` for a round part.
    pub height: f64,
}

/// What is wrong with the numbers.
pub fn check(cfg: &PartProbeCfg) -> Result<(), Fail> {
    let positive = [
        cfg.width_mm,
        cfg.height_mm,
        cfg.tip_mm,
        cfg.clearance_mm,
        cfg.depth_mm,
        cfg.feed_mm_min,
    ];
    if positive.iter().any(|v| !(v.is_finite() && *v > 0.0)) {
        return Err(Fail::Numbers);
    }
    let narrow = if cfg.shape.round() {
        cfg.width_mm
    } else {
        cfg.width_mm.min(cfg.height_mm)
    };
    if cfg.shape.inside() && cfg.tip_mm >= narrow {
        return Err(Fail::Numbers);
    }
    Ok(())
}

const AXIS: [char; 3] = ['X', 'Y', 'Z'];

/// A move of one axis that stops on a contact; a contact ends the cycle.
fn place(io: &mut dyn PartIo, cfg: &PartProbeCfg, axis: usize, by: f64) -> Result<(), Fail> {
    if by.abs() < 0.001 {
        return Ok(());
    }
    let before = io.position().map_err(Fail::Line)?[axis];
    io.send(&format!(
        "G38.3 {}{} F{}",
        AXIS[axis],
        num(by),
        num(cfg.feed_mm_min * 4.0)
    ))
    .map_err(Fail::Line)?;
    let after = io.position().map_err(Fail::Line)?[axis];
    if (after - before - by).abs() > 0.01 {
        return Err(Fail::Unexpected);
    }
    Ok(())
}

/// A touch along one axis; says where the head stood at the contact.
fn touch(io: &mut dyn PartIo, cfg: &PartProbeCfg, axis: usize, by: f64) -> Result<f64, Fail> {
    io.send(&format!(
        "G38.2 {}{} F{}",
        AXIS[axis],
        num(by),
        num(cfg.feed_mm_min)
    ))
    .map_err(|_| Fail::NoContact)?;
    Ok(io.position().map_err(Fail::Line)?[axis])
}

/// Touches both sides of the part along one axis and goes to the middle. Returns the middle and the size.
fn across(
    io: &mut dyn PartIo,
    cfg: &PartProbeCfg,
    axis: usize,
    nominal: f64,
) -> Result<(f64, f64), Fail> {
    let start = io.position().map_err(Fail::Line)?[axis];
    let half = nominal / 2.0;
    let mut at = [0.0; 2];
    for (k, side) in [-1.0, 1.0].into_iter().enumerate() {
        if cfg.shape.inside() {
            at[k] = touch(io, cfg, axis, side * (half + cfg.clearance_mm))?;
        } else {
            let down = cfg.clearance_mm + cfg.depth_mm;
            place(io, cfg, axis, side * (half + cfg.clearance_mm))?;
            place(io, cfg, 2, -down)?;
            at[k] = touch(io, cfg, axis, -side * 2.0 * cfg.clearance_mm)?;
            // one millimetre off the part before going up
            place(io, cfg, axis, side)?;
            place(io, cfg, 2, down)?;
        }
        let here = io.position().map_err(Fail::Line)?[axis];
        place(io, cfg, axis, start - here)?;
    }
    let tip = if cfg.shape.inside() {
        cfg.tip_mm
    } else {
        -cfg.tip_mm
    };
    let size = at[1] - at[0] + tip;
    let middle = (at[0] + at[1]) / 2.0;
    place(io, cfg, axis, middle - start)?;
    Ok((middle, size))
}

fn believe(size: f64, nominal: f64, cfg: &PartProbeCfg) -> Result<(), Fail> {
    if (size - nominal).abs() > cfg.clearance_mm {
        return Err(Fail::Size(size));
    }
    Ok(())
}

fn cycle(io: &mut dyn PartIo, cfg: &PartProbeCfg) -> Result<Found, Fail> {
    let from = io.position().map_err(Fail::Line)?;
    let height = if cfg.shape.round() {
        cfg.width_mm
    } else {
        cfg.height_mm
    };
    let (mut x, mut width) = across(io, cfg, 0, cfg.width_mm)?;
    let (y, tall) = across(io, cfg, 1, height)?;
    // the first pass in X of a round part measures a chord: it is measured again through the centre
    if cfg.shape.round() {
        (x, width) = across(io, cfg, 0, cfg.width_mm)?;
    }
    believe(width, cfg.width_mm, cfg)?;
    believe(tall, height, cfg)?;
    Ok(Found {
        centre_x: x - from[0],
        centre_y: y - from[1],
        width,
        height: tall,
    })
}

/// Probes the part. The head starts over the approximate centre of a boss (the tip `clearance_mm` above its top) or at the approximate
/// centre of a bore, at the depth of the touches. It ends over the centre found. After a failure the distances are put back to absolute
/// (`G90`) and the head is left where it is.
pub fn run(io: &mut dyn PartIo, cfg: &PartProbeCfg, confirmed: bool) -> Result<Found, Fail> {
    if !cfg.enabled {
        return Err(Fail::Off);
    }
    check(cfg)?;
    if !confirmed {
        return Err(Fail::NotConfirmed);
    }
    io.send("G21").map_err(Fail::Line)?;
    io.send("G91").map_err(Fail::Line)?;
    let found = cycle(io, cfg);
    let back = io.send("G90").map_err(Fail::Line);
    let found = found?;
    back?;
    Ok(found)
}

/// The simulated part and the head over it: the nominal part moved and grown by the `sim_*` keys, its top at Z 0. It takes `G21`, `G90`,
/// `G91` and one axis per `G38.2` or `G38.3` line, and keeps every line it took.
#[derive(Debug)]
pub struct SimPart {
    cfg: PartProbeCfg,
    at: [f64; 3],
    pub lines: Vec<String>,
}

/// The step of the march of the simulated tip; the contact is then narrowed by halves.
const STEP: f64 = 0.05;
/// The longest move the simulator follows.
const REACH: f64 = 100_000.0;

impl SimPart {
    pub fn new(cfg: PartProbeCfg) -> SimPart {
        let z = if cfg.shape.inside() {
            -cfg.depth_mm
        } else {
            cfg.clearance_mm
        };
        SimPart {
            cfg,
            at: [0.0, 0.0, z],
            lines: Vec::new(),
        }
    }

    /// Whether the tip at `p` is in the material.
    fn hits(&self, p: [f64; 3]) -> bool {
        if p[2] >= 0.0 {
            return false;
        }
        let c = &self.cfg;
        let r = c.tip_mm / 2.0;
        let dx = p[0] - c.sim_offset_x_mm;
        let dy = p[1] - c.sim_offset_y_mm;
        let w = (c.width_mm + c.sim_oversize_mm) / 2.0;
        let h = (c.height_mm + c.sim_oversize_mm) / 2.0;
        match c.shape {
            Shape::Boss => (dx.abs() - w).max(0.0).hypot((dy.abs() - h).max(0.0)) < r,
            Shape::Bore => dx.abs() + r > w || dy.abs() + r > h,
            Shape::RoundBoss => dx.hypot(dy) < w + r,
            Shape::RoundBore => dx.hypot(dy) + r > w,
        }
    }

    /// Moves along one axis until the end or the contact; says whether it touched.
    fn travel(&mut self, axis: usize, by: f64) -> bool {
        let from = self.at;
        let point = |d: f64| {
            let mut p = from;
            p[axis] += d * by.signum();
            p
        };
        let length = by.abs();
        let mut free = 0.0;
        while free < length {
            let next = (free + STEP).min(length);
            if self.hits(point(next)) {
                let mut blocked = next;
                for _ in 0..40 {
                    let mid = (free + blocked) / 2.0;
                    if self.hits(point(mid)) {
                        blocked = mid;
                    } else {
                        free = mid;
                    }
                }
                self.at = point(free);
                return true;
            }
            free = next;
        }
        self.at = point(length);
        false
    }
}

impl PartIo for SimPart {
    fn send(&mut self, line: &str) -> Result<(), String> {
        self.lines.push(line.to_string());
        if matches!(line, "G21" | "G90" | "G91") {
            return Ok(());
        }
        let mut words = line.split_whitespace();
        let code = words.next().unwrap_or("");
        let (axis, by) = words
            .find_map(|w| {
                let axis = AXIS.iter().position(|a| w.starts_with(*a))?;
                Some((axis, w[1..].parse::<f64>().ok()?))
            })
            .ok_or_else(|| format!("simulator: cannot use {line}"))?;
        if !matches!(code, "G38.2" | "G38.3") || !by.is_finite() || by.abs() > REACH {
            return Err(format!("simulator: cannot use {line}"));
        }
        if self.hits(self.at) {
            return Err("simulator: the probe is already closed".to_string());
        }
        if !self.travel(axis, by) && code == "G38.2" {
            return Err("simulator: no contact".to_string());
        }
        Ok(())
    }

    fn position(&mut self) -> Result<[f64; 3], String> {
        Ok(self.at)
    }
}

/// What `--part-probe` prints: the lines the simulated part took and what was found. The command is its own confirmation, since nothing
/// real moves.
pub fn report(cfg: &PartProbeCfg, lang: &str) -> Result<String, Fail> {
    let mut sim = SimPart::new(*cfg);
    let found = run(&mut sim, cfg, true)?;
    let said = [
        "simulated part: centre at X {0} Y {1} from the start, size {2} x {3} mm. Nothing was sent to a machine.",
        "pieza simulada: centro en X {0} Y {1} desde el inicio, medida {2} x {3} mm. No se ha enviado nada a ninguna máquina.",
        "simuliertes Werkstück: Mitte bei X {0} Y {1} ab dem Start, Maß {2} x {3} mm. Es wurde nichts an eine Maschine gesendet.",
        "pièce simulée : centre à X {0} Y {1} du départ, cotes {2} x {3} mm. Rien n'a été envoyé à une machine.",
        "pezzo simulato: centro in X {0} Y {1} dall'avvio, misure {2} x {3} mm. Nulla è stato inviato a una macchina.",
        "模擬ワーク：中心は開始位置から X {0} Y {1}、寸法 {2} x {3} mm。機械には何も送信していません。",
        "模拟工件：中心相对起点位于 X {0} Y {1}，尺寸 {2} x {3} mm。没有向任何机器发送内容。",
        "peça simulada: centro em X {0} Y {1} a partir do início, medidas {2} x {3} mm. Nada foi enviado a nenhuma máquina.",
    ][lang_index(lang)];
    let mut out = String::new();
    for line in &sim.lines {
        out.push_str(line);
        out.push('\n');
    }
    let mut text = said.to_string();
    for (k, v) in [found.centre_x, found.centre_y, found.width, found.height]
        .into_iter()
        .enumerate()
    {
        text = text.replace(&format!("{{{k}}}"), &num(v));
    }
    out.push_str(&text);
    out.push('\n');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(shape: Shape) -> PartProbeCfg {
        PartProbeCfg {
            enabled: true,
            shape,
            sim_oversize_mm: 0.4,
            ..PartProbeCfg::default()
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn every_shape_is_found_where_the_simulated_part_is() {
        for shape in Shape::ALL {
            let c = cfg(shape);
            let mut sim = SimPart::new(c);
            let f = run(&mut sim, &c, true).unwrap_or_else(|e| panic!("{shape:?}: {e:?}"));
            assert!(
                close(f.centre_x, 1.2) && close(f.centre_y, -0.8),
                "{shape:?} {f:?}"
            );
            let tall = if shape.round() { 40.4 } else { 30.4 };
            assert!(
                close(f.width, 40.4) && close(f.height, tall),
                "{shape:?} {f:?}"
            );
            // the head ends over the centre, and the distances are absolute again
            let at = sim.position().unwrap();
            assert!(close(at[0], 1.2) && close(at[1], -0.8), "{shape:?} {at:?}");
            assert_eq!(sim.lines.last().map(String::as_str), Some("G90"));
            // only protected moves and touches were asked
            assert!(sim
                .lines
                .iter()
                .all(|l| l.starts_with("G38.") || matches!(l.as_str(), "G21" | "G90" | "G91")));
        }
    }

    #[test]
    fn nothing_moves_when_it_is_off_or_not_confirmed_or_the_numbers_are_bad() {
        let c = cfg(Shape::Boss);
        let off = PartProbeCfg {
            enabled: false,
            ..c
        };
        let fat = PartProbeCfg {
            shape: Shape::RoundBore,
            tip_mm: 50.0,
            ..c
        };
        let nan = PartProbeCfg {
            clearance_mm: f64::NAN,
            ..c
        };
        for (cfg, confirmed, why) in [
            (off, true, Fail::Off),
            (c, false, Fail::NotConfirmed),
            (fat, true, Fail::Numbers),
            (nan, true, Fail::Numbers),
        ] {
            let mut sim = SimPart::new(c);
            assert_eq!(run(&mut sim, &cfg, confirmed), Err(why));
            assert!(sim.lines.is_empty());
        }
        assert!(!PartProbeCfg::default().enabled);
    }

    #[test]
    fn a_part_that_is_not_where_it_was_said_ends_the_cycle() {
        // far larger than the nominal: the way down meets it
        let c = PartProbeCfg {
            sim_oversize_mm: 20.0,
            ..cfg(Shape::Boss)
        };
        let mut sim = SimPart::new(c);
        assert_eq!(run(&mut sim, &c, true), Err(Fail::Unexpected));
        assert_eq!(sim.lines.last().map(String::as_str), Some("G90"));
        // far smaller than the nominal: the touch finds nothing
        let c = PartProbeCfg {
            sim_oversize_mm: -30.0,
            sim_offset_x_mm: 0.0,
            sim_offset_y_mm: 0.0,
            ..cfg(Shape::Boss)
        };
        let mut sim = SimPart::new(c);
        assert_eq!(run(&mut sim, &c, true), Err(Fail::NoContact));
    }

    #[test]
    fn a_size_far_from_the_nominal_is_not_believed() {
        let c = PartProbeCfg {
            sim_oversize_mm: 7.0,
            sim_offset_x_mm: 0.0,
            sim_offset_y_mm: 0.0,
            ..cfg(Shape::Bore)
        };
        let mut sim = SimPart::new(c);
        let got = run(&mut sim, &c, true);
        assert!(
            matches!(got, Err(Fail::Size(v)) if close(v, 47.0)),
            "{got:?}"
        );
    }

    #[test]
    fn the_report_says_what_was_found_in_the_eight_languages() {
        let c = cfg(Shape::Boss);
        let en = report(&c, "en").unwrap();
        assert!(en.starts_with("G21\nG91\nG38.3 X-25 F200\n"), "{en}");
        assert!(
            en.contains("X 1.2 Y -0.8") && en.contains("40.4 x 30.4"),
            "{en}"
        );
        for l in ["es", "de", "fr", "it", "ja", "zh", "pt"] {
            let t = report(&c, l).unwrap();
            assert!(
                t != en && t.contains("40.4") && !t.contains("{0}"),
                "{l} {t}"
            );
        }
        assert_eq!(report(&PartProbeCfg::default(), "en"), Err(Fail::Off));
    }

    #[test]
    fn the_shapes_have_keys_and_the_failures_are_said_in_the_eight_languages() {
        for s in Shape::ALL {
            assert_eq!(Shape::from_key(s.key()), Some(s));
        }
        assert_eq!(Shape::from_key("cone"), None);
        let all = [
            Fail::Off,
            Fail::NotConfirmed,
            Fail::Numbers,
            Fail::Unexpected,
            Fail::NoContact,
            Fail::Size(3.5),
        ];
        for f in all {
            let en = f.text("en");
            for l in ["es", "de", "fr", "it", "ja", "zh", "pt"] {
                let t = f.text(l);
                assert!(!t.is_empty() && t != en && !t.contains("{0}"), "{f:?} {l}");
            }
        }
    }
}
