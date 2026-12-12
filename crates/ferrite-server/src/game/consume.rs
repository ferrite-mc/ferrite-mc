//! `minecraft:consumable`'s `on_consume_effects`, plus the two item components that add their own
//! effects on use (`suspicious_stew_effects`, `ominous_bottle_amplifier`).

use ferrite_entity::effect::{Effect, MobEffectInstance};
use ferrite_item::{Component, ItemStack, component_ids};
use ferrite_nbt::{List, Tag};

/// `OminousBottleAmplifier.EFFECT_DURATION`.
const BAD_OMEN_TICKS: i32 = 120_000;

#[derive(Debug, PartialEq)]
pub(super) enum ConsumeEffect {
    Apply {
        effects: Vec<MobEffectInstance>,
        probability: f32,
    },
    Remove(Vec<Effect>),
    ClearAll,
    TeleportRandomly(f64),
}

fn effect_by_name(name: &str) -> Option<Effect> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    (0..64).map(Effect::from_id).find(|e| e.name() == name)
}

fn number(tag: Option<&Tag>) -> Option<f64> {
    match tag? {
        Tag::Byte(v) => Some(f64::from(*v)),
        Tag::Short(v) => Some(f64::from(*v)),
        Tag::Int(v) => Some(f64::from(*v)),
        Tag::Long(v) => Some(*v as f64),
        Tag::Float(v) => Some(f64::from(*v)),
        Tag::Double(v) => Some(*v),
        _ => None,
    }
}

fn compounds(tag: Option<&Tag>) -> Vec<&ferrite_nbt::Compound> {
    match tag {
        Some(Tag::List(List::Compound(list))) => list.iter().collect(),
        _ => Vec::new(),
    }
}

fn instance(c: &ferrite_nbt::Compound, default_duration: i32) -> Option<MobEffectInstance> {
    let Some(Tag::String(id)) = c.get("id") else {
        return None;
    };
    let flag = |key, default| number(c.get(key)).map_or(default, |v| v != 0.0);
    let mut instance = MobEffectInstance::new(
        effect_by_name(id)?.id(),
        number(c.get("duration")).map_or(default_duration, |v| v as i32),
        number(c.get("amplifier")).map_or(0, |v| v as i32),
    );
    instance.ambient = flag("ambient", false);
    instance.visible = flag("show_particles", true);
    instance.show_icon = flag("show_icon", instance.visible);
    Some(instance)
}

fn opaque(stack: &ItemStack, id: u16) -> Option<Tag> {
    match stack.effective_component(id)? {
        Component::Opaque(tag) => Some(tag),
        _ => None,
    }
}

/// Whether the stack can be used up by drinking or eating even without food or potion data.
pub(super) fn is_consumable(stack: &ItemStack) -> bool {
    stack
        .effective_component(component_ids::CONSUMABLE)
        .is_some()
}

/// Everything that happens to the consumer beyond nutrition and potion contents.
pub(super) fn consume_effects(stack: &ItemStack) -> Vec<ConsumeEffect> {
    let mut out = Vec::new();
    if let Some(Tag::Compound(consumable)) = opaque(stack, component_ids::CONSUMABLE) {
        for entry in compounds(consumable.get("on_consume_effects")) {
            let Some(Tag::String(kind)) = entry.get("type") else {
                continue;
            };
            match kind.strip_prefix("minecraft:").unwrap_or(kind) {
                "apply_effects" => out.push(ConsumeEffect::Apply {
                    effects: compounds(entry.get("effects"))
                        .into_iter()
                        .filter_map(|c| instance(c, 0))
                        .collect(),
                    probability: number(entry.get("probability")).map_or(1.0, |v| v as f32),
                }),
                "remove_effects" => {
                    let names: Vec<&String> = match entry.get("effects") {
                        Some(Tag::String(name)) => vec![name],
                        Some(Tag::List(List::String(names))) => names.iter().collect(),
                        _ => Vec::new(),
                    };
                    out.push(ConsumeEffect::Remove(
                        names
                            .into_iter()
                            .filter_map(|n| effect_by_name(n))
                            .collect(),
                    ));
                }
                "clear_all_effects" => out.push(ConsumeEffect::ClearAll),
                "teleport_randomly" => out.push(ConsumeEffect::TeleportRandomly(
                    number(entry.get("diameter")).unwrap_or(16.0),
                )),
                _ => {}
            }
        }
    }
    let stew: Vec<_> = opaque(stack, component_ids::SUSPICIOUS_STEW_EFFECTS)
        .map(|tag| {
            compounds(Some(&tag))
                .into_iter()
                .filter_map(|c| instance(c, 160))
                .collect()
        })
        .unwrap_or_default();
    if !stew.is_empty() {
        out.push(ConsumeEffect::Apply {
            effects: stew,
            probability: 1.0,
        });
    }
    if let Some(amplifier) = number(opaque(stack, component_ids::OMINOUS_BOTTLE_AMPLIFIER).as_ref())
    {
        let mut omen =
            MobEffectInstance::new(Effect::BadOmen.id(), BAD_OMEN_TICKS, amplifier as i32);
        omen.visible = false;
        out.push(ConsumeEffect::Apply {
            effects: vec![omen],
            probability: 1.0,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(item: &str) -> Vec<(i32, i32, i32)> {
        consume_effects(&ItemStack::from_name(item).unwrap())
            .into_iter()
            .flat_map(|e| match e {
                ConsumeEffect::Apply { effects, .. } => effects,
                _ => Vec::new(),
            })
            .map(|i| (i.effect, i.duration, i.amplifier))
            .collect()
    }

    #[test]
    fn vanilla_foods_carry_their_effects() {
        assert_eq!(
            applied("minecraft:golden_apple"),
            [
                (Effect::Regeneration.id(), 100, 1),
                (Effect::Absorption.id(), 2400, 0)
            ]
        );
        assert_eq!(applied("minecraft:pufferfish").len(), 3);
        assert_eq!(
            consume_effects(&ItemStack::from_name("minecraft:honey_bottle").unwrap()),
            [ConsumeEffect::Remove(vec![Effect::Poison])]
        );
        assert_eq!(
            consume_effects(&ItemStack::from_name("minecraft:chorus_fruit").unwrap()),
            [ConsumeEffect::TeleportRandomly(16.0)]
        );
        assert!(consume_effects(&ItemStack::from_name("minecraft:bread").unwrap()).is_empty());
    }

    #[test]
    fn ominous_bottle_gives_bad_omen() {
        assert_eq!(
            applied("minecraft:ominous_bottle"),
            [(Effect::BadOmen.id(), BAD_OMEN_TICKS, 0)]
        );
    }
}
