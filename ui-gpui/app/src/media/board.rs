//! Whiteboard scene edits made by the shell: a picture becomes an ordinary image element the board loads with `wb-load`.
use notepp_core::textools;
use serde_json::{Value, json};
use std::{
    collections::hash_map::RandomState,
    fmt,
    hash::{BuildHasher as _, Hasher as _},
};

const MAX_PNG_BYTES: usize = 12 * 1024 * 1024;
const MAX_WIDTH: f64 = 600.0;
const GAP: f64 = 24.0;

#[derive(Debug)]
pub(crate) enum BoardError {
    TooLarge,
    NotPng,
    Scene(String),
}

impl fmt::Display for BoardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("The picture is too large to place on a whiteboard."),
            Self::NotPng => f.write_str("The picture could not be prepared for the whiteboard."),
            Self::Scene(why) => write!(f, "The whiteboard scene cannot be edited: {why}"),
        }
    }
}

impl std::error::Error for BoardError {}

fn png_size(png: &[u8]) -> Option<(f64, f64)> {
    let width = u32::from_be_bytes(png.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(png.get(20..24)?.try_into().ok()?);
    (width > 0 && height > 0).then(|| (f64::from(width), f64::from(height)))
}

fn token() -> u64 {
    RandomState::new().build_hasher().finish()
}

fn below(elements: &[Value]) -> (f64, f64) {
    let live = || elements.iter().filter(|element| element["isDeleted"] != true);
    let left = live().filter_map(|e| e["x"].as_f64()).fold(f64::INFINITY, f64::min);
    let bottom = live().filter_map(|e| Some(e["y"].as_f64()? + e["height"].as_f64().unwrap_or(0.0))).fold(f64::NEG_INFINITY, f64::max);
    if left.is_finite() && bottom.is_finite() { (left, bottom + GAP) } else { (0.0, 0.0) }
}

/// The scene with `png` added as an image element below the existing drawing. Errors leave the caller's scene untouched.
pub(crate) fn insert_picture(scene: &str, png: &[u8]) -> Result<String, BoardError> {
    if png.len() > MAX_PNG_BYTES {
        return Err(BoardError::TooLarge);
    }
    let (width, height) = png_size(png).ok_or(BoardError::NotPng)?;
    let scale = (MAX_WIDTH / width).min(1.0);
    let mut root: Value = serde_json::from_str(scene).map_err(|error| BoardError::Scene(error.to_string()))?;
    let (x, y) = below(root["elements"].as_array().map_or(&[][..], Vec::as_slice));
    let file_id = format!("wbp-{:016x}", token());
    let element = json!({
        "id": format!("wbe-{:016x}", token()), "type": "image", "x": x, "y": y, "width": width * scale, "height": height * scale,
        "angle": 0, "strokeColor": "transparent", "backgroundColor": "transparent", "fillStyle": "solid", "strokeWidth": 1,
        "strokeStyle": "solid", "roughness": 0, "opacity": 100, "groupIds": [], "seed": token() % 2_147_483_647, "version": 1,
        "versionNonce": token() % 2_147_483_647, "isDeleted": false, "frameId": null, "roundness": null, "boundElements": null,
        "updated": 1, "link": null, "locked": false, "crop": null, "fileId": file_id, "status": "saved", "scale": [1, 1]
    });
    let file = json!({"id": file_id, "mimeType": "image/png", "dataURL": format!("data:image/png;base64,{}", textools::base64_encode(png)), "created": 1});
    let object = root.as_object_mut().ok_or_else(|| BoardError::Scene("not an object".into()))?;
    object.entry("elements").or_insert_with(|| json!([]));
    object.entry("files").or_insert_with(|| json!({}));
    let wrong = || BoardError::Scene("elements or files have the wrong shape".into());
    object.get_mut("elements").and_then(Value::as_array_mut).ok_or_else(wrong)?.push(element);
    object.get_mut("files").and_then(Value::as_object_mut).ok_or_else(wrong)?.insert(file_id, file);
    Ok(root.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_png() -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1200u32.to_be_bytes());
        png.extend_from_slice(&300u32.to_be_bytes());
        png
    }

    #[test]
    fn a_picture_becomes_a_scaled_image_element_below_the_drawing() {
        let scene = r#"{"__wb__":true,"elements":[{"id":"a","type":"rectangle","x":10,"y":20,"width":5,"height":50}],"appState":{},"files":{}}"#;
        let out: Value = serde_json::from_str(&insert_picture(scene, &tiny_png()).unwrap_or_default()).unwrap_or_default();
        let image = &out["elements"][1];
        assert_eq!(image["type"], "image");
        assert_eq!((image["x"].as_f64(), image["y"].as_f64()), (Some(10.0), Some(94.0)));
        assert_eq!((image["width"].as_f64(), image["height"].as_f64()), (Some(600.0), Some(150.0)));
        let id = image["fileId"].as_str().unwrap_or_default();
        assert!(out["files"][id]["dataURL"].as_str().is_some_and(|url| url.starts_with("data:image/png;base64,")));
    }

    #[test]
    fn non_png_oversized_and_broken_scenes_are_refused() {
        assert!(matches!(insert_picture("{}", b"nope"), Err(BoardError::NotPng)));
        assert!(matches!(insert_picture("{}", &vec![0; MAX_PNG_BYTES + 1]), Err(BoardError::TooLarge)));
        assert!(matches!(insert_picture("[1]", &tiny_png()), Err(BoardError::Scene(_))));
    }
}
