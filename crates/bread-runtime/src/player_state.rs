//! Player/inventory persistence (`BREADP01`).
//!
//! Stores the authoritative player pose plus the nine-slot hotbar by canonical
//! state name (ids are not portable across registries). This is BREAD-defined
//! gameplay persistence; it does not imply Bedrock save-format compatibility.

use bread_world::StateRegistry;

use crate::error::RuntimeError;
use crate::interaction::{
    HOTBAR_SLOTS, Inventory, ItemKind, ItemStack, MAX_STACK, ToolKind, ToolStack, ToolTier,
};
use crate::player::Player;

const MAGIC: &[u8; 8] = b"BREADP01";
const VERSION: u16 = 2;

#[derive(Debug, thiserror::Error)]
pub enum PlayerStateError {
    #[error("invalid player state: {0}")]
    Invalid(String),
}

/// Decoded player + hotbar.
pub struct SavedPlayer {
    pub player: Player,
    pub inventory: Inventory,
}

pub fn encode_player_state(
    registry: &StateRegistry,
    player: &Player,
    inventory: &Inventory,
) -> Result<Vec<u8>, RuntimeError> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    put_u16(&mut out, VERSION);
    for value in player.position {
        put_f64(&mut out, value);
    }
    for value in player.velocity {
        put_f64(&mut out, value);
    }
    put_f32(&mut out, player.yaw);
    put_f32(&mut out, player.pitch);
    out.push(u8::from(player.on_ground));
    out.push(inventory.selected_index() as u8);
    for index in 0..HOTBAR_SLOTS {
        match inventory.slot_stack(index) {
            Some(stack) => match stack.kind {
                ItemKind::Block(state) => {
                    out.push(1);
                    let name = registry
                        .state(state)
                        .map(|s| s.name.clone())
                        .ok_or_else(|| {
                            RuntimeError::Args(format!(
                                "inventory slot {index} references unregistered state {}",
                                state.0
                            ))
                        })?;
                    put_str(&mut out, &name);
                    out.push(stack.count);
                }
                ItemKind::Tool(tool) => {
                    out.push(2);
                    out.push(tool_kind_code(tool.kind));
                    out.push(tool_tier_code(tool.tier));
                    put_u16(&mut out, tool.durability);
                }
            },
            None => out.push(0),
        }
    }
    Ok(out)
}

pub fn decode_player_state(
    bytes: &[u8],
    registry: &StateRegistry,
) -> Result<SavedPlayer, PlayerStateError> {
    let mut r = Reader { bytes, at: 0 };
    if r.bytes(8)? != MAGIC {
        return Err(invalid("bad magic"));
    }
    let version = r.u16()?;
    if !(1..=VERSION).contains(&version) {
        return Err(invalid("unsupported version"));
    }
    let mut position = [0.0; 3];
    for value in &mut position {
        *value = r.f64()?;
    }
    let mut velocity = [0.0; 3];
    for value in &mut velocity {
        *value = r.f64()?;
    }
    let yaw = r.f32()?;
    let pitch = r.f32()?;
    let on_ground = match r.u8()? {
        0 => false,
        1 => true,
        _ => return Err(invalid("invalid on_ground flag")),
    };
    if !position.iter().all(|v| v.is_finite())
        || !velocity.iter().all(|v| v.is_finite())
        || !yaw.is_finite()
        || !pitch.is_finite()
    {
        return Err(invalid("non-finite player state"));
    }
    let selected = r.u8()? as usize;
    if selected >= HOTBAR_SLOTS {
        return Err(invalid("selected slot out of range"));
    }
    let mut slots: [Option<ItemStack>; HOTBAR_SLOTS] = [None; HOTBAR_SLOTS];
    for slot in &mut slots {
        match r.u8()? {
            0 => {}
            1 => {
                let name = r.string()?;
                let state = registry
                    .find(&name)
                    .ok_or_else(|| invalid(&format!("unknown state `{name}`")))?;
                let count = r.u8()?;
                if count == 0 || count > MAX_STACK {
                    return Err(invalid("invalid stack count"));
                }
                *slot = ItemStack::block(state, count);
            }
            2 if version >= 2 => {
                let kind = tool_kind_from(r.u8()?).ok_or_else(|| invalid("unknown tool kind"))?;
                let tier = tool_tier_from(r.u8()?).ok_or_else(|| invalid("unknown tool tier"))?;
                let durability = r.u16()?;
                if durability == 0 || durability > tier.max_durability() {
                    return Err(invalid("invalid tool durability"));
                }
                *slot = Some(ItemStack {
                    kind: ItemKind::Tool(ToolStack {
                        kind,
                        tier,
                        durability,
                    }),
                    count: 1,
                });
            }
            _ => return Err(invalid("invalid slot flag")),
        }
    }
    if r.at != bytes.len() {
        return Err(invalid("trailing bytes"));
    }
    let mut inventory = Inventory::with_items(slots);
    if !inventory.select(selected) {
        return Err(invalid("selected slot out of range"));
    }
    Ok(SavedPlayer {
        player: Player {
            position,
            velocity,
            yaw,
            pitch,
            on_ground,
        },
        inventory,
    })
}

fn tool_kind_code(kind: ToolKind) -> u8 {
    match kind {
        ToolKind::Pickaxe => 0,
        ToolKind::Axe => 1,
        ToolKind::Shovel => 2,
    }
}

fn tool_kind_from(code: u8) -> Option<ToolKind> {
    match code {
        0 => Some(ToolKind::Pickaxe),
        1 => Some(ToolKind::Axe),
        2 => Some(ToolKind::Shovel),
        _ => None,
    }
}

fn tool_tier_code(tier: ToolTier) -> u8 {
    match tier {
        ToolTier::Wood => 0,
        ToolTier::Stone => 1,
        ToolTier::Iron => 2,
        ToolTier::Diamond => 3,
    }
}

fn tool_tier_from(code: u8) -> Option<ToolTier> {
    match code {
        0 => Some(ToolTier::Wood),
        1 => Some(ToolTier::Stone),
        2 => Some(ToolTier::Iron),
        3 => Some(ToolTier::Diamond),
        _ => None,
    }
}

fn invalid(message: &str) -> PlayerStateError {
    PlayerStateError::Invalid(message.to_owned())
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_f64(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8], PlayerStateError> {
        let end = self
            .at
            .checked_add(n)
            .filter(|e| *e <= self.bytes.len())
            .ok_or_else(|| invalid("truncated"))?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, PlayerStateError> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, PlayerStateError> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, PlayerStateError> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, PlayerStateError> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, PlayerStateError> {
        Ok(f64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String, PlayerStateError> {
        let len = self.u32()? as usize;
        let raw = self.bytes(len)?;
        String::from_utf8(raw.to_vec()).map_err(|_| invalid("non-UTF-8 state name"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> StateRegistry {
        let mut r = StateRegistry::new();
        for name in ["minecraft:air", "minecraft:stone", "minecraft:dirt"] {
            r.register(name).unwrap();
        }
        r
    }

    fn inventory(reg: &StateRegistry) -> Inventory {
        Inventory::with_stacks([
            Some((reg.find("minecraft:stone").unwrap(), 64)),
            None,
            Some((reg.find("minecraft:dirt").unwrap(), 7)),
            None,
            None,
            None,
            None,
            None,
            None,
        ])
    }

    #[test]
    fn player_and_hotbar_roundtrip_deterministically() {
        let reg = registry();
        let mut inv = inventory(&reg);
        inv.select(2);
        let mut player = Player::new([1.5, 64.0, -2.5]);
        player.velocity = [0.25, -1.0, 0.5];
        player.yaw = 1.25;
        player.pitch = -0.5;
        player.on_ground = true;
        let bytes = encode_player_state(&reg, &player, &inv).unwrap();
        let saved = decode_player_state(&bytes, &reg).unwrap();
        assert_eq!(saved.player, player);
        assert_eq!(saved.inventory, inv);
        assert_eq!(saved.inventory.selected_index(), 2);
        assert_eq!(
            encode_player_state(&reg, &saved.player, &saved.inventory).unwrap(),
            bytes
        );
    }

    #[test]
    fn tool_stack_and_durability_roundtrip() {
        let reg = registry();
        let mut inv = Inventory::with_items([
            Some(ItemStack::block(reg.find("minecraft:stone").unwrap(), 12).unwrap()),
            Some(ItemStack {
                kind: ItemKind::Tool(ToolStack {
                    kind: ToolKind::Pickaxe,
                    tier: ToolTier::Iron,
                    durability: 77,
                }),
                count: 1,
            }),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ]);
        inv.select(1);
        let player = Player::new([1.0, 2.0, 3.0]);
        let bytes = encode_player_state(&reg, &player, &inv).unwrap();
        let saved = decode_player_state(&bytes, &reg).unwrap();
        assert_eq!(saved.inventory, inv);
        assert_eq!(
            saved
                .inventory
                .selected_stack()
                .unwrap()
                .tool_stack()
                .unwrap()
                .durability,
            77
        );
        assert_eq!(
            encode_player_state(&reg, &saved.player, &saved.inventory).unwrap(),
            bytes
        );
    }

    #[test]
    fn corrupted_or_unknown_state_fails() {
        let reg = registry();
        let inv = inventory(&reg);
        let player = Player::new([0.0; 3]);
        let bytes = encode_player_state(&reg, &player, &inv).unwrap();
        for cut in [0, 1, 8, 16, bytes.len() - 1] {
            assert!(decode_player_state(&bytes[..cut], &reg).is_err());
        }
        let mut empty = StateRegistry::new();
        empty.register("minecraft:air").unwrap();
        assert!(decode_player_state(&bytes, &empty).is_err());
    }
}
