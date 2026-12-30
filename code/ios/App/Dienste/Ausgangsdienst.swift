import BackgroundTasks
import ChatLogik
import Klient
import UIKit
import UserNotifications

/// FE-13: messages sent right before closing the app still go out. The core does the work; this asks
/// iOS for background time (about 30 s), for a later attempt while the app is unlocked, and otherwise
/// tells the user without any content.
@MainActor
enum Ausgangsdienst {
    static let kennung = "de.marlonmagdich.chat.ausgang"
    private static let mitteilung = "ausgang"
    /// Below the time iOS gives, so that lock, relay and Tor are done before the app is suspended.
    private static let hoechstens = 25.0
    private static let reserve = 5.0
    /// Notification while a later attempt may still succeed.
    private static let geduld: TimeInterval = 600

    private final class Hintergrundzeit {
        var nummer = UIBackgroundTaskIdentifier.invalid
        func beenden() {
            guard nummer != .invalid else { return }
            UIApplication.shared.endBackgroundTask(nummer)
            nummer = .invalid
        }
    }

    /// Before the end of the launch (BGTaskScheduler requires it).
    static func anmelden(_ app: @escaping @MainActor () -> AppModell?) {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: kennung, using: .main) { aufgabe in
            Task { @MainActor in
                if let app = app() {
                    auswerten(await app.ausgangNachholen(hoechstens: 20), app)
                }
                // New process, keys gone: the planned notification stays.
                aufgabe.setTaskCompleted(success: true)
            }
        }
    }

    /// Scene went to the background. Asks for time right here, before iOS can suspend the app.
    static func hintergrund(_ app: AppModell) {
        let ui = UIApplication.shared
        let zeit = Hintergrundzeit()
        zeit.nummer = ui.beginBackgroundTask(withName: "Ausgang") { MainActor.assumeIsolated { zeit.beenden() } }
        let frist = UInt32(max(1, min(hoechstens, ui.backgroundTimeRemaining - reserve)))
        Task {
            // Swiped away while sending: nothing of ours runs any more, so iOS already has the notification.
            let vorsorge = Task {
                try await Task.sleep(for: .seconds(1))
                if app.nachrichtWartet { mitteilen(app, nach: geduld) }
            }
            let ende = await app.hintergrund(hoechstens: frist)
            vorsorge.cancel()
            auswerten(ende, app)
            zeit.beenden()
        }
    }

    private static func auswerten(_ ende: Ausgangsende, _ app: AppModell) {
        switch ende {
        case .fertig: entfernen()
        case .spaeter:
            if app.nachrichtWartet { mitteilen(app, nach: geduld) } else { entfernen() }
            let anfrage = BGAppRefreshTaskRequest(identifier: kennung)
            anfrage.earliestBeginDate = Date(timeIntervalSinceNow: 60)
            try? BGTaskScheduler.shared.submit(anfrage)
        case .melden: mitteilen(app, nach: 1)
        }
    }

    private static func mitteilen(_ app: AppModell, nach sekunden: TimeInterval) {
        guard app.benachrichtigungen.an else { return }
        let inhalt = UNMutableNotificationContent()
        inhalt.body = "Eine Nachricht wurde noch nicht gesendet. Öffne mmd. chat."
        UNUserNotificationCenter.current().add(UNNotificationRequest(
            identifier: mitteilung, content: inhalt,
            trigger: UNTimeIntervalNotificationTrigger(timeInterval: sekunden, repeats: false)))
    }

    /// Sent, or the app is open again and sends by itself.
    static func entfernen() {
        let z = UNUserNotificationCenter.current()
        z.removePendingNotificationRequests(withIdentifiers: [mitteilung])
        z.removeDeliveredNotifications(withIdentifiers: [mitteilung])
    }
}
