import ChatLogik
import Foundation
import Security

/// Waiting invite links (FE-15) in the Keychain: before registration there is no store, and a
/// locked one cannot be written. This device only: no iCloud Keychain, no backup to another phone.
struct Linkablage: Linkspeicher {
    private var eintrag: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "de.marlonmagdich.chat.einladung",
         kSecAttrAccount as String: "link"]
    }

    func lesen() -> String? {
        var abfrage = eintrag
        abfrage[kSecReturnData as String] = true
        var ergebnis: CFTypeRef?
        guard SecItemCopyMatching(abfrage as CFDictionary, &ergebnis) == errSecSuccess, let d = ergebnis as? Data else { return nil }
        return String(data: d, encoding: .utf8)
    }

    func schreiben(_ text: String) {
        loeschen()
        var neu = eintrag
        neu[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        neu[kSecValueData as String] = Data(text.utf8)
        SecItemAdd(neu as CFDictionary, nil)
    }

    func loeschen() { SecItemDelete(eintrag as CFDictionary) }
}
