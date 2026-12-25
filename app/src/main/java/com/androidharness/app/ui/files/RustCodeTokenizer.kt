package com.androidharness.app.ui.files

/**
 * Optional JNI path for line tokenization (rust/harness-tokenizer). The native library ships
 * per ABI; on a platform where it is missing (JVM tests, unusual ABIs) every call returns null
 * and [CodeTokenizer.tokenizeLine] handles the line. Offsets stay in Kotlin string units.
 */
internal object RustCodeTokenizer {
    private val loaded: Boolean by lazy {
        runCatching { System.loadLibrary("harness_tokenizer") }.isSuccess
    }

    private external fun nativeTokenizeLine(langId: String, line: String): IntArray?

    fun tokenizeLine(lang: CodeTokenizer.LangConfig, line: String): List<Token>? {
        if (!loaded) return null
        val id = CodeTokenizer.rustLangId(lang) ?: return null
        val flat = try {
            nativeTokenizeLine(id, line)
        } catch (_: Throwable) {
            null
        } ?: return null
        if (flat.size % 3 != 0) return null
        val types = TokenType.values()
        return List(flat.size / 3) { i ->
            val type = flat[i * 3 + 2]
            if (type !in types.indices) return null
            Token(flat[i * 3], flat[i * 3 + 1], types[type])
        }
    }
}
