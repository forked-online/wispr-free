package online.forked.wisprfree.dictation.session

import android.content.Context
import android.util.Log
import java.io.File
import online.forked.wisprfree.core.BindException
import online.forked.wisprfree.core.RewriteMode as CoreRewriteMode
import online.forked.wisprfree.core.profiles as loadAiProfiles
import online.forked.wisprfree.core.rewrite
import online.forked.wisprfree.core.setActiveProfile
import online.forked.wisprfree.dictation.secrets.KeyVault

data class RewriteProfile(val id: String, val name: String)

/** A profile as the hold menu shows it; [color] is `#rrggbb` from the shared palette. */
data class AiProfileChoice(val id: String, val name: String, val color: String)

data class AiProfiles(val active: String, val profiles: List<AiProfileChoice>) {
    val current: AiProfileChoice? get() = profiles.firstOrNull { it.id == active }
}

/** The controller calls rewrite only from its dedicated worker thread. */
interface AiRewriter : RewriteCall {
    /** The profiles with their colours, or null while AI writing is off. */
    fun profiles(): AiProfiles?

    /** Makes [id] the active profile; null when it no longer exists. */
    fun setActive(id: String): AiProfileChoice?
    fun activeProfileName(): String
    fun cycleProfile(): String
    override fun rewrite(input: RewriteInput): String
}

class AndroidAiRewriter(context: Context) : AiRewriter {
    private val root = File(context.dataDir, "speech").path
    private val vault = KeyVault(context)

    override fun profiles(): AiProfiles? {
        val settings = loadAiProfiles(root)
        if (!settings.enabled) return null
        return AiProfiles(settings.active, settings.profiles.map { AiProfileChoice(it.id, it.name, it.color) })
    }

    override fun setActive(id: String): AiProfileChoice? {
        val settings = try {
            setActiveProfile(root, id)
        } catch (error: BindException) {
            Log.w("WisprFree", "AI profile select error=${error.javaClass.simpleName}")
            return null
        }
        return settings.profiles.firstOrNull { it.id == id }?.let { AiProfileChoice(it.id, it.name, it.color) }
    }

    override fun activeProfileName(): String {
        val settings = loadAiProfiles(root)
        return settings.profiles.firstOrNull { it.id == settings.active }?.name.orEmpty()
    }

    override fun cycleProfile(): String {
        val settings = loadAiProfiles(root)
        val available = settings.profiles.map { RewriteProfile(it.id, it.name) }
        require(available.isNotEmpty()) { "No AI profiles are available" }
        val next = available[(available.indexOfFirst { it.id == settings.active } + 1).mod(available.size)]
        setActiveProfile(root, next.id)
        return next.name
    }

    override fun rewrite(input: RewriteInput): String {
        if (!loadAiProfiles(root).enabled) throw RewriteException(RewriteFailure.DISABLED)
        val key = vault.load() ?: throw RewriteException(RewriteFailure.NO_KEY)
        val mode = when (input.mode) {
            RewriteMode.Generate -> CoreRewriteMode.GENERATE
            RewriteMode.Polish -> CoreRewriteMode.POLISH
            RewriteMode.Stt -> error("speech-to-text does not use AI rewriting")
        }
        return try {
            rewrite(root, key, mode, input.spoken, input.context)
        } catch (error: BindException) {
            throw RewriteException(error.toRewriteFailure())
        }
    }

    private fun BindException.toRewriteFailure(): RewriteFailure = when (this) {
        is BindException.Disabled -> RewriteFailure.DISABLED
        is BindException.NoKey -> RewriteFailure.NO_KEY
        is BindException.BadKey -> RewriteFailure.BAD_KEY
        is BindException.Offline -> RewriteFailure.OFFLINE
        is BindException.Timeout -> RewriteFailure.TIMEOUT
        is BindException.Provider -> RewriteFailure.PROVIDER
        is BindException.Empty -> RewriteFailure.EMPTY
        is BindException.TooLarge -> RewriteFailure.TOO_LARGE
        else -> RewriteFailure.OTHER
    }
}
