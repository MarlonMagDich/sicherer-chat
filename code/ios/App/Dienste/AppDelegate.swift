import ChatLogik
import UIKit
import UserNotifications

/// UIKit hooks SwiftUI does not offer (BA-23): keyboard restriction and APNs.
@MainActor
final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    /// Set by SichererChatApp once the scene exists.
    weak var app: AppModell?
    private var wartenderToken: Data?

    func verbinden(_ app: AppModell) {
        self.app = app
        if let t = wartenderToken {
            wartenderToken = nil
            Task { await app.pushTokenErhalten(t) }
        }
    }

    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        Ausgangsdienst.anmelden { [weak self] in self?.app }
        // Tokens can change: fetch it again at every launch when notifications are allowed.
        if !Start.uiTest {
            Task {
                let s = await UNUserNotificationCenter.current().notificationSettings()
                if s.authorizationStatus == .authorized { application.registerForRemoteNotifications() }
            }
        }
        return true
    }

    /// Third-party keyboards can log keystrokes (passphrases, messages) and may have network
    /// access: only the system keyboard is allowed in the whole app.
    func application(_ application: UIApplication,
                     shouldAllowExtensionPointIdentifier extensionPointIdentifier: UIApplication.ExtensionPointIdentifier) -> Bool {
        extensionPointIdentifier != .keyboard
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        if let app { Task { await app.pushTokenErhalten(deviceToken) } } else { wartenderToken = deviceToken }
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {}

    /// Background wake-up by a push: fetch if unlocked (the push itself has no content).
    func application(_ application: UIApplication, didReceiveRemoteNotification userInfo: [AnyHashable: Any]) async
        -> UIBackgroundFetchResult {
        await app?.geweckt()
        // The fetch sends as well: nothing left to announce.
        if app?.nachrichtWartet == false { Ausgangsdienst.entfernen() }
        return .newData
    }

    /// App in the foreground: the chat list updates itself, no banner needed.
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification)
        async -> UNNotificationPresentationOptions { [] }

    /// Tap on „Neue Nachricht“: an already open chat reloads (AE-23). Completion-handler form on
    /// purpose: the async form finishes off the main thread, which UIKit rejects.
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
                                            withCompletionHandler completionHandler: @escaping () -> Void) {
        Task { @MainActor in await self.app?.mitteilungGetippt() }
        completionHandler()
    }
}
