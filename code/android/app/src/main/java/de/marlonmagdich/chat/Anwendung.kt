package de.marlonmagdich.chat

import android.app.Activity
import android.app.Application
import android.os.Bundle
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import de.marlonmagdich.chat.dienste.Ausgangsdienst
import de.marlonmagdich.chat.dienste.Dienste
import de.marlonmagdich.chat.logik.AppModell
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import java.lang.ref.WeakReference

/**
 * Process-wide state: the [AppModell] (one core per process) and the foreground activity the
 * platform services need for system dialogs (BiometricPrompt, Credential Manager).
 */
class Anwendung : Application() {
    lateinit var app: AppModell
        private set
    private var aktivitaet = WeakReference<FragmentActivity>(null)
    private val bereich = MainScope()

    /** The resumed activity, for prompts started from Rust worker threads. */
    val vordergrundAktivitaet: FragmentActivity? get() = aktivitaet.get()

    override fun onCreate() {
        super.onCreate()
        // BA-31: camera photos and voice recordings left behind by a killed process.
        de.marlonmagdich.chat.ansichten.Temporaer.aufraeumen(this)
        de.marlonmagdich.chat.logik.Benachrichtigungen.laden(this)
        app = AppModell(Dienste.konfiguration(this))
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            override fun onActivityResumed(a: Activity) {
                if (a is FragmentActivity) aktivitaet = WeakReference(a)
            }
            override fun onActivityPaused(a: Activity) {}
            override fun onActivityCreated(a: Activity, b: Bundle?) {}
            override fun onActivityStarted(a: Activity) {}
            override fun onActivityStopped(a: Activity) {}
            override fun onActivitySaveInstanceState(a: Activity, b: Bundle) {}
            override fun onActivityDestroyed(a: Activity) {
                if (aktivitaet.get() === a) aktivitaet = WeakReference(null)
            }
        })
        // Auto-lock: the core starts its timer when the app leaves the foreground.
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStop(owner: LifecycleOwner) {
                val entsperrt = app.entsperrt
                bereich.launch(Dispatchers.Main.immediate) {
                    Ausgangsdienst.auswerten(this@Anwendung, app.hintergrund())
                }
                if (entsperrt) Ausgangsdienst.festhalten(this@Anwendung)
            }
            override fun onStart(owner: LifecycleOwner) {
                Ausgangsdienst.beenden(this@Anwendung)
                bereich.launch { app.vordergrund() }
                if (app.pushFehler) Dienste.pushStarten(this@Anwendung)
                if (app.pushAnmeldungFehlt) bereich.launch { app.pushAnmelden() }
            }
        })
        Dienste.pushStarten(this)
        de.marlonmagdich.chat.dienste.Zwischenablage.aufraeumen(this)
    }

    companion object {
        fun von(a: Activity): Anwendung = a.application as Anwendung
    }
}
