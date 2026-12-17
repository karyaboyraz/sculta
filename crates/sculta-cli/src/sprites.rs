//! `sculta sprites`: a GLB, optionally animated, to transparent directional sprite frames.

use std::path::PathBuf;

use sculta_core::render::{SpriteOptions, SpritePass};

const USAGE: &str = "sculta sprites IN.glb [--list] [--anim NAME] [--anim-from LIB.glb] [--frames N] [--directions N] \
[--size PX|WxH] [--elevation DEG] [--azimuth DEG] [--ppu N] [--pivot X,Y] [--supersample N] [--pass lit|albedo|normal] --out NAME.png";

pub fn run(args: &[String]) -> Result<(), String> {
    let (mut input, mut out, mut anim) = (None, None::<PathBuf>, None);
    let (mut frames, mut list, mut library) = (8usize, false, None::<String>);
    let mut options = SpriteOptions::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} requires a value"));
        let number = |v: &str| v.parse::<usize>().map_err(|_| format!("'{v}' is not a whole number"));
        let real = |v: &str| v.trim().parse::<f64>().map_err(|_| format!("'{v}' is not a number"));
        match arg.as_str() {
            "--list" => list = true,
            "--anim" => anim = Some(value()?.clone()),
            "--frames" => frames = number(value()?)?,
            "--anim-from" => library = Some(value()?.clone()),
            "--directions" => options.directions = number(value()?)?,
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').unwrap_or((v, v));
                (options.width, options.height) = (number(w)?, number(h)?);
            }
            "--elevation" => options.elevation_deg = real(value()?)?,
            "--azimuth" => options.azimuth_deg = real(value()?)?,
            "--ppu" => options.pixels_per_unit = Some(real(value()?)?),
            "--pivot" => {
                let v = value()?;
                let (x, y) = v.split_once(',').ok_or("--pivot needs X,Y")?;
                options.pivot = Some([real(x)?, real(y)?]);
            }
            "--supersample" => options.supersample = number(value()?)?,
            "--pass" => {
                options.pass = match value()?.as_str() {
                    "lit" => SpritePass::Lit,
                    "albedo" => SpritePass::Albedo,
                    "normal" => SpritePass::Normal,
                    other => return Err(format!("unknown pass '{other}' (lit|albedo|normal)")),
                }
            }
            "--out" | "-o" => out = Some(PathBuf::from(value()?)),
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}\n{USAGE}")),
            path if input.is_none() => input = Some(path.to_owned()),
            extra => return Err(format!("unexpected argument {extra}\n{USAGE}")),
        }
    }
    let input = input.ok_or(USAGE)?;
    let bytes = std::fs::read(&input).map_err(|e| format!("read {input}: {e}"))?;
    let library = library
        .map(|path| std::fs::read(&path).map_err(|e| format!("read {path}: {e}")))
        .transpose()?;
    let animations = sculta_core::pose::animations(library.as_deref().unwrap_or(&bytes))?;
    if list {
        for a in &animations {
            println!("{}\t{:.3}s", a.name, a.duration);
        }
        return Ok(());
    }
    let out = out.ok_or(USAGE)?;
    if !(1..=256).contains(&frames) {
        return Err("--frames must be in 1..=256".into());
    }
    // Frames are spaced for a loop: the last one stops one step short of the start pose.
    let times: Vec<f64> = match &anim {
        Some(name) => {
            let duration = animations.iter().find(|a| &a.name == name).map_or(0.0, |a| a.duration);
            (0..frames).map(|f| duration * f as f64 / frames as f64).collect()
        }
        None => vec![0.0],
    };
    let poses = times
        .iter()
        .map(|&t| {
            let posed = sculta_core::pose::pose_glb_from(&bytes, library.as_deref(), anim.as_deref(), t)?;
            sculta_core::import::import_mesh_bytes(&posed, "glb")
        })
        .collect::<Result<Vec<_>, String>>()?;
    let rendered = sculta_core::render::render_sprite_sequence(&poses, &options)?;
    let stem = out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    for (f, pose) in rendered.iter().enumerate() {
        for (d, png) in pose.iter().enumerate() {
            let path = out.with_file_name(format!("{stem}_d{d:02}_f{f:02}.png"));
            std::fs::write(&path, png).map_err(|e| format!("write {}: {e}", path.display()))?;
        }
    }
    let directions = options.directions;
    println!("{} sprites ({directions} directions x {} frames)", directions * rendered.len(), rendered.len());
    Ok(())
}
