//! `sculta sprites`: a GLB, optionally animated, to transparent directional sprite frames.

use std::path::PathBuf;

const USAGE: &str = "sculta sprites IN.glb [--list] [--anim NAME] [--frames N] [--directions N] [--size PX] [--elevation DEG] --out NAME.png";

pub fn run(args: &[String]) -> Result<(), String> {
    let (mut input, mut out, mut anim) = (None, None::<PathBuf>, None);
    let (mut frames, mut directions, mut size, mut elevation, mut list) = (8usize, 8usize, 128usize, 30.0f64, false);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} requires a value"));
        let number = |v: &String| v.parse::<usize>().map_err(|_| format!("'{v}' is not a whole number"));
        match arg.as_str() {
            "--list" => list = true,
            "--anim" => anim = Some(value()?.clone()),
            "--frames" => frames = number(value()?)?,
            "--directions" => directions = number(value()?)?,
            "--size" => size = number(value()?)?,
            "--elevation" => {
                let v = value()?;
                elevation = v.parse().map_err(|_| format!("'{v}' is not a number"))?;
            }
            "--out" | "-o" => out = Some(PathBuf::from(value()?)),
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}\n{USAGE}")),
            path if input.is_none() => input = Some(path.to_owned()),
            extra => return Err(format!("unexpected argument {extra}\n{USAGE}")),
        }
    }
    let input = input.ok_or(USAGE)?;
    let bytes = std::fs::read(&input).map_err(|e| format!("read {input}: {e}"))?;
    let animations = sculta_core::pose::animations(&bytes)?;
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
            let posed = sculta_core::pose::pose_glb(&bytes, anim.as_deref(), t)?;
            sculta_core::import::import_mesh_bytes(&posed, "glb")
        })
        .collect::<Result<Vec<_>, String>>()?;
    let rendered = sculta_core::render::render_sprite_sequence(&poses, size, directions, elevation)?;
    let stem = out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    for (f, pose) in rendered.iter().enumerate() {
        for (d, png) in pose.iter().enumerate() {
            let path = out.with_file_name(format!("{stem}_d{d:02}_f{f:02}.png"));
            std::fs::write(&path, png).map_err(|e| format!("write {}: {e}", path.display()))?;
        }
    }
    println!("{} sprites ({directions} directions x {} frames)", directions * rendered.len(), rendered.len());
    Ok(())
}
