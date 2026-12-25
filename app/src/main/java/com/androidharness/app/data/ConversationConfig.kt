package com.androidharness.app.data

import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonObject

@Serializable
enum class ConversationKind { CODE, CHAT }

@Serializable
enum class ChatTool { WEB_SEARCH, WEB_PAGES, ARTIFACTS }

/** How readily the assistant adds pictures to Chat answers. */
@Serializable
enum class ImageFrequency { NONE, LESS, DEFAULT, MORE, ALWAYS }

/** Independent of PLAN/ACT and of approvals. Old sessions remain Code. */
@Serializable
data class ConversationConfig(
    val kind: ConversationKind = ConversationKind.CODE,
    val toolsEnabled: Boolean = false,
    val selectedTools: Set<ChatTool> = setOf(ChatTool.WEB_SEARCH, ChatTool.WEB_PAGES),
    val sourceChatId: String? = null,
    val draftText: String = "",
    /** Per-chat replacement for global Chat instructions. */
    val instructions: String = "",
    /** Off means no saved memory, no memory tools, and no chat instructions. */
    val personalizationEnabled: Boolean = true,
    /** Per-chat image appetite; the assistant decides the exact count. */
    val imageFrequency: ImageFrequency = ImageFrequency.DEFAULT,
    /** Old nonempty per-chat instructions remain overrides; other chats inherit the app setting. */
    val useGlobalInstructions: Boolean = instructions.isBlank(),
    val agent: ChatAgentProfile? = null,
) {
    val isChat: Boolean get() = kind == ConversationKind.CHAT

    /** Stable equals/hashCode on decoded config: repeated emissions of the same session JSON
     * must not invalidate remember() keys across ChatScreen's derived maps. */
    override fun equals(other: Any?): Boolean = other is ConversationConfig &&
        kind == other.kind && toolsEnabled == other.toolsEnabled && selectedTools == other.selectedTools &&
        sourceChatId == other.sourceChatId && draftText == other.draftText &&
        instructions == other.instructions && personalizationEnabled == other.personalizationEnabled &&
        imageFrequency == other.imageFrequency && useGlobalInstructions == other.useGlobalInstructions &&
        agent == other.agent

    override fun hashCode(): Int {
        var h = kind.hashCode()
        h = 31 * h + toolsEnabled.hashCode()
        h = 31 * h + selectedTools.hashCode()
        h = 31 * h + (sourceChatId?.hashCode() ?: 0)
        h = 31 * h + draftText.hashCode()
        h = 31 * h + instructions.hashCode()
        h = 31 * h + personalizationEnabled.hashCode()
        h = 31 * h + imageFrequency.hashCode()
        h = 31 * h + useGlobalInstructions.hashCode()
        h = 31 * h + (agent?.hashCode() ?: 0)
        return h
    }

    fun effectiveInstructions(global: String): String =
        if (!isChat || !personalizationEnabled) "" else
            (if (useGlobalInstructions) global else instructions).trim().take(MAX_INSTRUCTIONS_CHARS)

    /** Legacy toggle fields remain readable in backups; Chat now has a fixed conversation-only tool set. */
    val allowedTools: Set<String>? get() = if (!isChat) null else agent?.let(ChatAgentPolicy::tools)
        ?: com.androidharness.app.core.ChatExperience.tools

    companion object {
        /** Large enough for a full house style guide, bounded to protect the prompt budget. */
        const val MAX_INSTRUCTIONS_CHARS = 50_000
        private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true }
        // Decoded per session on every sessions emission (sidebar, section switch); the raw
        // strings repeat, so a small LRU keeps composition off the JSON parser.
        private val decodeCache = object : LinkedHashMap<String, ConversationConfig>(32, 0.75f, true) {
            override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, ConversationConfig>?) = size > 64
        }
        fun decode(value: String?): ConversationConfig {
            if (value == null) return ConversationConfig()
            synchronized(decodeCache) { decodeCache[value]?.let { return it } }
            val config = runCatching {
                val fields = json.parseToJsonElement(value).jsonObject
                require("kind" in fields)
                json.decodeFromJsonElement<ConversationConfig>(fields).also { config -> config.agent?.validated() }
            }
                // Unknown or damaged configuration must never unlock coding tools.
                .getOrElse { ConversationConfig(kind = ConversationKind.CHAT) }
            synchronized(decodeCache) { decodeCache[value] = config }
            return config
        }
        fun encode(value: ConversationConfig): String = json.encodeToString(value)
    }
}
