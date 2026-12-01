package dev.ferrite.api.entity;

import java.util.EnumMap;
import java.util.Map;
import java.util.Objects;
import org.bukkit.Material;
import org.bukkit.entity.Entity;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;

/**
 * {@link EntityEquipment} facade for {@link FerritePlayer}, backed by
 * {@link FerritePlayer#getInventory()} for the six vanilla player slots and local maps for
 * extended slots and drop chances.
 */
public final class FerritePlayerEquipment implements EntityEquipment {

    private final FerritePlayer player;
    private final Map<EquipmentSlot, ItemStack> extraSlots = new EnumMap<>(EquipmentSlot.class);
    private final Map<EquipmentSlot, Float> dropChances = new EnumMap<>(EquipmentSlot.class);

    public FerritePlayerEquipment(FerritePlayer player) {
        this.player = Objects.requireNonNull(player, "player");
    }

    @Override
    public void setItem(EquipmentSlot slot, ItemStack item) {
        setItem(slot, item, false);
    }

    @Override
    public void setItem(EquipmentSlot slot, ItemStack item, boolean silent) {
        Objects.requireNonNull(slot, "slot");
        var inv = player.getInventory();
        switch (slot) {
            case HAND -> inv.setItemInMainHand(item);
            case OFF_HAND -> inv.setItemInOffHand(item);
            case HEAD -> inv.setHelmet(item);
            case CHEST -> inv.setChestplate(item);
            case LEGS -> inv.setLeggings(item);
            case FEET -> inv.setBoots(item);
            default -> {
                if (item == null || item.getType() == Material.AIR) {
                    extraSlots.remove(slot);
                } else {
                    extraSlots.put(slot, item.clone());
                }
            }
        }
    }

    @Override
    public ItemStack getItem(EquipmentSlot slot) {
        Objects.requireNonNull(slot, "slot");
        var inv = player.getInventory();
        return switch (slot) {
            case HAND -> inv.getItemInMainHand();
            case OFF_HAND -> inv.getItemInOffHand();
            case HEAD -> inv.getHelmet();
            case CHEST -> inv.getChestplate();
            case LEGS -> inv.getLeggings();
            case FEET -> inv.getBoots();
            default -> {
                ItemStack stored = extraSlots.get(slot);
                yield stored != null ? stored.clone() : new ItemStack(Material.AIR);
            }
        };
    }

    @Override
    public ItemStack getItemInMainHand() {
        ItemStack item = player.getInventory().getItemInMainHand();
        return item != null ? item : new ItemStack(org.bukkit.Material.AIR);
    }

    @Override
    public void setItemInMainHand(ItemStack item) {
        player.getInventory().setItemInMainHand(item);
    }

    @Override
    public void setItemInMainHand(ItemStack item, boolean silent) {
        setItemInMainHand(item);
    }

    @Override
    public ItemStack getItemInOffHand() {
        ItemStack item = player.getInventory().getItemInOffHand();
        return item != null ? item : new ItemStack(org.bukkit.Material.AIR);
    }

    @Override
    public void setItemInOffHand(ItemStack item) {
        player.getInventory().setItemInOffHand(item);
    }

    @Override
    public void setItemInOffHand(ItemStack item, boolean silent) {
        setItemInOffHand(item);
    }

    @Override
    @Deprecated
    public ItemStack getItemInHand() {
        return getItemInMainHand();
    }

    @Override
    @Deprecated
    public void setItemInHand(ItemStack stack) {
        setItemInMainHand(stack);
    }

    @Override
    public ItemStack getHelmet() {
        return player.getInventory().getHelmet();
    }

    @Override
    public void setHelmet(ItemStack helmet) {
        player.getInventory().setHelmet(helmet);
    }

    @Override
    public void setHelmet(ItemStack helmet, boolean silent) {
        setHelmet(helmet);
    }

    @Override
    public ItemStack getChestplate() {
        return player.getInventory().getChestplate();
    }

    @Override
    public void setChestplate(ItemStack chestplate) {
        player.getInventory().setChestplate(chestplate);
    }

    @Override
    public void setChestplate(ItemStack chestplate, boolean silent) {
        setChestplate(chestplate);
    }

    @Override
    public ItemStack getLeggings() {
        return player.getInventory().getLeggings();
    }

    @Override
    public void setLeggings(ItemStack leggings) {
        player.getInventory().setLeggings(leggings);
    }

    @Override
    public void setLeggings(ItemStack leggings, boolean silent) {
        setLeggings(leggings);
    }

    @Override
    public ItemStack getBoots() {
        return player.getInventory().getBoots();
    }

    @Override
    public void setBoots(ItemStack boots) {
        player.getInventory().setBoots(boots);
    }

    @Override
    public void setBoots(ItemStack boots, boolean silent) {
        setBoots(boots);
    }

    @Override
    public ItemStack[] getArmorContents() {
        return player.getInventory().getArmorContents();
    }

    @Override
    public void setArmorContents(ItemStack[] items) {
        player.getInventory().setArmorContents(items);
    }

    @Override
    public void clear() {
        setItemInMainHand(null);
        setItemInOffHand(null);
        setHelmet(null);
        setChestplate(null);
        setLeggings(null);
        setBoots(null);
    }

    @Override
    @Deprecated
    public float getItemInHandDropChance() {
        return getDropChance(EquipmentSlot.HAND);
    }

    @Override
    @Deprecated
    public void setItemInHandDropChance(float chance) {
        setDropChance(EquipmentSlot.HAND, chance);
    }

    @Override
    public float getItemInMainHandDropChance() {
        return getDropChance(EquipmentSlot.HAND);
    }

    @Override
    public void setItemInMainHandDropChance(float chance) {
        setDropChance(EquipmentSlot.HAND, chance);
    }

    @Override
    public float getItemInOffHandDropChance() {
        return getDropChance(EquipmentSlot.OFF_HAND);
    }

    @Override
    public void setItemInOffHandDropChance(float chance) {
        setDropChance(EquipmentSlot.OFF_HAND, chance);
    }

    @Override
    public float getHelmetDropChance() {
        return getDropChance(EquipmentSlot.HEAD);
    }

    @Override
    public void setHelmetDropChance(float chance) {
        setDropChance(EquipmentSlot.HEAD, chance);
    }

    @Override
    public float getChestplateDropChance() {
        return getDropChance(EquipmentSlot.CHEST);
    }

    @Override
    public void setChestplateDropChance(float chance) {
        setDropChance(EquipmentSlot.CHEST, chance);
    }

    @Override
    public float getLeggingsDropChance() {
        return getDropChance(EquipmentSlot.LEGS);
    }

    @Override
    public void setLeggingsDropChance(float chance) {
        setDropChance(EquipmentSlot.LEGS, chance);
    }

    @Override
    public float getBootsDropChance() {
        return getDropChance(EquipmentSlot.FEET);
    }

    @Override
    public void setBootsDropChance(float chance) {
        setDropChance(EquipmentSlot.FEET, chance);
    }

    @Override
    public Entity getHolder() {
        return player;
    }

    @Override
    public float getDropChance(EquipmentSlot slot) {
        Objects.requireNonNull(slot, "slot");
        return dropChances.getOrDefault(slot, 1.0f);
    }

    @Override
    public void setDropChance(EquipmentSlot slot, float chance) {
        Objects.requireNonNull(slot, "slot");
        dropChances.put(slot, chance);
    }
}
