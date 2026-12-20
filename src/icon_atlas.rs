//! Атлас иконок предметов (IconAtlasPlugin): `assets/textures/icons_atlas.png` + индекс
//! `icons_atlas.ron` (делает `python tools/build_icons.py` из `assets/icons_src/*.pxl`).
//!
//! Атлас читается при запуске (PreStartup) и режется на отдельные картинки 24x24 с фильтром
//! Nearest — их берёт интерфейс (`inventory::ui::ItemIcons`) вместо старых иконок. Ячейка хотбара
//! 48 px — ровно x2, пиксели целые. Стальные инструменты в атлас не входят (у них свои PNG).

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Картинки иконок по id предмета (`Item::id`).
#[derive(Resource, Default)]
pub struct IconAtlas {
    pub by_id: HashMap<String, Handle<Image>>,
}

pub struct IconAtlasPlugin;

impl Plugin for IconAtlasPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<IconAtlas>().add_systems(PreStartup, load);
    }
}

fn load(mut atlas: ResMut<IconAtlas>, mut images: ResMut<Assets<Image>>) {
    let dir = crate::assets_dir().join("textures");
    match read(&dir) {
        Ok(icons) => {
            info!("иконки: {} из атласа", icons.len());
            atlas.by_id = icons.into_iter().map(|(id, img)| (id, images.add(img))).collect();
        }
        Err(e) => warn!("атлас иконок не прочитан ({e}) — иконки старые"),
    }
}

/// Атлас и индекс → картинки по id.
pub fn read(dir: &std::path::Path) -> Result<Vec<(String, Image)>, String> {
    let bytes = std::fs::read(dir.join("icons_atlas.png")).map_err(|e| e.to_string())?;
    let index_text = std::fs::read_to_string(dir.join("icons_atlas.ron")).map_err(|e| e.to_string())?;
    let index: std::collections::BTreeMap<String, (u32, u32, u32, u32)> =
        ron::from_str(&index_text).map_err(|e| e.to_string())?;
    let atlas = Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::nearest(),
        RenderAssetUsages::default(),
    )
    .map_err(|e| e.to_string())?;
    let atlas = atlas.convert(TextureFormat::Rgba8UnormSrgb).ok_or("формат атласа")?;
    let (aw, ah) = (atlas.width(), atlas.height());
    let data = atlas.data.as_ref().ok_or("атлас без пикселей")?;
    let mut out = Vec::new();
    for (id, (x, y, w, h)) in index {
        if x + w > aw || y + h > ah || w == 0 || h == 0 {
            return Err(format!("{id}: клетка за краем атласа"));
        }
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let start = ((row * aw + x) * 4) as usize;
            px.extend_from_slice(&data[start..start + (w * 4) as usize]);
        }
        let mut img = Image::new(
            Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            TextureDimension::D2,
            px,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        img.sampler = ImageSampler::nearest();
        out.push((id, img));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_covers_every_item_except_steel_tools() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/textures");
        let icons = read(&dir).expect("атлас читается");
        let ids: Vec<&str> = icons.iter().map(|(id, _)| id.as_str()).collect();
        let steel = ["pickaxe", "hammer", "axe", "scythe", "sword", "shovel", "earthstaff"];
        for item in crate::inventory::Item::all() {
            // Иконки блоков рисует код (building::blocks::icon), элементов, шлака, нуба и проигрывателя с пластинками — inventory::icons,
            // картины — PNG из textures/icons (уменьшенная картина в рамке).
            if matches!(item, crate::inventory::Item::Block(_) | crate::inventory::Item::Element(_) | crate::inventory::Item::Slag | crate::inventory::Item::HoneyBottle | crate::inventory::Item::DebugStick | crate::inventory::Item::Noob | crate::inventory::Item::Picture | crate::inventory::Item::Projector | crate::inventory::Item::SeaHeart | crate::inventory::Item::SeaEye | crate::inventory::Item::RecordPlayer | crate::inventory::Item::Record(_)) {
                continue;
            }
            let id = item.id();
            assert!(steel.contains(&id) || ids.contains(&id), "нет иконки {id}");
        }
        for (id, img) in &icons {
            assert_eq!((img.width(), img.height()), (24, 24), "{id}");
        }
    }
}
