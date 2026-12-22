package com.untamo.app

import org.json.JSONObject

data class PushRegistration(
    val uaid: String,
    val channelId: String,
    val endpoint: String,
    val secret: String,
    val endpointBase: String,
    val appId: String,
    val fcmToken: String,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("uaid", uaid)
        put("channelID", channelId)
        put("endpoint", endpoint)
        put("secret", secret)
        put("endpointBase", endpointBase)
        put("appId", appId)
        put("fcmToken", fcmToken)
    }

    companion object {
        fun fromJson(obj: JSONObject): PushRegistration? {
            val uaid = obj.optString("uaid")
            val channelId = obj.optString("channelID")
            val endpoint = obj.optString("endpoint")
            val secret = obj.optString("secret")
            val endpointBase = obj.optString("endpointBase")
            val appId = obj.optString("appId")
            if (uaid.isBlank() || channelId.isBlank() || endpoint.isBlank() ||
                secret.isBlank() || endpointBase.isBlank() || appId.isBlank()
            ) {
                return null
            }
            return PushRegistration(
                uaid = uaid,
                channelId = channelId,
                endpoint = endpoint,
                secret = secret,
                endpointBase = endpointBase,
                appId = appId,
                fcmToken = obj.optString("fcmToken"),
            )
        }
    }
}
