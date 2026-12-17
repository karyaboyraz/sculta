//! Posing a skinned GLB moves its vertices as the animation says.

use sculta_core::import::import_mesh_bytes;
use sculta_core::pose::{animations, pose_glb};

/// One triangle bound to one joint, with an animation that slides the joint along X.
fn skinned_triangle() -> Vec<u8> {
    let mut bin = Vec::new();
    let mut floats = |v: &[f32]| v.iter().for_each(|f| bin.extend_from_slice(&f.to_le_bytes()));
    floats(&[0., 0., 0., 1., 0., 0., 0., 1., 0.]); // positions, 36 bytes
    floats(&[1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]); // weights, 48
    floats(&[0., 1.]); // times, 8
    floats(&[0., 0., 0., 4., 0., 0.]); // translations, 24
    bin.extend_from_slice(&[0; 12]); // joints, 12
    let json = serde_json::json!({
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0, 1]}],
        "nodes": [{"mesh": 0, "skin": 0}, {"name": "bone"}],
        "skins": [{"joints": [1]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "WEIGHTS_0": 1, "JOINTS_0": 4}}]}],
        "animations": [{"name": "slide",
            "channels": [{"sampler": 0, "target": {"node": 1, "path": "translation"}}],
            "samplers": [{"input": 2, "output": 3}]}],
        "buffers": [{"byteLength": bin.len()}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 48},
            {"buffer": 0, "byteOffset": 84, "byteLength": 8},
            {"buffer": 0, "byteOffset": 92, "byteLength": 24},
            {"buffer": 0, "byteOffset": 116, "byteLength": 12}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0]},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC4"},
            {"bufferView": 2, "componentType": 5126, "count": 2, "type": "SCALAR"},
            {"bufferView": 3, "componentType": 5126, "count": 2, "type": "VEC3"},
            {"bufferView": 4, "componentType": 5121, "count": 3, "type": "VEC4"}]
    });
    let mut text = json.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    let total = 28 + text.len() + bin.len();
    for v in [2, total as u32, text.len() as u32, 0x4E4F_534A] {
        out.extend_from_slice(&u32::to_le_bytes(v));
    }
    out.extend_from_slice(&text);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&bin);
    out
}

#[test]
fn pose_follows_the_joint() {
    let glb = skinned_triangle();
    let list = animations(&glb).unwrap();
    assert_eq!(list[0].name, "slide");
    assert!((list[0].duration - 1.0).abs() < 1e-6);
    let min_x = |t: f64| {
        let posed = pose_glb(&glb, Some("slide"), t).unwrap();
        import_mesh_bytes(&posed, "glb").unwrap().aabb().min.x
    };
    assert!(min_x(0.0).abs() < 1e-5);
    assert!((min_x(0.5) - 2.0).abs() < 1e-5);
    assert!((min_x(1.0) - 4.0).abs() < 1e-5);
}

#[test]
fn unknown_animation_lists_what_exists() {
    let error = pose_glb(&skinned_triangle(), Some("run"), 0.0).unwrap_err();
    assert!(error.contains("slide"), "{error}");
}

#[test]
fn hiding_an_unknown_node_names_the_meshes() {
    let error = sculta_core::pose::without_nodes(&skinned_triangle(), &["sword".into()]).unwrap_err();
    assert!(error.contains("sword"), "{error}");
    assert!(sculta_core::pose::without_nodes(&skinned_triangle(), &["bone".into()]).is_ok());
}
