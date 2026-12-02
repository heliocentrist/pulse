//! Composite the local marks over the frozen original, at the original resolution.
use crate::model::{Session, Stroke};
use image::{Rgba, RgbaImage};
use std::path::Path;

fn dot(image: &mut RgbaImage, x: f32, y: f32, radius: i32) {
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let (px, py) = (x.round() as i32 + dx, y.round() as i32 + dy);
            if px >= 0 && py >= 0 && px < image.width() as i32 && py < image.height() as i32 {
                image.put_pixel(px as u32, py as u32, Rgba([213, 65, 57, 255]));
            }
        }
    }
}
fn line(image: &mut RgbaImage, a: [f32; 2], b: [f32; 2], radius: i32) {
    let steps = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil() as usize).max(1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        dot(
            image,
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            radius,
        );
    }
}
pub fn paint(image: &mut RgbaImage, stroke: &Stroke) {
    let size = [
        image.width().saturating_sub(1) as f32,
        image.height().saturating_sub(1) as f32,
    ];
    let points: Vec<_> = stroke
        .points
        .iter()
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .map(|p| [p[0].clamp(0., 1.) * size[0], p[1].clamp(0., 1.) * size[1]])
        .collect();
    let radius = ((size[0].max(size[1]) / 1000.).round() as i32).clamp(2, 5);
    if let Some(first) = points.first() {
        dot(image, first[0], first[1], radius);
    }
    if stroke.tool == "Arrow" {
        if let (Some(a), Some(b)) = (points.first(), points.last()) {
            line(image, *a, *b, radius);
            let angle = (b[1] - a[1]).atan2(b[0] - a[0]);
            let length = 14. * radius as f32;
            for offset in [-0.5_f32, 0.5] {
                line(
                    image,
                    *b,
                    [
                        b[0] - length * (angle + offset).cos(),
                        b[1] - length * (angle + offset).sin(),
                    ],
                    radius,
                );
            }
        }
    } else {
        for pair in points.windows(2) {
            line(image, pair[0], pair[1], radius);
        }
    }
}

pub fn prepare(
    session: &Session,
    folder: &Path,
    selected: Option<&str>,
    preferred: &[String],
    stamp: u64,
) -> Result<serde_json::Value, String> {
    let mut ids: Vec<_> = preferred
        .iter()
        .filter(|id| session.captures.iter().any(|c| &c.id == *id))
        .cloned()
        .collect();
    ids.dedup();
    if ids.len() > 3 {
        ids = vec![
            ids[0].clone(),
            ids[ids.len() / 2].clone(),
            ids.last().unwrap().clone(),
        ];
    }
    if let Some(id) = selected {
        if ids.len() < 3 && !ids.iter().any(|s| s == id) {
            ids.push(id.into());
        }
    }
    let mut captures: Vec<_> = if !ids.is_empty() {
        ids.iter()
            .filter_map(|id| session.captures.iter().find(|c| &c.id == id))
            .collect()
    } else {
        session.captures.iter().rev().take(3).collect()
    };
    captures.sort_by_key(|c| c.at_ms);
    let mut evidence = vec![];
    for capture in captures
        .into_iter()
        .rev()
        .take(3)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let strokes: Vec<_> = session
            .strokes
            .iter()
            .filter(|s| s.frame_id == capture.id && s.completed_at_ms > 0)
            .collect();
        if strokes.is_empty() {
            evidence.push(
                serde_json::json!({"frame_id": capture.id,"image":capture.image,"annotated":false}),
            );
        } else {
            let original = folder.join(&capture.image);
            let path = original.canonicalize().map_err(|e| e.to_string())?;
            if path.parent() != Some(folder.canonicalize().map_err(|e| e.to_string())?.as_path()) {
                return Err("Capture outside session".into());
            }
            let mut image = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
            for stroke in &strokes {
                paint(&mut image, stroke);
            }
            let name = format!("marked-{}-{}.png", stamp, evidence.len());
            image.save(folder.join(&name)).map_err(|e| e.to_string())?;
            evidence.push(serde_json::json!({"frame_id":capture.id,"image":name,"annotated":true,"stroke_ids":strokes.iter().map(|s| &s.id).collect::<Vec<_>>()}));
        }
    }
    Ok(serde_json::json!(evidence))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_land_on_original_pixels_and_leave_the_rest_alone() {
        let mut image = RgbaImage::from_pixel(101, 101, Rgba([255, 255, 255, 255]));
        let stroke = Stroke {
            points: vec![[0.2, 0.5], [0.8, 0.5]],
            tool: "Pen".into(),
            ..Default::default()
        };
        paint(&mut image, &stroke);
        assert_eq!(image.get_pixel(50, 50).0, [213, 65, 57, 255]);
        assert_eq!(image.get_pixel(50, 20).0, [255, 255, 255, 255]);
    }
}
