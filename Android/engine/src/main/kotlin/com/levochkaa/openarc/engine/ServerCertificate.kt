package com.levochkaa.openarc.engine

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** The certificate a server sent for a page that failed over it, and the addresses DNS gave for the site. */
data class ServerCertificate(val names: List<String>, val issuer: String, val addresses: List<String>) {
    companion object {
        private const val LONGEST = 80

        /** What the engine tells; null when it cannot be read. */
        fun fromJson(json: String): ServerCertificate? = try {
            val value = JSONObject(json)
            ServerCertificate(texts(value.optJSONArray("names")), text(value.optString("issuer")), texts(value.optJSONArray("addresses")))
        } catch (_: JSONException) {
            null
        }

        private fun texts(array: JSONArray?): List<String> =
            (0 until (array?.length() ?: 0)).map { text(array!!.optString(it)) }.filter { it.isNotEmpty() }

        /** Whoever answered wrote the names, so they get one short line and no characters that turn or hide text. */
        private fun text(value: String): String {
            val plain = value.filterNot { it.isISOControl() || it.category in HIDDEN }.trim()
            return if (plain.length > LONGEST) plain.take(LONGEST) + "…" else plain
        }

        private val HIDDEN = setOf(CharCategory.FORMAT, CharCategory.LINE_SEPARATOR, CharCategory.PARAGRAPH_SEPARATOR)
    }
}
