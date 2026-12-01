package dev.ferrite.api.command;

import dev.ferrite.api.FerriteRuntime;
import dev.ferrite.api.internal.Unsupported;
import java.util.Collections;
import java.util.Set;
import java.util.UUID;
import net.kyori.adventure.text.Component;
import org.bukkit.Server;
import org.bukkit.command.CommandSender;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionAttachment;
import org.bukkit.permissions.PermissionAttachmentInfo;

/** The console command sender: names itself CONSOLE and has every permission. */
public final class FerriteConsoleSender extends UnsupportedConsoleCommandSenderBase {

    private final FerriteRuntime runtime;
    private final java.util.List<org.bukkit.conversations.Conversation> conversations =
            new java.util.ArrayList<>();
    private final CommandSender.Spigot spigotDelegate = new CommandSender.Spigot() {
        @Override
        public void sendMessage(net.md_5.bungee.api.chat.BaseComponent component) {
            if (component != null) {
                FerriteConsoleSender.this.sendMessage(component.toPlainText());
            }
        }

        @Override
        public void sendMessage(net.md_5.bungee.api.chat.BaseComponent... components) {
            if (components == null) {
                return;
            }
            StringBuilder sb = new StringBuilder();
            for (net.md_5.bungee.api.chat.BaseComponent c : components) {
                if (c != null) {
                    sb.append(c.toPlainText());
                }
            }
            FerriteConsoleSender.this.sendMessage(sb.toString());
        }
    };

    public FerriteConsoleSender(FerriteRuntime runtime) {
        this.runtime = runtime;
    }

    @Override
    public void sendRawMessage(String message) {
        sendMessage(message);
    }

    @Override
    public void sendRawMessage(UUID sender, String message) {
        sendMessage(sender, message);
    }

    @Override
    public boolean isConversing() {
        return !conversations.isEmpty();
    }

    @Override
    public void acceptConversationInput(String input) {
        if (!conversations.isEmpty()) {
            conversations.get(0).acceptInput(input);
        }
    }

    @Override
    public boolean beginConversation(org.bukkit.conversations.Conversation conversation) {
        if (conversation == null || conversations.contains(conversation)) {
            return false;
        }
        conversations.add(conversation);
        conversation.begin();
        return true;
    }

    @Override
    public void abandonConversation(org.bukkit.conversations.Conversation conversation) {
        abandonConversation(
                conversation,
                new org.bukkit.conversations.ConversationAbandonedEvent(
                        conversation,
                        new org.bukkit.conversations.ManuallyAbandonedConversationCanceller()));
    }

    @Override
    public void abandonConversation(
            org.bukkit.conversations.Conversation conversation,
            org.bukkit.conversations.ConversationAbandonedEvent details) {
        if (conversations.remove(conversation) && conversation != null) {
            conversation.abandon(details);
        }
    }

    @Override
    public void sendMessage(String message) {
        runtime.logger().info("CONSOLE: " + message);
    }

    @Override
    public void sendMessage(String... messages) {
        for (String message : messages) {
            sendMessage(message);
        }
    }

    @Override
    public void sendMessage(UUID sender, String message) {
        sendMessage(message);
    }

    @Override
    public void sendMessage(UUID sender, String... messages) {
        sendMessage(messages);
    }

    @Override
    public Server getServer() {
        return runtime.server();
    }

    @Override
    public String getName() {
        return "CONSOLE";
    }

    @Override
    public Component name() {
        return Component.text("CONSOLE");
    }

    @Override
    public CommandSender.Spigot spigot() {
        return spigotDelegate;
    }

    @Override
    public boolean isPermissionSet(String permission) {
        return true;
    }

    @Override
    public boolean isPermissionSet(Permission permission) {
        return true;
    }

    @Override
    public boolean hasPermission(String permission) {
        return true;
    }

    @Override
    public boolean hasPermission(Permission permission) {
        return true;
    }

    @Override
    public PermissionAttachment addAttachment(org.bukkit.plugin.Plugin plugin, String permission, boolean value) {
        // The console already has every permission, so an attachment cannot change its checks.
        throw Unsupported.exception("ConsoleCommandSender#addAttachment");
    }

    @Override
    public PermissionAttachment addAttachment(org.bukkit.plugin.Plugin plugin) {
        // The console already has every permission, so an attachment cannot change its checks.
        throw Unsupported.exception("ConsoleCommandSender#addAttachment");
    }

    @Override
    public PermissionAttachment addAttachment(
            org.bukkit.plugin.Plugin plugin, String permission, boolean value, int ticks) {
        // The console already has every permission, so an attachment cannot change its checks.
        throw Unsupported.exception("ConsoleCommandSender#addAttachment");
    }

    @Override
    public PermissionAttachment addAttachment(org.bukkit.plugin.Plugin plugin, int ticks) {
        // The console already has every permission, so an attachment cannot change its checks.
        throw Unsupported.exception("ConsoleCommandSender#addAttachment");
    }

    @Override
    public void removeAttachment(PermissionAttachment attachment) {
        // See addAttachment: the console never owns permission attachments.
        throw Unsupported.exception("ConsoleCommandSender#removeAttachment");
    }

    @Override
    public void recalculatePermissions() {
        // The console has no attachments to recalculate.
    }

    @Override
    public Set<PermissionAttachmentInfo> getEffectivePermissions() {
        return Collections.emptySet();
    }

    @Override
    public boolean isOp() {
        return true;
    }

    @Override
    public void setOp(boolean value) {
        // The console is always op in Bukkit.
    }

    @Override
    public String toString() {
        return "FerriteConsoleSender";
    }
}
