//! Items, workstations and rider interactions for the Magic Brooms content pack.
use super::{Game, Hit};
use horizon_assets::item_model::DisplayContext;
use horizon_client::{
    collisions::{SceneCollisions, no_collision_empty},
    effects::EffectInstance,
    items::ItemStack,
    mobs::{
        Damage, DamageKind, Mob,
        magic_brooms::{Family, Flight, NAMESPACE, STALL_TICKS, Variant, rack_facing, rack_marker, stored_rack_slot},
    },
    particles::{ParticleOptions, ParticleType},
    text::Text,
};
use horizon_core::{
    geometry::{Aabb, Vec3},
    position::BlockPos,
    random::RandomSource,
};
use horizon_world::registry::{BlockRegistry, BlockStateId};
use std::{borrow::Cow, sync::Arc};

// Lunatic's synced passive-spell attachment. Only this passive is used by brooms.
type PassiveLevels = std::collections::BTreeMap<String, u8>;
static PASSIVES: mod_api::AttachmentType<PassiveLevels> = mod_api::AttachmentType {
    namespace: "lunatic",
    name: "passive_spells",
    default: PassiveLevels::new,
    codec: Some(mod_api::AttachmentCodec {
        encode: |levels| Ok(levels.iter().map(|(id, &level)| {
            (id.as_str().into(), mod_api::Tag::Byte(level as i8))
        }).collect()),
        decode: |raw| Ok(raw.iter().filter_map(|(key, tag)| {
            let mod_api::Tag::Byte(level @ 1..=5) = *tag else { return None };
            Some((key.to_string().ok()?, level as u8))
        }).collect()),
    }),
    copy_on_death: true,
    sync: true,
};

const FAMILY_NAMES: [&str; 6] = ["fire", "ice", "lightning", "ender", "grove", "tide"];
const CATALYSTS: [&str; 6] = [
    "minecraft:blaze_powder",
    "minecraft:packed_ice",
    "minecraft:redstone",
    "minecraft:chorus_fruit",
    "minecraft:vine",
    "minecraft:prismarine",
];
const UPGRADES: [&str; 6] = [
    "minecraft:magma_cream",
    "minecraft:blue_ice",
    "minecraft:lightning_rod",
    "minecraft:ender_eye",
    "minecraft:emerald",
    "minecraft:heart_of_the_sea",
];

pub(super) fn scribing_contents(
    registry: &BlockRegistry,
    state: BlockStateId,
) -> Option<ItemStack> {
    let state = registry.state(state)?;
    if state.name != "horizon_magic_brooms:scroll_table" {
        return None;
    }
    let stage = state.properties.get("stage")?.as_str();
    match stage {
        "paper" => Some(ItemStack::new("minecraft:paper", 1)),
        family if FAMILY_NAMES.contains(&family) => {
            Some(ItemStack::new(&format!("{NAMESPACE}:{family}_scroll"), 1))
        }
        _ => None,
    }
}

fn family_name(family: Family) -> &'static str {
    match family {
        Family::Magic => "magic",
        Family::Fire => "fire",
        Family::Ice => "ice",
        Family::Lightning => "lightning",
        Family::Ender => "ender",
        Family::Grove => "grove",
        Family::Tide => "tide",
    }
}

#[derive(Clone, Copy)]
enum StationCue {
    Paper,
    Wood,
    Bristles,
    Infuse,
    Upgrade,
    Assembled,
    Collect,
}

impl StationCue {
    fn sound(self) -> (&'static str, f32, i32) {
        match self {
            Self::Paper => ("minecraft:item.book.page_turn", 1.08, 5),
            Self::Wood => ("minecraft:block.wood.place", 0.82, 7),
            Self::Bristles => ("minecraft:block.grass.place", 0.72, 7),
            Self::Infuse => ("minecraft:block.enchantment_table.use", 1.15, 14),
            Self::Upgrade => ("minecraft:block.amethyst_block.chime", 1.3, 14),
            Self::Assembled => ("minecraft:block.smithing_table.use", 1.15, 17),
            Self::Collect => ("minecraft:entity.experience_orb.pickup", 1.28, 10),
        }
    }

    fn particle(self, family: &str) -> ParticleType {
        match self {
            Self::Paper | Self::Wood | Self::Bristles => ParticleType::Smoke,
            _ => match family {
                "fire" => ParticleType::Flame,
                "ice" => ParticleType::Snowflake,
                "lightning" => ParticleType::ElectricSpark,
                "ender" => ParticleType::DragonBreath,
                "grove" => ParticleType::HappyVillager,
                "tide" => ParticleType::Splash,
                _ => ParticleType::Enchant,
            },
        }
    }
}

impl Game<'_> {
    fn broom_space(&self, p: Vec3, height: f64) -> bool {
        let (x, y, z) = (p.x, p.y, p.z);
        let bounds = Aabb::new(
            Vec3::new(x - 0.45, y, z - 0.45),
            Vec3::new(x + 0.45, y + height, z + 0.45),
        );
        let mut scene = SceneCollisions {
            world: &self.world,
            binding: self.collision,
            subject: None,
        };
        self.world
            .chunks
            .get(&((x.floor() as i32) >> 4, (z.floor() as i32) >> 4))
            .is_some()
            && no_collision_empty(&mut scene, bounds)
    }

    fn place_broom_at(&mut self, mut stack: ItemStack, position: Vec3, rack: bool) -> bool {
        let at = [position.x, position.y, position.z];
        let Some(id) = self.spawn_mob(&stack.item, at, true, super::creatures::SpawnSite::Plain) else {
            return false;
        };
        let Some(broom) = self.mobs.iter_mut().find(|mob| mob.id == id) else {
            return false;
        };
        broom.yaw = self.yaw;
        broom.head_yaw = self.yaw;
        broom.body_yaw = self.yaw;
        broom.previous_yaw = self.yaw;
        broom.previous_body_yaw = self.yaw;
        broom.no_ai = true;
        broom.no_gravity = rack;
        stack.count = 1;
        broom.extra.set_main_hand_stack(Some(stack));
        self.consume_held();
        self.swing_arm();
        self.broom_sound(at, "minecraft:block.wood.place", 1.15);
        true
    }

    pub(super) fn use_magic_broom(&mut self, stack: &ItemStack) -> bool {
        if Variant::of(&stack.item).is_none() || self.riding.is_some() {
            return false;
        }
        let Some(player) = self.player.as_ref() else {
            return false;
        };
        let yaw = f64::from(self.yaw).to_radians();
        let position =
            player
                .position
                .add_vector(Vec3::new(-yaw.sin() * 1.4, 0.2, yaw.cos() * 1.4));
        if !self.broom_space(position, 0.45) {
            self.use_failed = true;
            return true;
        }
        self.place_broom_at(stack.clone(), position, false)
    }

    fn recover_magic_broom(&mut self, index: usize) {
        let broom = &mut self.mobs[index];
        let stack = broom
            .extra
            .main_hand_stack()
            .cloned()
            .unwrap_or_else(|| ItemStack::new(&broom.kind.id, 1));
        let at = [broom.position.x, broom.position.y, broom.position.z];
        broom.removed = true;
        if let Some(left) = self.add_stack_to_inventory(stack) {
            self.spawn_item(left, at, [0.0, 0.15, 0.0], 10);
        }
        self.swing_arm();
        self.broom_sound(at, "minecraft:item.armor.equip_leather", 1.15);
    }

    pub(super) fn interact_magic_broom(&mut self, index: usize) -> bool {
        let broom = &self.mobs[index];
        if Variant::of(&broom.kind.id).is_none() {
            return false;
        }
        if !broom.alive()
            || broom.removed
            || broom.rider.is_some()
            || self.ridden_by_guest(broom.id)
        {
            return true;
        }
        let sneaking = self.keys.held(super::Mapping::Sneak);
        if sneaking || broom.no_gravity {
            self.recover_magic_broom(index);
        } else if self.riding.is_none()
            && self.broom_space(broom.position, 1.7)
            && self.native_may_board(broom.id)
        {
            let id = self.mobs[index].id;
            self.mount.reset_jump();
            self.start_riding(id);
            self.position_rider();
            self.swing_arm();
        }
        true
    }

    fn set_broom_stage(&mut self, hit: &Hit, stage: &str) -> bool {
        let registry = &self.pack.assets.registry;
        let [x, y, z] = hit.pos;
        let Some(mut state) = registry.state(self.world.block(x, y, z)).cloned() else {
            return false;
        };
        state.properties.insert("stage".into(), stage.into());
        let Some(next) = registry.id(&state) else {
            return false;
        };
        self.with_level(|b, level, ticks| {
            b.set_block(level, ticks, BlockPos::new(x, y, z), next, 3)
        })
    }

    pub(super) fn use_broom_station(&mut self, hit: &Hit) -> bool {
        let [x, y, z] = hit.pos;
        let Some(state) = self.pack.assets.registry.state(self.world.block(x, y, z)) else {
            return false;
        };
        let Some(station) = state.name.strip_prefix("horizon_magic_brooms:") else {
            return false;
        };
        let held = self.held().cloned();
        let item = held.as_ref().map_or("", |s| s.item.as_ref());
        if station == "broom_rack" {
            return self.use_broom_rack(hit, held);
        }
        let stage = state
            .properties
            .get("stage")
            .map_or("empty", String::as_str);
        let catalyst = CATALYSTS
            .iter()
            .position(|id| *id == item)
            .map(|i| FAMILY_NAMES[i]);
        let (next, result, notice, cue) = match (station, stage, item) {
            ("scroll_table", "empty", "minecraft:paper") => (
                Cow::Borrowed("paper"),
                None,
                "Paper placed. Add a magical catalyst.",
                StationCue::Paper,
            ),
            ("scroll_table", "paper", _) if catalyst.is_some() => (
                Cow::Borrowed(catalyst.unwrap()),
                None,
                "The scroll is inscribed. Use an empty hand to collect it.",
                StationCue::Infuse,
            ),
            ("scroll_table", family, "") if FAMILY_NAMES.contains(&family) => (
                Cow::Borrowed("empty"),
                Some(format!("{NAMESPACE}:{family}_scroll")),
                "Scroll collected.",
                StationCue::Collect,
            ),
            ("broom_workbench", "empty", wood)
                if wood == "minecraft:stick"
                    || self.items().item_in_tag("minecraft:logs", wood)
                    || self.items().item_in_tag("minecraft:planks", wood) =>
            {
                (
                    Cow::Borrowed("handle"),
                    None,
                    "Handle mounted. Add a Hay Bale.",
                    StationCue::Wood,
                )
            }
            ("broom_workbench", "handle", "minecraft:hay_block") => (
                Cow::Borrowed("bristles"),
                None,
                "Bristles mounted. Empty hand: finish | Catalyst: infuse.",
                StationCue::Bristles,
            ),
            ("broom_workbench", "bristles", _) if catalyst.is_some() => (
                Cow::Borrowed(catalyst.unwrap()),
                None,
                "Infusion complete. Empty hand: finish | Upgrade material: improve.",
                StationCue::Infuse,
            ),
            ("broom_workbench", family, "") if family != "empty" && family != "handle" => {
                let variant = if family == "bristles" {
                    "magic"
                } else {
                    family
                };
                (
                    Cow::Borrowed("empty"),
                    Some(format!("{NAMESPACE}:broom_{variant}")),
                    "Broom assembled!",
                    StationCue::Assembled,
                )
            }
            ("broom_workbench", family, _)
                if (family == "bristles" && item == "minecraft:diamond")
                    || FAMILY_NAMES
                        .iter()
                        .zip(UPGRADES)
                        .any(|(&name, upgrade)| name == family && upgrade == item) =>
            {
                let variant = if family == "bristles" {
                    "magic"
                } else {
                    family
                };
                (
                    Cow::Owned(format!("{variant}_upgraded")),
                    None,
                    "Upgrade installed. Use an empty hand to finish.",
                    StationCue::Upgrade,
                )
            }
            ("scroll_table", stage, _) => {
                self.broom_notice(match stage {
                    "empty" => "Place Paper on the table first.",
                    "paper" => "Use Blaze Powder, Packed Ice, Redstone, Chorus Fruit, Vines, or Prismarine.",
                    _ => "Use an empty hand to collect the finished scroll.",
                });
                return true;
            }
            ("broom_workbench", stage, _) => {
                self.broom_notice(match stage {
                    "empty" => "Use any wood block to shape the broom handle.",
                    "handle" => "Add a Hay Bale to form the bristles.",
                    stage if stage.ends_with("_upgraded") => {
                        "Use an empty hand to collect the finished broom."
                    }
                    _ => "Empty hand: finish | Valid catalyst: infuse or upgrade.",
                });
                return true;
            }
            _ => return false,
        };
        let family = if next.as_ref() == "empty" {
            stage
        } else {
            next.as_ref()
        }
        .trim_end_matches("_upgraded");
        let particle = cue.particle(family);
        let float_height = if station == "scroll_table" { 0.55 } else { 0.9 };
        let at = [
            f64::from(x) + 0.5,
            f64::from(y) + float_height,
            f64::from(z) + 0.5,
        ];
        if self.set_broom_stage(hit, &next) {
            if let Some(result) = result {
                let stack = ItemStack::new(&result, 1);
                if let Some(left) = self.add_stack_to_inventory(stack) {
                    self.spawn_item(left, at, [0.0, 0.15, 0.0], 10);
                }
            } else {
                self.consume_held();
            }
            let (sound, pitch, count) = cue.sound();
            self.broom_station_effect(at, particle, count, sound, pitch);
            self.broom_notice(notice);
            self.swing_arm();
        }
        true
    }

    fn use_broom_rack(&mut self, hit: &Hit, held: Option<ItemStack>) -> bool {
        let pos = hit.pos;
        let Some(facing) = rack_facing(&self.pack.assets.registry, &self.world, pos) else {
            return false;
        };
        let x = hit.point[0] - f64::from(pos[0]) - 0.5;
        let z = hit.point[2] - f64::from(pos[2]) - 0.5;
        let across = match facing {
            "east" => z,
            "south" => -x,
            "west" => -z,
            _ => x,
        };
        let preferred = if across > 0.18 {
            0
        } else if across < -0.18 {
            2
        } else {
            1
        };
        let mut slots = [None; 3];
        for (index, mob) in self.mobs.iter().enumerate() {
            if !mob.removed
                && mob.alive()
                && Variant::of(&mob.kind.id).is_some()
                && let Some((anchor, slot)) = stored_rack_slot(mob)
                && anchor == pos
            {
                slots[slot] = Some(index);
            }
        }
        if let Some(stack) = held {
            if Variant::of(&stack.item).is_none() {
                self.broom_notice("Hold a broom or use an empty hand to retrieve one.");
            } else if let Some(slot) = std::iter::once(preferred)
                .chain(0..slots.len())
                .find(|&slot| slots[slot].is_none())
            {
                if self.place_broom_at(stack, rack_marker(pos, slot), true) {
                    self.broom_notice("Broom placed on the rack.");
                } else {
                    self.broom_notice("The broom could not be placed.");
                }
            } else {
                self.broom_notice("The rack is full.");
            }
        } else if let Some(index) =
            slots[preferred].or_else(|| slots.into_iter().rev().flatten().next())
        {
            self.recover_magic_broom(index);
            self.broom_notice("Broom recovered.");
        } else {
            self.broom_notice("That rack slot is empty.");
        }
        true
    }

    fn broom_notice(&mut self, message: &str) {
        self.send_overlay_message(Text::literal(message));
    }

    fn broom_station_effect(
        &mut self,
        at: [f64; 3],
        particle: ParticleType,
        count: i32,
        sound: &str,
        pitch: f32,
    ) {
        self.lan_send_particles(super::lan_particles::QueuedParticle {
            dimension: self.dim.id(),
            options: ParticleOptions::simple(particle),
            state: None,
            at,
            spread: [0.23, 0.18, 0.23],
            speed: [0.025; 3],
            count,
            randomization: 0,
        });
        self.broom_sound(at, sound, pitch);
    }

    fn broom_sound(&mut self, at: [f64; 3], sound: &str, pitch: f32) {
        self.audio.play(sound, Some(at), 0.85, pitch);
        self.creatures
            .lan_sounds
            .push(super::creatures::NativeSound {
                dimension: self.dim.id(),
                sound: sound.into(),
                at,
                source: 4,
                volume: 0.85,
                pitch,
                seed: horizon_core::random::RandomSource::next_long(&mut self.world.random),
                except: None,
                entity: None,
            });
    }

    fn broom_mastery(&self) -> u8 {
        let holder = self.remote.as_ref().map(|remote| mod_api::Holder::Player(remote.profile()));
        let attachments = match (&self.remote, holder) {
            (Some(remote), Some(holder)) => remote.attachments.get(&holder),
            _ => Some(&self.player_state.attachments),
        };
        attachments
            .and_then(|map| map.entry(PASSIVES.namespace, PASSIVES.name).ok().flatten())
            .and_then(|entry| entry.read(&PASSIVES).ok())
            .and_then(|levels| levels.get("lunatic:broom_mastery"))
            .copied()
            .unwrap_or(0)
    }

    /// Run once on the authoritative rider's turn, before its mount handles input.
    /// False means the rider was sent through the normal dismount path.
    pub(super) fn tick_broom_flight(&mut self, index: usize) -> bool {
        if self.remote.is_some() || Variant::of(&self.mobs[index].kind.id).is_none() {
            return true;
        }
        let rider = self.native_acting_id();
        let mastery = self.broom_mastery();
        let broom = &mut self.mobs[index];
        let moving = broom.position.subtract(broom.previous).length_squared() > 0.0001;
        let flight = &mut broom.extra.broom_flight;
        if flight.as_ref().is_none_or(|flight| flight.rider != rider) {
            *flight = Some(Flight {
                rider,
                mastery,
                untrained_ticks: 60 + self.world.random.next_int_bound(81).unwrap_or(0) as u8,
                moving_ticks: 0,
                stall_ticks: None,
            });
        }
        let flight = flight.as_mut().unwrap();
        flight.mastery = mastery;
        if let Some(elapsed) = &mut flight.stall_ticks {
            *elapsed = elapsed.saturating_add(1).min(STALL_TICKS);
            if *elapsed == STALL_TICKS {
                let at = self.mobs[index].center();
                self.dismount_mount();
                if self.riding.is_none() {
                    self.broom_station_effect(
                        at, ParticleType::Poof, 16,
                        "minecraft:block.fire.extinguish", 0.83,
                    );
                    return false;
                }
            }
            return true;
        }
        if mastery == 0 {
            if flight.untrained_ticks == 0 {
                self.stall_broom(index);
                return true;
            }
            flight.untrained_ticks -= 1;
        }
        if self.experience.level == 0 && self.experience.progress <= 0.0 {
            self.stall_broom(index);
            return true;
        }
        flight.moving_ticks += u8::from(moving);
        if flight.moving_ticks >= 20 * (2 + mastery) {
            flight.moving_ticks = 0;
            let exhausted = self.spend_broom_xp();
            if self.wear_broom(index) {
                return false;
            }
            if exhausted {
                self.stall_broom(index);
            }
        }
        true
    }

    /// Wear the placed item as well as the inventory stack it turns back into.
    /// A broken broom is removed, with the normal dismount and item break cue.
    fn wear_broom(&mut self, index: usize) -> bool {
        let broom = &self.mobs[index];
        let mut stack = broom.extra.main_hand_stack().cloned()
            .unwrap_or_else(|| ItemStack::new(&broom.kind.id, 1));
        let max = self.items().stack_max_damage(&stack);
        if max == 0 {
            return false;
        }
        stack.damage = stack.damage.saturating_add(1);
        if stack.damage < max {
            self.mobs[index].extra.set_main_hand_stack(Some(stack));
            return false;
        }
        let at = broom.center();
        self.dismount_mount();
        self.mobs[index].removed = true;
        self.broom_station_effect(at, ParticleType::Poof, 16, "minecraft:entity.item.break", 1.0);
        true
    }

    fn stall_broom(&mut self, index: usize) {
        let broom = &mut self.mobs[index];
        broom.extra.broom_flight.as_mut().unwrap().stall_ticks = Some(0);
        let at = broom.center();
        self.broom_station_effect(
            at, ParticleType::Smoke, 12, "minecraft:block.redstone_torch.burnout", 0.8,
        );
    }

    /// Spend a tenth of a level, retaining the rest of the XP bar. Returns true
    /// when there is no experience left to power the broom.
    fn spend_broom_xp(&mut self) -> bool {
        let old_level = self.experience.level;
        let remaining = f64::from(self.experience.progress) - 0.1;
        // XP progress is an f32. Snap the small residue left after ten payments.
        const EPSILON: f64 = 0.000001;
        if remaining >= -EPSILON {
            self.experience.progress = if remaining < EPSILON { 0.0 } else { remaining as f32 };
        } else if old_level > 0 {
            self.experience.level -= 1;
            self.experience.progress = (1.0 + remaining) as f32;
            self.native_player_level_changed(old_level);
        } else {
            self.experience.progress = 0.0;
        }
        self.experience.level == 0 && self.experience.progress == 0.0
    }

    pub(super) fn has_broom_night_vision(&self) -> bool {
        self.broom_mastery() >= 2 && self.mount_index()
            .map(|index| &self.mobs[index])
            .is_some_and(|broom| {
                broom.alive() && Variant::of(&broom.kind.id).is_some_and(|variant| variant.upgraded)
            })
    }

    pub(super) fn magic_broom_passives(&mut self, index: usize) {
        let broom = &self.mobs[index];
        let Some(variant) = Variant::of(&broom.kind.id) else {
            return;
        };
        if self.broom_mastery() < 2
            || broom.extra.broom_flight.as_ref().is_some_and(|flight| flight.stall_ticks.is_some())
        {
            return;
        }
        let tick = self.world.game_time;
        if tick % 20 == 0 {
            if variant.family == Family::Tide {
                self.add_player_effect(
                    EffectInstance::new("water_breathing", 45, 0).with_flags(false, false),
                );
            }
        }
        if variant.family == Family::Grove && tick % (if variant.upgraded { 80 } else { 100 }) == 0
        {
            self.add_player_effect(
                EffectInstance::new(
                    "regeneration",
                    if variant.upgraded { 45 } else { 35 },
                    i32::from(variant.upgraded),
                )
                .with_flags(false, false),
            );
        }
    }

    pub(super) fn use_broom_scroll(&mut self, stack: &ItemStack) -> bool {
        let Some(index) = self.mount_index() else {
            return false;
        };
        let Some(variant) = Variant::of(&self.mobs[index].kind.id) else {
            return false;
        };
        if variant.family == Family::Magic
            || stack.item.as_ref() != format!("{NAMESPACE}:{}_scroll", family_name(variant.family))
        {
            return false;
        }
        if self.broom_mastery() < 2 {
            self.send_overlay_message(Text::tr("horizon.broom.requires_mastery", &[]));
            return true;
        }
        if self.mobs[index].extra.broom_flight.as_ref().is_some_and(|flight| flight.stall_ticks.is_some()) {
            return true;
        }
        let at = self.mobs[index].position;
        let id = self.mobs[index].id;
        if variant.family == Family::Ender {
            let yaw = f64::from(self.yaw).to_radians();
            let pitch = f64::from(self.pitch).to_radians();
            let direction = Vec3::new(
                -yaw.sin() * pitch.cos(),
                -pitch.sin(),
                yaw.cos() * pitch.cos(),
            );
            let max = if variant.upgraded { 36 } else { 24 };
            let target = (4..=max)
                .rev()
                .map(|step| at.add_vector(direction.scale(f64::from(step) * 0.5)))
                .find(|&p| self.broom_space(p, 1.7));
            let Some(target) = target else {
                self.use_failed = true;
                return true;
            };
            self.mobs[index].position = target;
            self.mobs[index].previous = target;
            self.mobs[index].velocity = direction
                .scale(if variant.upgraded { 0.38 } else { 0.24 })
                .add_vector(Vec3::new(
                    0.0,
                    if variant.upgraded { 0.08 } else { 0.04 },
                    0.0,
                ));
            self.position_rider();
        } else {
            if variant.family == Family::Lightning {
                let rays = if variant.upgraded { 7 } else { 3 };
                for ray in 0..rays {
                    let angle = std::f64::consts::TAU * f64::from(ray) / f64::from(rays);
                    let point = [at.x + angle.cos() * 4.6, at.y, at.z + angle.sin() * 4.6];
                    let pos = point.map(|v| v.floor() as i32);
                    if self.lightning_strike_allowed(self.lan_acting_uuid, pos, "magic_broom") {
                        self.spawn_bolt(point, false);
                        if let Some(bolt) = self.bolts.last_mut() {
                            bolt.cause = Some(self.lan_acting);
                        }
                    }
                }
            }
            if variant.family == Family::Tide {
                self.add_player_effect(
                    EffectInstance::new(
                        "water_breathing",
                        if variant.upgraded { 520 } else { 360 },
                        0,
                    )
                    .with_flags(false, false),
                );
            }
            let (radius, particle) = match variant.family {
                Family::Fire => (
                    if variant.upgraded { 60.0 } else { 30.0 },
                    ParticleType::Flame,
                ),
                Family::Ice => (
                    if variant.upgraded { 20.0 } else { 15.0 },
                    ParticleType::Snowflake,
                ),
                Family::Lightning => (6.2, ParticleType::ElectricSpark),
                Family::Grove => (
                    if variant.upgraded { 9.0 } else { 6.0 },
                    ParticleType::HappyVillager,
                ),
                Family::Tide => (
                    if variant.upgraded { 14.0 } else { 10.0 },
                    ParticleType::Splash,
                ),
                _ => unreachable!(),
            };
            if variant.family == Family::Grove {
                self.add_player_effect(EffectInstance::new(
                    "regeneration",
                    100,
                    i32::from(variant.upgraded),
                ));
            }
            let yaw = f64::from(self.yaw.to_radians());
            let forward = Vec3::new(-yaw.sin(), 0.0, yaw.cos());
            let attack = self.combat.attack();
            for mob in &mut self.mobs {
                if !mob.alive() || mob.id == id || Variant::of(&mob.kind.id).is_some() {
                    continue;
                }
                let delta = mob.position.subtract(at);
                let affected = if variant.family == Family::Tide {
                    let reach = if variant.upgraded { 22.0 } else { 16.0 };
                    let along = delta.x * forward.x + delta.z * forward.z;
                    let cross = delta.x * forward.z - delta.z * forward.x;
                    (0.0..=reach).contains(&along) && cross.abs() <= 4.0 && delta.y.abs() <= 3.0
                } else {
                    delta.length_squared() <= radius * radius
                };
                if !affected {
                    continue;
                }
                match variant.family {
                    Family::Fire => {
                        mob.fire_ticks =
                            mob.fire_ticks.max(if variant.upgraded { 160 } else { 100 });
                        mob.damage(
                            crate::game::entity::damage_level_of!(self, attack),
                            if variant.upgraded { 6.0 } else { 4.0 },
                            Damage::of(DamageKind::Magic),
                        );
                    }
                    Family::Ice => {
                        mob.damage(
                            crate::game::entity::damage_level_of!(self, attack),
                            if variant.upgraded { 3.0 } else { 2.0 },
                            Damage::of(DamageKind::Magic),
                        );
                        mob.add_effect("slowness", 100, if variant.upgraded { 2 } else { 1 });
                    }
                    Family::Grove if mob.hostile() => {
                        mob.add_effect("slowness", 60, 0);
                    }
                    Family::Grove => mob.heal(&self.loop_context, if variant.upgraded { 4.0 } else { 2.0 }),
                    Family::Tide => {
                        mob.velocity = mob
                            .velocity
                            .add_vector(forward.scale(0.65))
                            .add_vector(Vec3::new(0.0, 0.25, 0.0));
                        mob.damage(
                            crate::game::entity::damage_level_of!(self, attack),
                            if variant.upgraded { 5.0 } else { 3.0 },
                            Damage::of(DamageKind::Magic),
                        );
                    }
                    _ => {}
                }
            }
            for i in 0..20 {
                let angle = f64::from(i) * std::f64::consts::TAU / 20.0;
                let p = [
                    at.x + angle.cos() * radius.min(8.0),
                    at.y + 0.3,
                    at.z + angle.sin() * radius.min(8.0),
                ];
                self.creatures
                    .lan_particles
                    .push(super::lan_particles::QueuedParticle {
                        dimension: self.dim.id(),
                        options: ParticleOptions::simple(particle),
                        state: None,
                        at: p,
                        spread: [0.15; 3],
                        speed: [0.01; 3],
                        count: 4,
                        randomization: 0,
                    });
            }
        }
        self.consume_held();
        self.add_cooldown(Arc::clone(&stack.item), variant.cooldown());
        self.swing_arm();
        true
    }

    pub(super) fn draw_magic_broom(
        &self,
        mob: &Mob,
        camera: glam::DVec3,
        alpha: f64,
        packed: u32,
        out: &mut Vec<horizon_client::mesher::Vertex>,
    ) -> bool {
        if Variant::of(&mob.kind.id).is_none() {
            return false;
        }
        let mut stack = ItemStack::new(&mob.kind.id, 1);
        if let Some((pos, slot)) = stored_rack_slot(mob)
            && let Some(facing) = rack_facing(&self.pack.assets.registry, &self.world, pos)
        {
            let id = format!("{}_rack", mob.kind.id);
            stack.data_mut().set_other(
                "minecraft:item_model",
                Some(horizon_core::nbt::Tag::String(id.as_str().into())),
            );
            let model = self.resolve_item(&stack, DisplayContext::Fixed, None, mob.id as i32);
            let local_x = (slot as f64 - 1.0) * 0.625;
            let local_z = -0.06;
            let (x, z, yaw): (_, _, f32) = match facing {
                "north" => (-local_x, -local_z, 180.0),
                "east" => (local_z, -local_x, -90.0),
                "west" => (-local_z, local_x, 90.0),
                _ => (local_x, local_z, 0.0),
            };
            let at = glam::DVec3::new(
                f64::from(pos[0]) + 0.5 + x,
                f64::from(pos[1]) + 1.29,
                f64::from(pos[2]) + 0.5 + z,
            );
            let pose = glam::Mat4::from_translation((at - camera).as_vec3())
                * glam::Mat4::from_rotation_y(yaw.to_radians());
            self.submit_item_world(&model, pose, packed, out);
            return true;
        }
        let model = self.resolve_item(&stack, DisplayContext::Fixed, None, mob.id as i32);
        let p = mob
            .previous
            .add_vector(mob.position.subtract(mob.previous).scale(alpha));
        let relative = (glam::DVec3::new(p.x, p.y, p.z) - camera).as_vec3();
        let yaw = mob.yaw.to_radians();
        let lateral = mob.velocity.x * f64::from(yaw.cos()) + mob.velocity.z * f64::from(yaw.sin());
        let pose = glam::Mat4::from_translation(relative)
            * glam::Mat4::from_rotation_y(-(mob.yaw + 180.0).to_radians())
            * glam::Mat4::from_rotation_x(mob.head_pitch.clamp(-19.0, 19.0).to_radians())
            * glam::Mat4::from_rotation_z((lateral as f32 * 1.05).clamp(-0.36, 0.36));
        self.submit_item_world(&model, pose, packed, out);
        true
    }
}
