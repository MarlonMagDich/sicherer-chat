import UIKit

/// UIKit hooks SwiftUI does not offer (BA-23).
final class AppDelegate: NSObject, UIApplicationDelegate {
    /// Third-party keyboards can log keystrokes (passphrases, messages) and may have network
    /// access: only the system keyboard is allowed in the whole app.
    func application(_ application: UIApplication,
                     shouldAllowExtensionPointIdentifier extensionPointIdentifier: UIApplication.ExtensionPointIdentifier) -> Bool {
        extensionPointIdentifier != .keyboard
    }
}
