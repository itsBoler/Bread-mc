//! Official redstone-component **state schemas** from Mojang's vanilla data.
//!
//! `metadata/vanilladata_modules/mojang-blocks.json` lists each block's
//! property *names* (`redstone_signal`, `repeater_delay`, …). It does not
//! publish allowed values, defaults, or behavior. This module therefore
//! records schemas as **VERIFIED_OFFICIAL** and deliberately contains no
//! simulation semantics.
//!
//! See ADR-0020 for the evidence split: schemas are official; producer/
//! conductor/consumer concepts come from the Bedrock Wiki
//! (COMMUNITY_DOCUMENTED); exact vanilla timing/order remains UNKNOWN.

use serde_json::Value;

use crate::error::ResourceError;

/// Vanilla redstone component family identified from the official block name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RedstoneKind {
    Wire,
    Torch,
    Repeater,
    Comparator,
    Observer,
    Piston,
    StickyPiston,
    RedstoneBlock,
    Lever,
    Button,
    PressurePlate,
    DaylightDetector,
    Target,
    TripwireHook,
    Lamp,
    Crafter,
    Dispenser,
    Dropper,
    Hopper,
    NoteBlock,
    CommandBlock,
    Other,
}

impl RedstoneKind {
    /// Classify a canonical block name. Returns `None` for non-redstone blocks
    /// (the official data is large; the catalog stays focused).
    pub fn from_name(name: &str) -> Option<Self> {
        let short = name.split(':').nth(1).unwrap_or(name);
        let kind = if short == "redstone_wire" {
            Self::Wire
        } else if short == "redstone_torch" || short == "unlit_redstone_torch" {
            Self::Torch
        } else if short.ends_with("_repeater") {
            Self::Repeater
        } else if short.ends_with("_comparator") {
            Self::Comparator
        } else if short == "observer" {
            Self::Observer
        } else if short == "sticky_piston" || short == "sticky_piston_arm_collision" {
            Self::StickyPiston
        } else if short == "piston" || short == "piston_arm_collision" {
            Self::Piston
        } else if short == "redstone_block" {
            Self::RedstoneBlock
        } else if short.ends_with("lever") {
            Self::Lever
        } else if short.ends_with("button") {
            Self::Button
        } else if short.ends_with("pressure_plate") {
            Self::PressurePlate
        } else if short.starts_with("daylight_detector") {
            Self::DaylightDetector
        } else if short == "target" {
            Self::Target
        } else if short == "tripwire_hook" {
            Self::TripwireHook
        } else if short.contains("redstone_lamp") {
            Self::Lamp
        } else if short == "crafter" {
            Self::Crafter
        } else if short.ends_with("dispenser") {
            Self::Dispenser
        } else if short.ends_with("dropper") {
            Self::Dropper
        } else if short == "hopper" {
            Self::Hopper
        } else if short == "noteblock" || short == "note_block" {
            Self::NoteBlock
        } else if short.contains("command_block") {
            Self::CommandBlock
        } else {
            return None;
        };
        Some(kind)
    }
}

/// One component's official property schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RedstoneComponentSchema {
    pub name: String,
    pub kind: RedstoneKind,
    /// Property names in deterministic sorted order.
    pub properties: Vec<String>,
}

/// Deterministic catalog of official redstone component schemas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RedstoneCatalog {
    entries: Vec<RedstoneComponentSchema>,
}

impl RedstoneCatalog {
    /// Parse `mojang-blocks.json` (the `data_items` array). Names/properties
    /// are the only fields consumed; raw/serialization ids are ignored.
    pub fn from_mojang_blocks(source: &str) -> Result<Self, ResourceError> {
        let root: Value = serde_json::from_str(source).map_err(|e| ResourceError::Jsonc {
            path: "mojang-blocks.json".into(),
            message: e.to_string(),
        })?;
        let items = root
            .get("data_items")
            .and_then(Value::as_array)
            .ok_or_else(|| ResourceError::InvalidValue {
                path: "mojang-blocks.json".into(),
                field: "data_items".into(),
                value: root.to_string(),
            })?;
        let mut entries = Vec::new();
        for item in items {
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                return Err(ResourceError::InvalidValue {
                    path: "mojang-blocks.json".into(),
                    field: "data_items[].name".into(),
                    value: item.to_string(),
                });
            };
            let Some(kind) = RedstoneKind::from_name(name) else {
                continue;
            };
            let mut properties: Vec<String> = item
                .get("properties")
                .and_then(Value::as_array)
                .map(|props| {
                    props
                        .iter()
                        .filter_map(|p| p.get("name").and_then(Value::as_str))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            properties.sort();
            properties.dedup();
            entries.push(RedstoneComponentSchema {
                name: name.to_owned(),
                kind,
                properties,
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        if entries.is_empty() {
            return Err(ResourceError::InvalidValue {
                path: "mojang-blocks.json".into(),
                field: "data_items".into(),
                value: "no redstone components found".into(),
            });
        }
        Ok(Self { entries })
    }

    pub fn entries(&self) -> &[RedstoneComponentSchema] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&RedstoneComponentSchema> {
        self.entries.iter().find(|e| e.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_schema_shape_and_filters_non_redstone() {
        let json = r#"{
            "data_items": [
                {"name":"minecraft:redstone_wire","properties":[{"name":"redstone_north"},{"name":"redstone_signal"},{"name":"redstone_east"},{"name":"redstone_south"},{"name":"redstone_west"}],"raw_id":55},
                {"name":"minecraft:stone","properties":[{"name":"stone_type"}],"raw_id":1},
                {"name":"minecraft:unpowered_repeater","properties":[{"name":"repeater_delay"},{"name":"minecraft:cardinal_direction"}],"raw_id":93},
                {"name":"minecraft:observer","properties":[{"name":"powered_bit"},{"name":"minecraft:facing_direction"}],"raw_id":251}
            ]
        }"#;
        let catalog = RedstoneCatalog::from_mojang_blocks(json).unwrap();
        assert_eq!(catalog.len(), 3);
        assert!(catalog.get("minecraft:stone").is_none());
        let wire = catalog.get("minecraft:redstone_wire").unwrap();
        assert_eq!(wire.kind, RedstoneKind::Wire);
        assert_eq!(
            wire.properties,
            vec![
                "redstone_east",
                "redstone_north",
                "redstone_signal",
                "redstone_south",
                "redstone_west"
            ]
        );
        let repeater = catalog.get("minecraft:unpowered_repeater").unwrap();
        assert_eq!(repeater.kind, RedstoneKind::Repeater);
        assert_eq!(
            repeater.properties,
            vec!["minecraft:cardinal_direction", "repeater_delay"]
        );
        assert_eq!(
            catalog.get("minecraft:observer").unwrap().kind,
            RedstoneKind::Observer
        );
    }

    #[test]
    fn rejects_missing_data_items() {
        assert!(RedstoneCatalog::from_mojang_blocks("{}").is_err());
        assert!(RedstoneCatalog::from_mojang_blocks("not json").is_err());
    }

    #[test]
    fn official_samples_cover_the_expected_component_families() {
        let Ok(dir) = std::env::var("BREAD_SAMPLES_DIR") else {
            eprintln!("BREAD_SAMPLES_DIR not set; skipping samples schema validation");
            return;
        };
        let path = std::path::Path::new(&dir)
            .parent()
            .expect("samples resource_pack has a parent")
            .join("metadata/vanilladata_modules/mojang-blocks.json");
        let source = std::fs::read_to_string(&path).expect("official blocks data readable");
        let catalog = RedstoneCatalog::from_mojang_blocks(&source).expect("schema parses");
        for name in [
            "minecraft:redstone_wire",
            "minecraft:redstone_torch",
            "minecraft:unlit_redstone_torch",
            "minecraft:unpowered_repeater",
            "minecraft:powered_repeater",
            "minecraft:unpowered_comparator",
            "minecraft:powered_comparator",
            "minecraft:observer",
            "minecraft:piston",
            "minecraft:sticky_piston",
            "minecraft:redstone_block",
            "minecraft:lever",
            "minecraft:daylight_detector",
            "minecraft:target",
        ] {
            assert!(catalog.get(name).is_some(), "missing {name}");
        }
    }
}
