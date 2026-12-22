use super::*;
use crate::underwater::placement::Kind;

const KINDS: [Kind; 6] = [Kind::CoralBranch, Kind::CoralBrain, Kind::CoralPlate, Kind::CoralFan, Kind::CoralTube, Kind::CoralSoft];

fn inst(kind: Kind, variant: u32, size: f32) -> Inst {
    Inst { id: 0, kind, variant, pos: Vec3::ZERO, normal: Vec3::Y, yaw: 0.7, size }
}

fn shape_of(kind: Kind, variant: u32) -> u32 {
    let n = match kind {
        Kind::CoralBranch => branch::SHAPES,
        Kind::CoralBrain => brain::SHAPES,
        Kind::CoralPlate => plate::SHAPES,
        Kind::CoralFan => fan::SHAPES,
        Kind::CoralTube => tube::SHAPES,
        _ => soft::SHAPES,
    };
    kit::hash(variant, 0x5A) % n
}

#[test]
fn every_coral_kind_and_shape_is_finite_cheap_and_sized() {
    let mut report = String::new();
    let mut over = Vec::new();
    for kind in KINDS {
        let mut total = 0usize;
        let mut count = 0usize;
        let mut max = 0usize;
        let mut ext_sum = Vec3::ZERO;
        let mut seen = std::collections::HashSet::new();
        for v in 0..96u32 {
            let variant = v * 977 + 13;
            seen.insert(shape_of(kind, variant));
            let size = 0.6 + 0.8 * (v % 5) as f32 / 4.0;
            let mut g = Geo::default();
            species(&mut g, &inst(kind, variant, size), Vec3::ZERO);
            assert!(!g.is_empty(), "{kind:?} {variant}");
            let tris = g.idx.len() / 3;
            total += tris;
            count += 1;
            max = max.max(tris);
            let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
            for (p, n) in g.p.iter().zip(&g.n) {
                let (p, n) = (Vec3::from_array(*p), Vec3::from_array(*n));
                assert!(p.is_finite() && n.is_finite() && (n.length() - 1.0).abs() < 1e-2, "{kind:?} {variant}: {p} {n}");
                lo = lo.min(p);
                hi = hi.max(p);
            }
            for d in &g.data {
                assert!(d[0].is_finite() && d[1].is_finite());
            }
            let ext = hi - lo;
            ext_sum += ext / size;
            assert!(ext.y > 0.1 * size && ext.y < 1.6 * size, "{kind:?} {variant}: высота {ext}");
            assert!(ext.x < 2.0 * size && ext.z < 2.0 * size, "{kind:?} {variant}: ширина {ext}");
            assert!(lo.y > -0.15 * size - 0.05, "{kind:?} {variant}: ушёл в песок {lo}");
            // Детерминированно.
            let mut g2 = Geo::default();
            species(&mut g2, &inst(kind, variant, size), Vec3::ZERO);
            assert_eq!(g.p, g2.p);
            assert_eq!(g.c, g2.c);
        }
        let n = match kind {
            Kind::CoralBranch => branch::SHAPES,
            Kind::CoralBrain => brain::SHAPES,
            Kind::CoralPlate => plate::SHAPES,
            Kind::CoralFan => fan::SHAPES,
            Kind::CoralTube => tube::SHAPES,
            _ => soft::SHAPES,
        };
        assert!(n >= 3 && seen.len() as u32 == n, "{kind:?}: форм {}", seen.len());
        let avg = total / count;
        report += &format!("{kind:?}: в среднем {avg}, максимум {max}, размер при size 1: {:.2}\n", ext_sum / count as f32);
        if avg > 1500 || max > 2200 {
            over.push(kind);
        }
    }
    println!("{report}");
    assert!(over.is_empty(), "дорого: {over:?}\n{report}");
}

#[test]
fn soft_coral_sways_only_above_the_base() {
    let mut g = Geo::default();
    species(&mut g, &inst(Kind::CoralSoft, 4242, 1.0), Vec3::ZERO);
    for (p, d) in g.p.iter().zip(&g.data) {
        if p[1] <= 0.0 {
            assert_eq!(d[0], 0.0);
        }
        assert!((0.0..=1.0).contains(&d[0]));
    }
    assert!(g.data.iter().any(|d| d[0] > 0.8));
    // Остальные кораллы не качаются.
    let mut g = Geo::default();
    species(&mut g, &inst(Kind::CoralBranch, 4242, 1.0), Vec3::ZERO);
    assert!(g.data.iter().all(|d| d[0] == 0.0));
}

#[test]
fn some_corals_glow_and_brains_never() {
    let lit = |kind: Kind| {
        (0..200u32)
            .filter(|v| {
                let mut g = Geo::default();
                species(&mut g, &inst(kind, *v * 31 + 1, 1.0), Vec3::ZERO);
                g.c.iter().any(|c| c[3] > 2.1)
            })
            .count()
    };
    let b = lit(Kind::CoralBranch);
    assert!((25..=80).contains(&b), "светящихся веток {b} из 200");
    assert_eq!(lit(Kind::CoralBrain), 0);
}
