//! `decimate` keeps `TEXCOORD_0` and the outline of open surfaces.

use sculta_core::math::Vec3;
use sculta_core::mesh::PolyMesh;
use sculta_core::ops::decimate_mesh;
use smallvec::SmallVec;

/// A flat 8x8 open grid whose UVs equal its XY position divided by 8.
fn textured_grid() -> PolyMesh {
    let mut m = PolyMesh::new();
    for y in 0..=8 {
        for x in 0..=8 {
            m.add_vert(Vec3::new(f64::from(x), f64::from(y), 0.0));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let i = y * 9 + x;
            let vs = [i, i + 1, i + 10, i + 9];
            let fi = m.add_face(SmallVec::from_slice(&vs), 1, None);
            m.faces[fi].uvs = vs
                .iter()
                .map(|&v| [(v % 9) as f32 / 8.0, (v / 9) as f32 / 8.0])
                .collect();
        }
    }
    m
}

#[test]
fn decimate_keeps_uvs_and_open_outline() {
    let out = decimate_mesh(&textured_grid(), 0.5, None, 2).expect("decimate");
    assert!(out.faces.len() < 128, "nothing was collapsed");
    for f in &out.faces {
        assert_eq!(f.uvs.len(), f.verts.len());
        for (&v, uv) in f.verts.iter().zip(&f.uvs) {
            let p = out.verts[v];
            // UVs follow the surface: the planar mapping survives the collapses.
            assert!((f64::from(uv[0]) * 8.0 - p.x).abs() < 1e-3, "u at {p:?}: {uv:?}");
            assert!((f64::from(uv[1]) * 8.0 - p.y).abs() < 1e-3, "v at {p:?}: {uv:?}");
        }
    }
    let bb = out.aabb();
    assert!(bb.min.x.abs() < 1e-6 && bb.min.y.abs() < 1e-6, "{bb:?}");
    assert!((bb.max.x - 8.0).abs() < 1e-6 && (bb.max.y - 8.0).abs() < 1e-6, "{bb:?}");
}
