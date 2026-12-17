//! Bake one moment of a glTF animation into a static GLB.
//!
//! Sculta meshes carry no rig. Posing the file before import keeps the importer unchanged:
//! animated node transforms are written into the nodes and skinned vertices are moved
//! into world space under a new, untransformed root node.

use serde_json::{json, Value};
use std::collections::HashMap;

type Mat = [[f64; 4]; 4];

/// An animation's name and its length in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub name: String,
    pub duration: f64,
}

struct Glb {
    json: Value,
    bin: Vec<u8>,
}

fn parse(bytes: &[u8]) -> Result<Glb, String> {
    let word = |at: usize| -> Result<usize, String> {
        let b = bytes.get(at..at + 4).ok_or("truncated GLB")?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    if bytes.get(..4) != Some(b"glTF") {
        return Err("posing needs a binary .glb file".into());
    }
    let json_len = word(12)?;
    let json = serde_json::from_slice(bytes.get(20..20 + json_len).ok_or("truncated GLB JSON")?)
        .map_err(|e| format!("GLB JSON: {e}"))?;
    let at = 20 + json_len;
    let bin_len = word(at)?;
    let bin = bytes.get(at + 8..at + 8 + bin_len).ok_or("truncated GLB binary chunk")?.to_vec();
    Ok(Glb { json, bin })
}

fn write(glb: &Glb) -> Vec<u8> {
    let mut json = glb.json.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut bin = glb.bin.clone();
    bin.resize(bin.len().next_multiple_of(4), 0);
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    for v in [2u32, total as u32, json.len() as u32, 0x4E4F_534A] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&json);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&bin);
    out
}

struct Accessor {
    offset: usize,
    stride: usize,
    count: usize,
    comps: usize,
    ctype: u64,
}

impl Glb {
    fn accessor(&self, index: &Value) -> Result<Accessor, String> {
        let i = index.as_u64().ok_or("missing accessor index")? as usize;
        let a = &self.json["accessors"][i];
        if !a["sparse"].is_null() {
            return Err("sparse accessors are not supported when posing".into());
        }
        let view = &self.json["bufferViews"][a["bufferView"].as_u64().ok_or("accessor without bufferView")? as usize];
        let comps = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            other => return Err(format!("unsupported accessor type {other:?}")),
        };
        let ctype = a["componentType"].as_u64().unwrap_or(0);
        let size = comps * component_size(ctype)?;
        let offset = (view["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0)) as usize;
        let stride = view["byteStride"].as_u64().map_or(size, |s| s as usize);
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let end = count
            .checked_sub(1)
            .and_then(|n| n.checked_mul(stride))
            .and_then(|n| n.checked_add(offset))
            .and_then(|n| n.checked_add(size));
        if stride < size || end.is_none_or(|e| e > self.bin.len()) {
            return Err("accessor out of bounds".into());
        }
        Ok(Accessor { offset, stride, count, comps, ctype })
    }

    /// Element `i`, with normalized integers decoded as glTF defines them.
    /// `raw` keeps integers as they are (joint indices).
    fn element(&self, a: &Accessor, i: usize, raw: bool) -> [f64; 16] {
        let size = component_size(a.ctype).unwrap_or(4);
        let mut out = [0.0; 16];
        for (k, slot) in out.iter_mut().enumerate().take(a.comps) {
            let b = &self.bin[a.offset + i * a.stride + k * size..];
            let (v, max) = match a.ctype {
                5120 => (f64::from(b[0] as i8), 127.0),
                5121 => (f64::from(b[0]), 255.0),
                5122 => (f64::from(i16::from_le_bytes([b[0], b[1]])), 32767.0),
                5123 => (f64::from(u16::from_le_bytes([b[0], b[1]])), 65535.0),
                _ => (f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])), 1.0),
            };
            *slot = if raw { v } else { (v / max).max(if a.ctype == 5126 { f64::MIN } else { -1.0 }) };
        }
        out
    }

    fn channels(&self, anim: usize) -> Result<Vec<(usize, String, Accessor, Accessor, String)>, String> {
        let a = &self.json["animations"][anim];
        let mut out = Vec::new();
        for c in a["channels"].as_array().into_iter().flatten() {
            let Some(node) = c["target"]["node"].as_u64() else { continue };
            let path = c["target"]["path"].as_str().unwrap_or_default();
            if !matches!(path, "translation" | "rotation" | "scale") {
                continue;
            }
            let s = &a["samplers"][c["sampler"].as_u64().ok_or("channel without sampler")? as usize];
            let interpolation = s["interpolation"].as_str().unwrap_or("LINEAR").to_owned();
            out.push((
                node as usize,
                path.to_owned(),
                self.accessor(&s["input"])?,
                self.accessor(&s["output"])?,
                interpolation,
            ));
        }
        Ok(out)
    }
}

fn component_size(ctype: u64) -> Result<usize, String> {
    match ctype {
        5120 | 5121 => Ok(1),
        5122 | 5123 => Ok(2),
        5125 | 5126 => Ok(4),
        other => Err(format!("unsupported componentType {other}")),
    }
}

fn animation_list(glb: &Glb) -> Result<Vec<Animation>, String> {
    let mut out = Vec::new();
    for (i, a) in glb.json["animations"].as_array().into_iter().flatten().enumerate() {
        let mut duration = 0.0f64;
        for (_, _, input, _, _) in glb.channels(i)? {
            if input.count > 0 {
                duration = duration.max(glb.element(&input, input.count - 1, false)[0]);
            }
        }
        let name = a["name"].as_str().map_or_else(|| format!("animation{i}"), str::to_owned);
        out.push(Animation { name, duration });
    }
    Ok(out)
}

/// The animations a GLB file carries.
pub fn animations(bytes: &[u8]) -> Result<Vec<Animation>, String> {
    animation_list(&parse(bytes)?)
}

fn sample(glb: &Glb, input: &Accessor, output: &Accessor, mode: &str, rotation: bool, t: f64) -> Vec<f64> {
    let time = |i: usize| glb.element(input, i, false)[0];
    // A cubic-spline key stores in-tangent, value, out-tangent.
    let cubic = mode == "CUBICSPLINE";
    let value = |i: usize, part: usize| {
        glb.element(output, if cubic { i * 3 + part } else { i }, false)[..output.comps].to_vec()
    };
    let last = input.count.saturating_sub(1);
    let next = (0..input.count).find(|&i| time(i) > t).unwrap_or(last);
    let prev = next.saturating_sub(1);
    let dt = time(next) - time(prev);
    let mut out = if t >= time(last) {
        value(last, 1)
    } else if t <= time(0) || dt <= 0.0 || mode == "STEP" {
        value(prev, 1)
    } else {
        let u = (t - time(prev)) / dt;
        let (a, b) = (value(prev, 1), value(next, 1));
        if cubic {
            let (out_t, in_t) = (value(prev, 2), value(next, 0));
            let (u2, u3) = (u * u, u * u * u);
            (0..a.len())
                .map(|k| {
                    (2.0 * u3 - 3.0 * u2 + 1.0) * a[k]
                        + (u3 - 2.0 * u2 + u) * dt * out_t[k]
                        + (-2.0 * u3 + 3.0 * u2) * b[k]
                        + (u3 - u2) * dt * in_t[k]
                })
                .collect()
        } else if rotation {
            // Spherical interpolation along the shorter arc.
            let mut dot: f64 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
            let sign = if dot < 0.0 { -1.0 } else { 1.0 };
            dot *= sign;
            let (wa, wb) = if dot > 0.9995 {
                (1.0 - u, u)
            } else {
                let angle = dot.acos();
                (((1.0 - u) * angle).sin() / angle.sin(), (u * angle).sin() / angle.sin())
            };
            a.iter().zip(&b).map(|(x, y)| wa * x + wb * sign * y).collect()
        } else {
            a.iter().zip(&b).map(|(x, y)| x + u * (y - x)).collect()
        }
    };
    if rotation {
        let len = out.iter().map(|v| v * v).sum::<f64>().sqrt();
        if len > 1e-12 {
            out.iter_mut().for_each(|v| *v /= len);
        }
    }
    out
}

fn identity() -> Mat {
    std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c))))
}

fn mul(a: &Mat, b: &Mat) -> Mat {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

fn local(node: &Value) -> Mat {
    let get = |key: &str, i: usize, d: f64| node[key][i].as_f64().unwrap_or(d);
    if node["matrix"].is_array() {
        // glTF stores matrices column by column.
        return std::array::from_fn(|r| std::array::from_fn(|c| get("matrix", c * 4 + r, 0.0)));
    }
    let [x, y, z, w] = [get("rotation", 0, 0.0), get("rotation", 1, 0.0), get("rotation", 2, 0.0), get("rotation", 3, 1.0)];
    let s = [0, 1, 2].map(|i| get("scale", i, 1.0));
    let r = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    let mut m = identity();
    for row in 0..3 {
        for col in 0..3 {
            m[row][col] = r[row][col] * s[col];
        }
        m[row][3] = get("translation", row, 0.0);
    }
    m
}

fn worlds(nodes: &[Value]) -> Vec<Mat> {
    let mut parent = vec![None; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        for c in n["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            if let Some(slot) = parent.get_mut(c as usize) {
                *slot = Some(i);
            }
        }
    }
    (0..nodes.len())
        .map(|i| {
            let (mut m, mut at, mut steps) = (local(&nodes[i]), parent[i], 0);
            // The step limit ends a malformed, cyclic hierarchy.
            while let Some(p) = at.filter(|_| steps < nodes.len()) {
                m = mul(&local(&nodes[p]), &m);
                at = parent[p];
                steps += 1;
            }
            m
        })
        .collect()
}

/// A copy of the GLB without the meshes of the named nodes, such as a weapon not in use.
pub fn without_nodes(bytes: &[u8], names: &[String]) -> Result<Vec<u8>, String> {
    let mut glb = parse(bytes)?;
    let nodes = glb.json["nodes"].as_array_mut().ok_or("GLB has no nodes")?;
    for name in names {
        let mut found = false;
        for node in nodes.iter_mut().filter(|n| n["name"].as_str() == Some(name)) {
            if let Some(obj) = node.as_object_mut() {
                obj.remove("mesh");
                obj.remove("skin");
                found = true;
            }
        }
        if !found {
            let have: Vec<&str> = nodes.iter().filter(|n| !n["mesh"].is_null()).filter_map(|n| n["name"].as_str()).collect();
            return Err(format!("no node named '{name}'; nodes with a mesh: {}", have.join(", ")));
        }
    }
    Ok(write(&glb))
}

/// A static copy of the GLB in `bytes`, posed at `time` seconds of the named animation.
/// With no name the file is posed in its own node transforms (the bind or rest pose).
pub fn pose_glb(bytes: &[u8], animation: Option<&str>, time: f64) -> Result<Vec<u8>, String> {
    pose_glb_from(bytes, None, animation, time)
}

/// [`pose_glb`] with the animation taken from a second file, such as a shared clip library.
/// Channels are matched by node name, so both files must use the same skeleton.
pub fn pose_glb_from(
    bytes: &[u8],
    library: Option<&[u8]>,
    animation: Option<&str>,
    time: f64,
) -> Result<Vec<u8>, String> {
    let mut glb = parse(bytes)?;
    let library = library.map(parse).transpose()?;
    let mut nodes = glb.json["nodes"].as_array().cloned().unwrap_or_default();
    if let Some(name) = animation {
        let source = library.as_ref().unwrap_or(&glb);
        let list = animation_list(source)?;
        let targets: Option<HashMap<&str, usize>> = library.as_ref().map(|_| {
            nodes.iter().enumerate().filter_map(|(i, n)| Some((n["name"].as_str()?, i))).collect()
        });
        let index = list.iter().position(|a| a.name == name).ok_or_else(|| {
            let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
            format!("no animation named '{name}'; the file has: {}", names.join(", "))
        })?;
        let mut values = Vec::new();
        for (node, path, input, output, mode) in source.channels(index)? {
            if input.count == 0 {
                continue;
            }
            let node = match &targets {
                Some(map) => source.json["nodes"][node]["name"].as_str().and_then(|n| map.get(n)).copied(),
                None => Some(node).filter(|&n| n < nodes.len()),
            };
            if let Some(node) = node {
                values.push((node, path.clone(), sample(source, &input, &output, &mode, path == "rotation", time)));
            }
        }
        if values.is_empty() {
            return Err(format!("animation '{name}' moves no node of this model"));
        }
        drop(targets);
        for (node, path, v) in values {
            if let Some(obj) = nodes[node].as_object_mut() {
                obj.remove("matrix");
                obj.insert(path, json!(v));
            }
        }
    }

    let world = worlds(&nodes);
    let mut baked: HashMap<usize, usize> = HashMap::new();
    let mut roots = Vec::new();
    for n in 0..nodes.len() {
        let (Some(skin), Some(mesh)) = (nodes[n]["skin"].as_u64(), nodes[n]["mesh"].as_u64()) else {
            continue;
        };
        let skin = glb.json["skins"][skin as usize].clone();
        let joints: Vec<usize> = skin["joints"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|j| j as usize).collect();
        let inverse = match skin["inverseBindMatrices"].as_u64() {
            Some(_) => Some(glb.accessor(&skin["inverseBindMatrices"])?),
            None => None,
        };
        let mut matrices = Vec::with_capacity(joints.len());
        for (i, &j) in joints.iter().enumerate() {
            let joint = world.get(j).ok_or("skin joint out of range")?;
            matrices.push(match &inverse {
                Some(a) if i < a.count => {
                    let e = glb.element(a, i, false);
                    mul(joint, &std::array::from_fn(|r| std::array::from_fn(|c| e[c * 4 + r])))
                }
                _ => *joint,
            });
        }
        let prims = glb.json["meshes"][mesh as usize]["primitives"].as_array().cloned().unwrap_or_default();
        for prim in &prims {
            let attrs = &prim["attributes"];
            let target = attrs["POSITION"].as_u64().ok_or("skinned primitive without POSITION")? as usize;
            if let Some(&done) = baked.get(&target) {
                if done != n {
                    return Err("one mesh posed by two skinned nodes is not supported".into());
                }
                continue;
            }
            let pos = glb.accessor(&attrs["POSITION"])?;
            let idx = glb.accessor(&attrs["JOINTS_0"])?;
            let weights = glb.accessor(&attrs["WEIGHTS_0"])?;
            if pos.ctype != 5126 || idx.count < pos.count || weights.count < pos.count {
                return Err("skinned vertices need float positions and one joint set per vertex".into());
            }
            for i in 0..pos.count {
                let p = glb.element(&pos, i, false);
                let j = glb.element(&idx, i, true);
                let w = glb.element(&weights, i, false);
                let total: f64 = w[..4].iter().sum();
                if total <= 0.0 {
                    continue;
                }
                let mut out = [0.0f64; 3];
                for k in 0..4 {
                    if w[k] == 0.0 {
                        continue;
                    }
                    let m = matrices.get(j[k] as usize).ok_or("vertex joint out of range")?;
                    for (r, value) in out.iter_mut().enumerate() {
                        *value += w[k] / total * (m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3]);
                    }
                }
                for (k, value) in out.iter().enumerate() {
                    let at = pos.offset + i * pos.stride + k * 4;
                    glb.bin[at..at + 4].copy_from_slice(&(*value as f32).to_le_bytes());
                }
            }
            baked.insert(target, n);
        }
        roots.push(json!({ "mesh": mesh, "name": nodes[n]["name"].as_str().unwrap_or("skinned") }));
        if let Some(obj) = nodes[n].as_object_mut() {
            obj.remove("mesh");
            obj.remove("skin");
        }
    }

    let first = nodes.len();
    let added = roots.len();
    nodes.extend(roots);
    glb.json["nodes"] = Value::Array(nodes);
    let scene = glb.json["scene"].as_u64().unwrap_or(0) as usize;
    if let Some(list) = glb.json["scenes"][scene]["nodes"].as_array_mut() {
        list.extend((first..first + added).map(Value::from));
    }
    if let Some(obj) = glb.json.as_object_mut() {
        obj.remove("animations");
        obj.remove("skins");
    }
    Ok(write(&glb))
}
