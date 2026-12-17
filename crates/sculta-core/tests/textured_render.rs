//! The preview renderer samples `baseColorTexture`, and sprites come out transparent.

use sculta_core::math::Vec3;
use sculta_core::mesh::{Material, PolyMesh, Texture};
use sculta_core::render::render_sprite_pngs;
use smallvec::SmallVec;

fn solid_png(rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 2, 2);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgba.repeat(4)).unwrap();
    out
}

/// An upright white quad facing -Y, carrying a solid texture.
fn textured_quad(rgba: [u8; 4]) -> PolyMesh {
    let mut m = PolyMesh::new();
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        m.add_vert(Vec3::new(x, 0.0, z));
    }
    let fi = m.add_face(SmallVec::from_slice(&[0, 1, 2, 3]), 1, None);
    m.faces[fi].uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    m.materials = vec![Material {
        color: [1.0; 4],
        base_color_tex: Some(Texture {
            name: "solid".into(),
            mime: "image/png",
            data: solid_png(rgba).into(),
            sampler: [0; 4],
        }),
        ..Material::default()
    }];
    m.faces[fi].mat_id = 0;
    m
}

fn pixel(data: &[u8], x: usize, y: usize) -> [u8; 4] {
    let mut reader = png::Decoder::new(std::io::Cursor::new(data)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let i = (y * info.width as usize + x) * 4;
    buf[i..i + 4].try_into().unwrap()
}

#[test]
fn sprite_shows_the_texture_on_a_transparent_background() {
    let frames = render_sprite_pngs(&textured_quad([220, 20, 20, 255]), 64, 4, 0.0).unwrap();
    assert_eq!(frames.len(), 4);
    let [r, g, b, a] = pixel(&frames[0], 32, 32);
    assert_eq!(a, 255);
    assert!(r > 100 && g < 40 && b < 40, "{r} {g} {b}");
    assert_eq!(pixel(&frames[0], 0, 0)[3], 0);
}

#[test]
fn transparent_texels_are_cut_out() {
    let frames = render_sprite_pngs(&textured_quad([220, 20, 20, 0]), 64, 1, 0.0).unwrap();
    assert_eq!(pixel(&frames[0], 32, 32)[3], 0);
}
