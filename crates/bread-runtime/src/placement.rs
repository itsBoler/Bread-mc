//! Directional placement orientation (Phase 7h).
//!
//! BREAD-defined mapping from player yaw to canonical directional properties.
//! Exact Bedrock placement rules remain UNKNOWN; this covers the common
//! `weirdo_direction` / `minecraft:cardinal_direction` / `facing` properties.

use bread_world::block::canonical_state_name;

/// Cardinal facing from yaw (0 = north, positive turns left/west).
pub fn facing_from_yaw(yaw: f32) -> &'static str {
    let quarter = (yaw / std::f32::consts::FRAC_PI_2).round() as i32;
    match quarter.rem_euclid(4) {
        0 => "north",
        1 => "west",
        2 => "south",
        _ => "east",
    }
}

/// Return the canonical state name with its directional property set to
/// `facing`, or `None` when the state has no supported directional property.
pub fn oriented_state_name(name: &str, facing: &str) -> Option<String> {
    let (block, properties) = canonical_state_name(name).ok()?;
    let key = [
        "weirdo_direction",
        "minecraft:cardinal_direction",
        "facing",
        "direction",
    ]
    .into_iter()
    .find(|key| properties.contains_key(*key))?;
    let mut map = properties;
    map.insert(key.to_owned(), facing.to_owned());
    let mut parts: Vec<String> = map.iter().map(|(k, v)| format!("{k}={v}")).collect();
    parts.sort();
    Some(format!("{block}[{}]", parts.join(",")))
}

/// Fixture blocks encode direction in the block name (`bread:stairs_north`).
/// Rewrite that suffix for the common stair family.
pub fn oriented_fixture_name(name: &str, facing: &str) -> Option<String> {
    let rest = name.strip_prefix("bread:stairs_")?;
    for direction in ["north", "south", "east", "west"] {
        if let Some(tail) = rest.strip_prefix(direction) {
            return Some(format!("bread:stairs_{facing}{tail}"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_maps_to_cardinal_facing() {
        assert_eq!(facing_from_yaw(0.0), "north");
        assert_eq!(facing_from_yaw(std::f32::consts::FRAC_PI_2), "west");
        assert_eq!(facing_from_yaw(std::f32::consts::PI), "south");
        assert_eq!(facing_from_yaw(-std::f32::consts::FRAC_PI_2), "east");
    }

    #[test]
    fn fixture_stair_names_are_rewritten() {
        assert_eq!(
            oriented_fixture_name("bread:stairs_north", "east"),
            Some("bread:stairs_east".to_owned())
        );
        assert_eq!(
            oriented_fixture_name("bread:stairs_south_inner_left", "west"),
            Some("bread:stairs_west_inner_left".to_owned())
        );
        assert_eq!(oriented_fixture_name("bread:stone", "east"), None);
    }

    #[test]
    fn directional_properties_are_rewritten() {
        assert_eq!(
            oriented_state_name("bread:stairs[weirdo_direction=north]", "east"),
            Some("bread:stairs[weirdo_direction=east]".to_owned())
        );
        assert_eq!(
            oriented_state_name(
                "minecraft:oak_door[minecraft:cardinal_direction=north,open_bit=false]",
                "south"
            ),
            Some(
                "minecraft:oak_door[minecraft:cardinal_direction=south,open_bit=false]".to_owned()
            )
        );
        assert_eq!(oriented_state_name("minecraft:stone", "east"), None);
    }
}
