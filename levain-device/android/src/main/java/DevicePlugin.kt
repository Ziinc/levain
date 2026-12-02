package app.levain.device

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.PluginManager
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class ShareArgs {
    var text: String? = null
    var url: String? = null
    var title: String? = null
}

@InvokeArg
class SecretArgs {
    lateinit var service: String
    lateinit var key: String
    var value: String? = null
}

@InvokeArg
class BackArgs {
    var on: Boolean = false
}

@TauriPlugin
class DevicePlugin(private val activity: Activity) : Plugin(activity) {
    // Enabled while the app intercepts the back button.
    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() {
            trigger("back", JSObject())
        }
    }

    init {
        (activity as? ComponentActivity)?.let { a ->
            a.runOnUiThread { a.onBackPressedDispatcher.addCallback(a, back) }
        }
    }

    // Tauri plugins finish setting up in `load(webView)`, which runs when a
    // webview is created. A levain app draws with GPUI and has none, so this
    // hands them one, never shown, once every plugin is registered.
    @Command
    fun loadPlugins(invoke: Invoke) {
        activity.runOnUiThread {
            try {
                PluginManager.onWebViewCreated(WebView(activity))
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: "could not load the plugins")
            }
        }
    }

    @Command
    fun interceptBack(invoke: Invoke) {
        val args = invoke.parseArgs(BackArgs::class.java)
        activity.runOnUiThread {
            back.isEnabled = args.on
            invoke.resolve()
        }
    }

    @Command
    fun share(invoke: Invoke) {
        val args = invoke.parseArgs(ShareArgs::class.java)
        val body = listOfNotNull(args.text, args.url).joinToString("\n")
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, body)
            args.title?.let { putExtra(Intent.EXTRA_SUBJECT, it) }
        }
        activity.runOnUiThread {
            activity.startActivity(Intent.createChooser(send, args.title))
            invoke.resolve()
        }
    }

    // Secrets: AES-GCM under a key the Android Keystore holds (it never
    // leaves the device), stored in the app's private preferences.

    private fun key(service: String): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val alias = "levain:$service"
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build()
        )
        return generator.generateKey()
    }

    private fun prefs(service: String) =
        activity.getSharedPreferences("levain-secrets-$service", Context.MODE_PRIVATE)

    @Command
    fun secretSet(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(SecretArgs::class.java)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key(args.service))
            val sealed = cipher.iv + cipher.doFinal((args.value ?: "").toByteArray(Charsets.UTF_8))
            prefs(args.service).edit().putString(args.key, Base64.encodeToString(sealed, Base64.NO_WRAP)).apply()
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "could not store the secret")
        }
    }

    @Command
    fun secretGet(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(SecretArgs::class.java)
            val result = JSObject()
            val stored = prefs(args.service).getString(args.key, null)
            if (stored == null) {
                result.put("value", null)
            } else {
                val sealed = Base64.decode(stored, Base64.NO_WRAP)
                val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                cipher.init(Cipher.DECRYPT_MODE, key(args.service), GCMParameterSpec(128, sealed, 0, 12))
                result.put("value", String(cipher.doFinal(sealed, 12, sealed.size - 12), Charsets.UTF_8))
            }
            invoke.resolve(result)
        } catch (e: Exception) {
            invoke.reject(e.message ?: "could not read the secret")
        }
    }

    @Command
    fun secretDelete(invoke: Invoke) {
        val args = invoke.parseArgs(SecretArgs::class.java)
        prefs(args.service).edit().remove(args.key).apply()
        invoke.resolve()
    }
}
